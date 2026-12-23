#![windows_subsystem = "windows"]
mod bitmap;
mod geometry;
mod settings;
use bitmap::{Bitmap, Image};
use geometry::{select, Area, Point};
use settings::*;
use std::result::Result::Ok;
use std::{
    cell::RefCell,
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::{Gdi::*, GdiPlus::*},
        System::{LibraryLoader::*, RemoteDesktop::*},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
};
const NAME: *const u16 = w!("DeskBox");
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
unsafe fn warn(s: &str) {
    MessageBoxW(
        null_mut(),
        wide(s).as_ptr(),
        w!("DeskBox · 桌面百宝箱"),
        MB_ICONWARNING | MB_TOPMOST,
    );
}
struct GraphicsRuntime(usize);
impl GraphicsRuntime {
    unsafe fn start() -> Option<Self> {
        let mut token = 0;
        let mut opts: GdiplusStartupInput = zeroed();
        opts.GdiplusVersion = 1;
        (GdiplusStartup(&mut token, &opts, null_mut()) == 0).then(|| Self(token))
    }
}
impl Drop for GraphicsRuntime {
    fn drop(&mut self) {
        unsafe { GdiplusShutdown(self.0) }
    }
}
mod eye;
mod memory;
mod mouse;
mod panel;
mod shots;
mod taskbar;
mod ui;
use shots::*;
use ui::*;
use windows_sys::Win32::System::Threading::CreateMutexW;
#[derive(Default)]
struct App {
    owner: HWND,
    cfg: Settings,
    overlay: Option<Overlay>,
    pins: Vec<Pin>,
    bin: Vec<Pin>,
    eye: eye::Eye,
    taskbar: u32,
    meter: taskbar::Meter,
}
thread_local! {static APP:RefCell<Option<App>>=const{RefCell::new(None)};}
impl App {
    unsafe fn apply(&mut self, old: Option<&Settings>) {
        let h = self.owner;
        memory::shortcut(h, self.cfg.0["Cleanup"]["DoubleCtrl"] == true);
        if old.is_none_or(|o| {
            o.enabled(3) != self.cfg.enabled(3) || o.0["Performance"] != self.cfg.0["Performance"]
        }) {
            self.meter.configure(&self.cfg);
            self.meter.enable(h, self.cfg.enabled(3));
        }
        if old.is_none_or(|o| {
            o.enabled(0) != self.cfg.enabled(0) || o.0["Screenshot"] != self.cfg.0["Screenshot"]
        }) {
            if !self.cfg.enabled(0) {
                self.overlay = None;
                self.pins.clear();
                self.bin.clear()
            }
            for pin in self.pins.iter().chain(&self.bin) {
                SetWindowPos(
                    pin.h,
                    if self.cfg.0["Screenshot"]["TopMost"] == true {
                        HWND_TOPMOST
                    } else {
                        HWND_NOTOPMOST
                    },
                    0,
                    0,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE,
                );
            }
        }
        let key = if self.cfg.enabled(1) {
            self.cfg.selection_key()
        } else {
            0
        };
        if !mouse::enable(h, key) {
            warn("无法启用鼠标框选")
        }
        if old.is_none_or(|o| {
            o.enabled(2) != self.cfg.enabled(2) || o.0["EyeCare"] != self.cfg.0["EyeCare"]
        }) {
            if self.cfg.enabled(2) {
                if old.is_none_or(|o| !o.enabled(2)) && WTSRegisterSessionNotification(h, 0) == 0 {
                    warn("无法监听锁屏事件")
                }
            } else {
                WTSUnRegisterSessionNotification(h);
            }
            self.eye.reset(h, &self.cfg)
        }
    }
    unsafe fn capture(&mut self) {
        if !self.cfg.enabled(0) || self.overlay.is_some() || !self.eye.h.is_null() {
            return;
        }
        self.overlay = Overlay::begin();
        if let Some(o) = &self.overlay {
            ShowWindow(o.h, SW_SHOW);
            SetForegroundWindow(o.h);
            SetTimer(self.owner, 6, 30_000, None);
        } else {
            warn("截图失败")
        }
    }
    unsafe fn close_pin(&mut self, i: usize) {
        let p = self.pins.swap_remove(i);
        ShowWindow(p.h, SW_HIDE);
        self.bin.push(p);
        if self.bin.len() > 20 {
            self.bin.remove(0);
        }
    }
    unsafe fn command(&mut self, h: HWND, id: u32) {
        match id {
            11 => {
                PostMessageW(self.owner, OPEN, 0, 0);
            }
            13 => self.meter.start(self.owner, null_mut()),
            1..=3 => {
                let mut next = self.cfg.clone();
                let i = id as usize - 1;
                next.0["Modules"][MODULES[i]] = (!next.enabled(i)).into();
                let result = if id <= 2 {
                    release_keys(h);
                    next.register_keys(h)
                } else {
                    Ok(())
                };
                if let Err(e) = result
                    .map_err(std::io::Error::other)
                    .and_then(|_| next.save())
                {
                    if id <= 2 {
                        release_keys(h);
                        if let Err(message) = self.cfg.register_keys(h) {
                            warn(message);
                        }
                    }
                    return warn(&format!("无法切换模块 {e}"));
                }
                let old = std::mem::replace(&mut self.cfg, next);
                self.apply(Some(&old));
            }
            5 => self.capture(),
            6 => self.eye.show(self.owner, &self.cfg, false),
            9 => {
                toggle_startup();
            }
            10 => self.bin.clear(),
            12 => PostQuitMessage(0),
            30..=37 => {
                if let Some(i) = self.pins.iter().position(|p| p.h == h) {
                    if self.pins[i].action(id) {
                        self.close_pin(i)
                    }
                }
            }
            100.. if (id - 100) < self.bin.len() as u32 => {
                let pin = self.bin.remove(id as usize - 100);
                ShowWindow(pin.h, SW_SHOW);
                self.pins.push(pin);
            }
            _ => (),
        }
    }
    unsafe fn event(&mut self, h: HWND, m: u32, w: usize, l: isize) {
        let close = m == WM_CLOSE || (m == WM_KEYDOWN && w == VK_ESCAPE as usize);
        if h == self.owner {
            match m {
                WM_APP if l as u32 == WM_LBUTTONUP => self.command(h, 11),
                WM_APP if l as u32 == WM_RBUTTONUP => {
                    self.command(h, menu(h, &self.cfg, false, &self.bin))
                }
                taskbar::CLEAN if w != 0 || self.cfg.0["Cleanup"]["DoubleCtrl"] == true => {
                    self.meter.start(h, w as HWND)
                }
                WM_TIMER if w == 7 => self.meter.tick(h),
                WM_TIMER if w == 5 && self.cfg.enabled(3) => self.meter.update(h),
                WM_HOTKEY if w == 2 && self.cfg.0["Cleanup"]["HotKeyEnabled"] == true => {
                    self.meter.start(h, null_mut())
                }
                WM_HOTKEY if w == 1 => {
                    PostMessageW(h, HOTKEY_CAPTURE, 0, 0);
                }
                WM_HOTKEY if w == 3 && self.overlay.is_none() && self.eye.h.is_null() => {
                    mouse::keyboard();
                }
                HOTKEY_CAPTURE => self.capture(),
                WM_TIMER if w == 6 => {
                    if self.overlay.take().is_some() {
                        KillTimer(h, 6);
                        ReleaseCapture();
                    }
                }
                WM_TIMER if w == 1 => self.eye.tick(h, &self.cfg),
                WM_WTSSESSION_CHANGE => self.eye.session(h, &self.cfg, w as u32),
                WM_CLOSE => PostQuitMessage(0),
                _ if m == self.taskbar => {
                    tray(h, NIM_ADD);
                    self.meter.enable(h, self.cfg.enabled(3));
                }
                _ => (),
            }
            return;
        }
        if h == self.eye.h {
            if close || m == WM_LBUTTONDBLCLK {
                self.eye.skip(self.owner, &self.cfg)
            }
            return;
        }
        let mut pt = POINT {
            x: l as i16 as i32,
            y: (l >> 16) as i16 as i32,
        };
        ClientToScreen(h, &mut pt);
        let p = (pt.x, pt.y);
        if let Some(o) = self.overlay.as_mut().filter(|a| a.h == h) {
            if matches!(m, WM_SYSKEYDOWN | WM_KEYDOWN)
                && w == VK_MENU as usize
                && l & (1 << 30) == 0
            {
                o.toggle_lens();
                return;
            }
            if close || m == WM_RBUTTONUP {
                self.overlay = None;
                KillTimer(self.owner, 6);
                ReleaseCapture();
                return;
            }
            match m {
                WM_CANCELMODE | WM_CAPTURECHANGED => {
                    self.overlay = None;
                    KillTimer(self.owner, 6);
                    ReleaseCapture();
                }
                WM_KEYUP | WM_SYSKEYUP if w == VK_ESCAPE as usize => {
                    self.overlay = None;
                    KillTimer(self.owner, 6);
                    ReleaseCapture();
                }
                WM_LBUTTONDOWN | WM_MOUSEMOVE => o.update(p, m == WM_LBUTTONDOWN),
                WM_LBUTTONUP if GetCapture() == h => {
                    o.update(p, false);
                    ReleaseCapture();
                    if let Some(pin) = o.finish(self.cfg.0["Screenshot"]["TopMost"] == true) {
                        self.overlay = None;
                        KillTimer(self.owner, 6);
                        ShowWindow(pin.h, SW_SHOW);
                        SetForegroundWindow(pin.h);
                        self.pins.push(pin)
                    } else if o.has_target() {
                        self.overlay = None;
                        KillTimer(self.owner, 6);
                        warn("裁剪截图失败")
                    } else {
                        o.cancel_drag();
                    }
                }
                _ => (),
            }
            return;
        }
        if let Some(i) = self.pins.iter().position(|p| p.h == h) {
            if close {
                self.close_pin(i)
            } else if matches!(m, WM_COPY | WM_CUT) {
                self.command(h, if m == WM_COPY { 31 } else { 32 });
            } else if m == WM_KEYDOWN
                && l & (1 << 30) == 0
                && GetKeyState(VK_CONTROL as i32) < 0
                && GetKeyState(VK_MENU as i32) >= 0
            {
                match w as u16 {
                    VK_C => self.command(h, 31),
                    VK_X => self.command(h, 32),
                    _ => (),
                }
            } else if m == WM_RBUTTONUP {
                self.command(h, menu(h, &self.cfg, true, &self.bin))
            } else {
                self.pins[i].input(m, w, p)
            }
        }
    }
    unsafe fn paint(&self, h: HWND, dc: HDC) {
        if let Some(o) = self.overlay.as_ref().filter(|o| o.h == h) {
            o.paint(dc)
        } else if self.eye.h == h {
            self.eye.paint(dc, &self.cfg)
        } else if let Some(p) = self.pins.iter().find(|p| p.h == h) {
            p.paint(dc)
        }
    }
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: usize, l: isize) -> isize {
    if m == mouse::REFRESH {
        mouse::refresh();
        return 0;
    }
    if m == WM_PAINT {
        let mut ps = zeroed();
        let dc = BeginPaint(h, &mut ps);
        if !mouse::paint(h, dc) {
            APP.with(|a| {
                if let Ok(state) = a.try_borrow() {
                    if let Some(s) = state.as_ref() {
                        s.paint(h, dc)
                    }
                } else {
                    SetTimer(h, 4, 50, None);
                }
            });
        }
        EndPaint(h, &ps);
        return 0;
    }
    if m == WM_TIMER && w == 4 {
        KillTimer(h, 4);
        InvalidateRect(h, null(), 0);
        return 0;
    }
    if m == WM_ERASEBKGND {
        return 1;
    }
    if matches!(
        m,
        WM_MOUSEMOVE
            | WM_LBUTTONDOWN
            | WM_LBUTTONUP
            | WM_LBUTTONDBLCLK
            | WM_RBUTTONUP
            | WM_MOUSEWHEEL
            | WM_KEYDOWN
            | WM_KEYUP
            | WM_SYSKEYUP
            | WM_CANCELMODE
            | WM_CAPTURECHANGED
            | WM_COPY
            | WM_CUT
            | WM_CLOSE
            | WM_APP
            | taskbar::CLEAN
            | WM_TIMER
            | WM_HOTKEY
            | HOTKEY_CAPTURE
            | WM_WTSSESSION_CHANGE
    ) || (m == WM_SYSKEYDOWN && w == VK_MENU as usize)
        || m >= 0xc000
    {
        APP.with(|a| {
            if let Ok(mut state) = a.try_borrow_mut() {
                if let Some(s) = state.as_mut() {
                    s.event(h, m, w, l)
                }
            }
        });
        if m < 0xc000 {
            return 0;
        }
    }
    DefWindowProcW(h, m, w, l)
}
unsafe fn register_class() -> bool {
    let mut class: WNDCLASSW = zeroed();
    class.style = CS_DBLCLKS;
    class.hInstance = GetModuleHandleW(null());
    class.lpszClassName = NAME;
    class.lpfnWndProc = Some(proc);
    class.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
    RegisterClassW(&class) != 0 || GetLastError() == ERROR_CLASS_ALREADY_EXISTS
}
const OPEN: u32 = WM_APP + 20;
const HOTKEY_CAPTURE: u32 = WM_APP + 2;
unsafe fn run() {
    let cfg = match Settings::load() {
        Ok(c) => c,
        Err(e) => return warn(&format!("无法读取 settings.json，已保留原文件。{e}")),
    };
    if !register_class() {
        return warn("窗口类注册失败");
    }
    let Some(h) = popup(Area(0, 0, 1, 1), false, 0) else {
        return warn("托盘窗口创建失败");
    };
    if !tray(h, NIM_ADD) {
        DestroyWindow(h);
        return warn("创建托盘图标失败");
    }
    let mut app = App {
        owner: h,
        cfg,
        taskbar: RegisterWindowMessageW(w!("TaskbarCreated")),
        ..App::default()
    };
    if let Err(e) = app.cfg.register_keys(h) {
        warn(e);
    }
    app.apply(None);
    APP.set(Some(app));
    let mut msg = zeroed();
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        if msg.hwnd == h && msg.message == OPEN {
            let mut cfg = APP.with_borrow(|s| s.as_ref().unwrap().cfg.clone());
            release_keys(h);
            memory::shortcut(h, false);
            mouse::enable(h, 0);
            if cfg.dialog(h) {
                APP.with_borrow_mut(|s| {
                    let app = s.as_mut().unwrap();
                    let old = std::mem::replace(&mut app.cfg, cfg);
                    app.apply(Some(&old));
                });
            } else {
                let original = APP.with_borrow(|s| s.as_ref().unwrap().cfg.clone());
                if let Err(e) = original.register_keys(h) {
                    warn(e);
                }
                memory::shortcut(h, original.0["Cleanup"]["DoubleCtrl"] == true);
                if original.enabled(1) && !mouse::enable(h, original.selection_key()) {
                    warn("无法启用鼠标框选");
                }
            }
            continue;
        }
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    memory::shortcut(h, false);
    mouse::enable(h, 0);
    release_keys(h);
    WTSUnRegisterSessionNotification(h);
    if let Some(mut app) = APP.take() {
        app.meter.dismiss();
        app.meter.enable(h, false);
        if !app.eye.h.is_null() {
            DestroyWindow(app.eye.h);
        }
    }
    tray(h, NIM_DELETE);

    DestroyWindow(h);
}
fn main() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let lock = CreateMutexW(null_mut(), 0, w!("Local\\DeskBox"));
        if !lock.is_null() {
            if GetLastError() != ERROR_ALREADY_EXISTS {
                run()
            }
            CloseHandle(lock);
        }
    }
}
