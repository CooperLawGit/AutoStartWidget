use super::*;
use windows_sys::Win32::System::SystemInformation::GetTickCount;
#[derive(Default)]
struct Gesture {
    pending: Option<(u32, Point, u32)>,
    held: u8,
    last_event: u32,
    bypass: bool,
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
    unsafe fn replay(&mut self, click: bool) -> bool {
        let Some((button, _, _)) = self.pending.take() else {
            return false;
        };
        let down = if button == WM_LBUTTONDOWN {
            MOUSEEVENTF_LEFTDOWN
        } else {
            MOUSEEVENTF_RIGHTDOWN
        };
        let mut input: [INPUT; 2] = zeroed();
        input[0].Anonymous.mi.dwFlags = down;
        input[1].Anonymous.mi.dwFlags = down << 1;
        let count = if click { 2 } else { 1 };
        let sent = SendInput(count, input.as_ptr(), size_of::<INPUT>() as i32);
        // A rejected injection must not take subsequent physical clicks with it.
        self.bypass = sent != count;
        sent == count
    }
    fn finish(&mut self, p: Point) {
        self.end = p;
        self.fade = Some(Instant::now());
        self.dirty = true;
    }
    unsafe fn event(&mut self, m: u32, p: Point, time: u32) -> bool {
        if self.bypass {
            return false;
        }
        if m == WM_MOUSEMOVE {
            if self.held == 3 {
                self.last_event = time;
                self.end = p;
                self.dirty = true;
            } else if self.pending.is_some_and(|(_, a, _)| distance(a, p) > 4) {
                self.replay(false);
            }
            return false;
        }
        let bit = match m {
            WM_LBUTTONDOWN | WM_LBUTTONUP => 1,
            WM_RBUTTONDOWN | WM_RBUTTONUP => 2,
            _ => return false,
        };
        let down = matches!(m, WM_LBUTTONDOWN | WM_RBUTTONDOWN);
        if self.held & bit != 0 {
            // Another down means the previous release was lost.
            if self.held == 3 {
                self.finish(p);
            }
            self.held &= !bit;
            if !down {
                return true;
            }
            self.held = 0;
        }
        if !down {
            return self.pending.is_some_and(|(first, _, _)| first + 1 == m) && self.replay(true);
        }
        if self.held != 0 {
            return false;
        }
        if APP.with(|app| {
            app.try_borrow()
                .map_or(true, |s| s.as_ref().is_some_and(|a| a.overlay.is_some()))
        }) {
            self.pending = None;
            return false;
        }
        if let Some((first, a, t)) = self.pending {
            if first != m && time.wrapping_sub(t) <= 180 && distance(a, p) <= 4 {
                self.pending = None;
                self.held = 3;
                self.last_event = time;
                self.start = p;
                self.end = p;
                self.color = next_color(self.color);
                self.fade = None;
                self.dirty = true;
                return true;
            }
            if first != m {
                self.replay(false);
            } else {
                self.pending = None;
            }
            return false;
        }
        if SetTimer(self.owner, 3, 16, Some(tick)) == 0 {
            return false;
        }
        self.pending = Some((m, p, time));
        true
    }
    unsafe fn tick(&mut self) {
        let now = GetTickCount();
        if self
            .pending
            .is_some_and(|(_, _, t)| now.wrapping_sub(t) >= 180)
        {
            self.replay(false);
        }
        // Suppressed button presses do not appear in GetAsyncKeyState.
        if self.held != 0 && now.wrapping_sub(self.last_event) > 30000 {
            if self.held == 3 {
                self.finish(self.end);
            }
            self.held = 0;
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
        if self.pending.is_none() && self.held == 0 && self.fade.is_none() {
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
            g.replay(false);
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
