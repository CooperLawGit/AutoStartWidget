use super::*;
use windows_sys::Win32::System::SystemInformation::GetTickCount;
#[derive(Default)]
struct Gesture {
    key: u32,
    drawing: bool,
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
    fn refresh(&mut self) {
        if !self.dirty {
            self.dirty = true;
            unsafe { PostMessageW(self.owner, REFRESH, 0, 0) };
        }
    }
    fn finish(&mut self, p: Point) {
        self.drawing = false;
        self.end = p;
        self.fade = Some(Instant::now());
        self.refresh();
    }
    fn side(&self) -> bool {
        matches!(self.key & 255, 5 | 6)
    }
    unsafe fn begin(&mut self, p: Point, time: u32) -> bool {
        let down = |v: u16| GetAsyncKeyState(v as i32) < 0;
        let mods = down(VK_SHIFT) as u32
            | ((down(VK_CONTROL) as u32) << 1)
            | ((down(VK_MENU) as u32) << 2);
        if mods != self.key >> 16
            || [VK_LWIN, VK_RWIN, VK_LBUTTON, VK_RBUTTON, VK_MBUTTON]
                .into_iter()
                .any(down)
            || SetTimer(self.owner, 3, 16, Some(tick)) == 0
        {
            return false;
        }
        memory::cancel_tap();
        self.drawing = true;
        self.last_event = time;
        self.start = p;
        self.end = p;
        self.color = next_color(self.color);
        self.fade = None;
        self.refresh();
        true
    }
    unsafe fn event(&mut self, m: u32, side: u16, p: Point, time: u32) -> bool {
        if m == WM_MOUSEMOVE {
            if self.drawing && self.end != p {
                self.end = p;
                self.last_event = time;
                self.refresh();
            }
            return false;
        }
        if !matches!(m, WM_XBUTTONDOWN | WM_XBUTTONUP)
            || !self.side()
            || side as u32 + 4 != self.key & 255
        {
            return false;
        }
        if m == WM_XBUTTONUP {
            let active = self.drawing;
            if active {
                self.finish(p);
            }
            return active;
        }
        if self.drawing {
            self.finish(p);
        }
        APP.with(|app| {
            app.try_borrow().is_ok_and(|s| {
                s.as_ref()
                    .is_none_or(|a| a.overlay.is_none() && a.eye.h.is_null())
            })
        }) && self.begin(p, time)
    }
    unsafe fn tick(&mut self) {
        if self.drawing && !self.side() {
            let p = cursor();
            if self.end != p {
                self.end = p;
                self.dirty = true;
            }
            if GetAsyncKeyState((self.key & 255) as i32) >= 0
                || [VK_SHIFT, VK_CONTROL, VK_MENU]
                    .iter()
                    .enumerate()
                    .any(|(i, &vk)| {
                        self.key & (1 << (16 + i)) != 0 && GetAsyncKeyState(vk as i32) >= 0
                    })
            {
                self.finish(self.end);
            }
        } else if self.drawing && GetTickCount().wrapping_sub(self.last_event) > 30000 {
            self.finish(self.end);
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
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                SetLayeredWindowAttributes(self.frame, 0, 255, LWA_COLORKEY | LWA_ALPHA);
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
        if !self.drawing && self.fade.is_none() {
            KillTimer(self.owner, 3);
        }
    }
}
pub const REFRESH: u32 = WM_APP + 3;
pub unsafe fn refresh() {
    GESTURE.with(|g| {
        if let Ok(mut g) = g.try_borrow_mut() {
            let redraw = g.dirty;
            g.tick();
            let frame = g.frame;
            drop(g);
            // WM_PAINT must be able to borrow the gesture during a burst of moves.
            if redraw && !frame.is_null() {
                UpdateWindow(frame);
            }
        }
    });
}
unsafe extern "system" fn tick(_: HWND, _: u32, _: usize, _: u32) {
    refresh()
}
unsafe extern "system" fn hook(n: i32, w: usize, l: isize) -> isize {
    if n == HC_ACTION as i32 && matches!(w as u32, WM_XBUTTONDOWN | WM_XBUTTONUP | WM_MOUSEMOVE) {
        let data = &*(l as *const MSLLHOOKSTRUCT);
        // Mouse utilities can forward XBUTTON events with LLMHF_INJECTED.
        if data.flags & LLMHF_LOWER_IL_INJECTED == 0 {
            let consume = GESTURE.with(|g| {
                if let Ok(mut g) = g.try_borrow_mut() {
                    return g.event(
                        w as u32,
                        (data.mouseData >> 16) as u16,
                        (data.pt.x, data.pt.y),
                        data.time,
                    );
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
pub unsafe fn keyboard() {
    GESTURE.with_borrow_mut(|g| {
        if g.key != 0 && !g.side() && !g.drawing {
            g.begin(cursor(), GetTickCount());
        }
    });
}
pub unsafe fn enable(owner: HWND, key: u32) -> bool {
    GESTURE.with_borrow_mut(|g| {
        if g.key == key && (!g.side() || !g.hook.is_null()) {
            return true;
        }
        if !g.hook.is_null() {
            UnhookWindowsHookEx(g.hook);
        }
        KillTimer(owner, 3);
        if !g.frame.is_null() {
            DestroyWindow(g.frame);
        }
        *g = Gesture {
            owner,
            key,
            ..Gesture::default()
        };
        if g.side() {
            g.hook = SetWindowsHookExW(WH_MOUSE_LL, Some(hook), GetModuleHandleW(null()), 0);
            return !g.hook.is_null();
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
