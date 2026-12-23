use super::*;
use windows_sys::Win32::System::SystemInformation::GetTickCount;
#[derive(Default)]
struct Gesture {
    first: u32,
    blocked: u32,
    last_event: u32,
    start: Point,
    end: Point,
    fade: Option<Instant>,
    frame: HWND,
    owner: HWND,
    hook: HHOOK,
    dirty: bool,
    color: u32,
}
thread_local! {static GESTURE:RefCell<Gesture>=RefCell::default();}
fn distance(a: Point, b: Point) -> i32 {
    (a.0 - b.0).abs().max((a.1 - b.1).abs())
}
impl Gesture {
    fn finish(&mut self, p: Point) {
        self.end = p;
        self.fade = Some(Instant::now());
        self.dirty = true;
    }
    unsafe fn event(&mut self, m: u32, p: Point, time: u32) -> bool {
        if m == WM_MOUSEMOVE {
            if self.first != 0 && self.blocked != 0 {
                self.last_event = time;
                self.end = p;
                self.dirty = true;
            }
            return false;
        }
        let button = match m {
            WM_LBUTTONDOWN | WM_LBUTTONUP => WM_LBUTTONDOWN,
            WM_RBUTTONDOWN | WM_RBUTTONUP => WM_RBUTTONDOWN,
            _ => return false,
        };
        if m != button {
            if self.blocked == button {
                self.blocked = 0;
                if self.first != 0 {
                    self.finish(p);
                }
                return true;
            }
            if self.first == button {
                self.first = 0;
                if self.blocked != 0 {
                    self.finish(p);
                }
            }
            return false;
        }

        // A fresh down supersedes a lost release. Never replay a physical click.
        if self.blocked != 0 {
            if self.first != 0 {
                self.finish(p);
            }
            self.blocked = 0;
            self.first = 0;
        }
        if APP.with(|app| {
            app.try_borrow()
                .map_or(true, |s| s.as_ref().is_some_and(|a| a.overlay.is_some()))
        }) {
            self.first = 0;
            return false;
        }
        let other = if button == WM_LBUTTONDOWN {
            VK_RBUTTON
        } else {
            VK_LBUTTON
        };
        // Only the first button reached Windows, so only its state is reliable.
        if self.first == 0
            || self.first == button
            || GetAsyncKeyState(other as i32) >= 0
            || SetTimer(self.owner, 3, 16, Some(tick)) == 0
        {
            self.first = button;
            return false;
        }
        self.blocked = button;
        self.last_event = time;
        self.start = p;
        self.end = p;
        self.color = next_color(self.color);
        self.fade = None;
        self.dirty = true;
        true
    }
    unsafe fn tick(&mut self) {
        if self.blocked != 0 && GetTickCount().wrapping_sub(self.last_event) > 30000 {
            if self.first != 0 {
                self.finish(self.end);
            }
            self.blocked = 0;
            self.first = 0;
        }
        let age = self.fade.map_or(0, |t| t.elapsed().as_millis());
        if age >= 1050 {
            self.fade = None;
            self.dirty = false;
            if !self.frame.is_null() {
                ShowWindow(self.frame, SW_HIDE);
            }
        }
        if self.dirty {
            self.dirty = false;
            let a = self.start;
            let b = self.end;
            if distance(a, b) >= 6 {
                if self.frame.is_null() {
                    let Some(h) = popup(
                        Area(0, 0, 1, 1),
                        true,
                        WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
                    ) else {
                        return;
                    };
                    self.frame = h;
                }
                let w = (a.0 - b.0).abs().max(4);
                let h = (a.1 - b.1).abs().max(4);
                SetWindowPos(
                    self.frame,
                    HWND_TOPMOST,
                    a.0.min(b.0),
                    a.1.min(b.1),
                    w,
                    h,
                    SWP_NOACTIVATE,
                );
                SetLayeredWindowAttributes(self.frame, 0, 255, LWA_COLORKEY | LWA_ALPHA);
                ShowWindow(self.frame, SW_SHOWNOACTIVATE);
                InvalidateRect(self.frame, null(), 0);
            } else if !self.frame.is_null() {
                ShowWindow(self.frame, SW_HIDE);
            }
        }
        if self.fade.is_some() && !self.frame.is_null() {
            SetLayeredWindowAttributes(
                self.frame,
                0,
                (255 * (1050 - age) / 1050) as u8,
                LWA_COLORKEY | LWA_ALPHA,
            );
        }
        if self.blocked == 0 && self.fade.is_none() {
            KillTimer(self.owner, 3);
        }
    }
}
unsafe extern "system" fn tick(_: HWND, _: u32, _: usize, _: u32) {
    GESTURE.with_borrow_mut(|g| g.tick())
}
unsafe extern "system" fn hook(n: i32, w: usize, l: isize) -> isize {
    if n == 0 {
        let data = &*(l as *const MSLLHOOKSTRUCT);
        if data.flags & LLMHF_INJECTED == 0 {
            let consume = GESTURE.with(|g| {
                if let Ok(mut g) = g.try_borrow_mut() {
                    return g.event(w as u32, (data.pt.x, data.pt.y), data.time);
                }
                false
            });
            if consume {
                return 1;
            }
        }
    }
    CallNextHookEx(null_mut(), n, w, l)
}
pub unsafe fn paint(h: HWND, dc: HDC) -> bool {
    let Some(color) = GESTURE.with(|g| {
        g.try_borrow()
            .ok()
            .filter(|g| g.frame == h)
            .map(|g| g.color)
    }) else {
        return false;
    };
    let Area(_, _, w, h) = rect(h);
    PatBlt(dc, 0, 0, w, h, BLACKNESS);
    for d in 0..3 {
        outline(dc, Area(d, d, w - 2 * d, h - 2 * d), color);
    }
    true
}
pub unsafe fn enable(owner: HWND, on: bool) -> bool {
    GESTURE.with_borrow_mut(|g| {
        if on && g.hook.is_null() {
            g.owner = owner;
            g.hook = SetWindowsHookExW(WH_MOUSE_LL, Some(hook), GetModuleHandleW(null()), 0);
            return !g.hook.is_null();
        }
        if !on && !g.hook.is_null() {
            UnhookWindowsHookEx(g.hook);
            KillTimer(owner, 3);
            if !g.frame.is_null() {
                DestroyWindow(g.frame);
            }
            *g = Gesture::default();
        }
        true
    })
}
const PALETTE: [u32; 5] = [0xffd200, 0x7848ff, 0x00c4ff, 0x87e14b, 0xff6496];
fn next_color(previous: u32) -> u32 {
    use std::hash::{BuildHasher, RandomState};
    let seed = RandomState::new().hash_one(previous) as usize;
    let i = seed % if previous == 0 { 5 } else { 4 };
    if PALETTE[i] == previous {
        PALETTE[4]
    } else {
        PALETTE[i]
    }
}
