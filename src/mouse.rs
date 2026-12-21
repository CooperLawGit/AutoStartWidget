use super::*;
#[derive(Default)]
struct Gesture {
    pending: Option<(u32, Point, Instant)>,
    held: u8,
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
fn chord(first: u32, next: u32, elapsed: Duration) -> bool {
    first != next && elapsed <= Duration::from_millis(150)
}
impl Gesture {
    unsafe fn replay(&mut self, click: bool) {
        if let Some((button, _, _)) = self.pending.take() {
            let down = if button == WM_LBUTTONDOWN {
                MOUSEEVENTF_LEFTDOWN
            } else {
                MOUSEEVENTF_RIGHTDOWN
            };
            let mut inputs: [INPUT; 2] = zeroed();
            inputs[0].Anonymous.mi.dwFlags = down;
            inputs[1].Anonymous.mi.dwFlags = down << 1;
            let count = if click { 2 } else { 1 };
            if SendInput(count, inputs.as_ptr(), size_of::<INPUT>() as i32) != count && click {
                SendInput(1, &inputs[1], size_of::<INPUT>() as i32);
            }
        }
    }
    unsafe fn event(&mut self, m: u32, p: Point) -> bool {
        if m == WM_MOUSEMOVE {
            if self.held == 3 {
                self.end = p;
                self.dirty = true
            }
            if self.pending.is_some_and(|(_, a, _)| distance(a, p) >= 2) {
                self.replay(false)
            }
            return false;
        }
        let bit = match m {
            WM_LBUTTONDOWN | WM_LBUTTONUP => 1,
            WM_RBUTTONDOWN | WM_RBUTTONUP => 2,
            _ => return false,
        };
        let down = matches!(m, WM_LBUTTONDOWN | WM_RBUTTONDOWN);
        // Never defer a selection press: replay would move its origin to the current cursor.
        if down
            && self.held == 0
            && self.pending.is_none()
            && APP.with(|app| {
                app.try_borrow()
                    .is_ok_and(|s| s.as_ref().is_some_and(|a| a.overlay.is_some()))
            })
        {
            return false;
        }
        if self.held != 0 {
            if !down {
                if self.held == 3 {
                    self.end = p;
                    self.fade = Some(Instant::now());
                    self.dirty = true
                }
                self.held &= !bit;
            } else {
                self.held |= bit
            }
            return true;
        }
        if !down {
            if self.pending.is_some_and(|(b, _, _)| b + 1 == m) {
                self.replay(true);
                return true;
            }
            return false;
        }
        if let Some((b, _, t)) = self.pending {
            if chord(b, m, t.elapsed()) {
                SetTimer(self.owner, 3, 16, Some(tick));
                self.pending = None;
                self.held = 3;
                self.start = p;
                self.color = next_color(self.color);
                self.end = p;
                self.fade = None;
                self.dirty = true;
                return true;
            }
            self.replay(false);
            return false;
        }
        if self.fade.is_none() && SetTimer(self.owner, 3, 150, Some(tick)) == 0 {
            return false;
        }
        self.pending = Some((m, p, Instant::now()));
        true
    }
    unsafe fn tick(&mut self) {
        if self
            .pending
            .is_some_and(|(_, _, t)| t.elapsed() >= Duration::from_millis(150))
        {
            self.replay(false)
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
        if self.pending.is_none() && self.held != 3 && self.fade.is_none() {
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
        if data.flags & LLMHF_INJECTED == 0
            && GESTURE.with(|g| {
                g.try_borrow_mut()
                    .is_ok_and(|mut g| g.event(w as u32, (data.pt.x, data.pt.y)))
            })
        {
            return 1;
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
            g.replay(false);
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
