#![windows_subsystem = "windows"]

mod bitmap;
mod draw;
mod eye;
mod geometry;
mod history;
mod live;
mod memory;
mod mouse;
mod ocr;
mod panel;
mod scroll;
mod settings;
mod shots;
mod taskbar;
mod ui;
mod update;
mod video;

use bitmap::{Bitmap, Image};
use geometry::{select, Area, Point};
use settings::*;
use shots::*;
use std::result::Result::Ok;
use std::{
    cell::RefCell,
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use ui::*;
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::{Gdi::*, GdiPlus::*},
        System::{
            DataExchange::{AddClipboardFormatListener, RemoveClipboardFormatListener},
            LibraryLoader::*,
            RemoteDesktop::*,
            Threading::CreateMutexW,
        },
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
};
const NAME: *const u16 = w!("DeskBox");
const HOTKEY_CAPTURE: u32 = WM_APP + 2;
const OPEN: u32 = WM_APP + 20;
const SCROLL_END: u32 = WM_APP + 33;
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

#[derive(Default)]
struct App {
    owner: HWND,
    cfg: Settings,
    overlay: Option<Overlay>,
    canvas: Option<draw::Canvas>,
    live: Vec<live::Live>,
    scroll: Option<Box<scroll::Scroll>>,
    history: history::History,
    listening: bool,
    paused: bool,
    ocr: Option<ocr::Job>,
    pins: Vec<Pin>,
    bin: Vec<Pin>,
    eye: eye::Eye,
    taskbar: u32,
    meter: taskbar::Meter,
}
thread_local! {static APP:RefCell<Option<App>>=const{RefCell::new(None)};}
impl App {
    unsafe fn configure_history(&mut self) {
        let h = self.owner;
        let enabled = self.cfg.tool(HISTORY);
        if !enabled {
            self.history = history::History::default();
            self.paused = false;
        } else {
            self.history.trim(&self.cfg);
        }
        if enabled && !self.paused {
            if !self.listening {
                self.listening = AddClipboardFormatListener(h) != 0;
                if !self.listening {
                    warn("无法监听剪贴板")
                }
            }
        } else if self.listening {
            RemoveClipboardFormatListener(h);
            self.listening = false;
        }
    }
    unsafe fn configure_input(&self) {
        memory::shortcut(self.owner, self.cfg.0["Cleanup"]["DoubleCtrl"] == true);
        let key = if self.cfg.enabled(1) {
            self.cfg.selection_key()
        } else {
            0
        };
        if !mouse::enable(self.owner, key) {
            warn("无法启用鼠标框选")
        }
    }
    unsafe fn apply(&mut self, old: Option<&Settings>) {
        let h = self.owner;
        self.configure_history();
        if !self.cfg.tool(OCR) {
            self.ocr = None;
            KillTimer(h, 15);
        }
        if !self.cfg.tool(LIVE) {
            self.live.clear()
        }
        if !self.cfg.tool(SCROLL) {
            self.scroll = None
        }
        if self
            .canvas
            .as_ref()
            .is_some_and(|s| !self.cfg.tool(if s.base.is_some() { EDIT } else { PEN }))
        {
            self.canvas = None
        }
        if self.overlay.is_some()
            && old.is_some_and(|o| {
                o.enabled(0) != self.cfg.enabled(0)
                    || CAPTURE_TOOLS.iter().any(|&i| o.tool(i) != self.cfg.tool(i))
            })
        {
            self.overlay = None;
        }
        self.configure_input();
        if old.is_none_or(|o| {
            o.enabled(3) != self.cfg.enabled(3) || o.0["Performance"] != self.cfg.0["Performance"]
        }) {
            self.meter.configure(&self.cfg);
            self.meter.enable(h, self.cfg.enabled(3));
        }
        if old.is_some_and(|o| o.topmost() != self.cfg.topmost()) {
            for pin in self.pins.iter().chain(&self.bin) {
                pin.set_topmost(self.cfg.topmost());
            }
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
    unsafe fn show_pin(&mut self, p: Option<Pin>) {
        if let Some(pin) = p {
            pin.set_topmost(self.cfg.topmost());
            ShowWindow(pin.h, SW_SHOW);
            SetForegroundWindow(pin.h);
            self.pins.push(pin)
        } else {
            warn("创建贴片失败。")
        }
    }
    fn can_draw(&self) -> bool {
        self.canvas.is_none()
            && self.overlay.is_none()
            && self.scroll.is_none()
            && self.eye.h.is_null()
    }
    unsafe fn annotate(&mut self, b: Bitmap, pos: Area) {
        self.canvas = draw::Canvas::new(Some(b), pos);
        if self.canvas.is_none() {
            warn("无法打开标注。")
        }
    }
    unsafe fn launch(&mut self, i: usize, target: HWND) {
        if !self.cfg.tool(i) {
            return;
        }
        if i == HISTORY {
            if let Some(pin) = self.history.show(self.owner, target) {
                self.show_pin(Some(pin))
            }
        } else if i == PEN && self.can_draw() {
            self.canvas = draw::Canvas::new(None, desktop());
            if self.canvas.is_none() {
                warn("无法创建画笔。")
            }
        }
    }
    unsafe fn capture_action(&mut self, action: Action) {
        let Some(o) = self.overlay.as_mut() else {
            return;
        };
        match action {
            Action::Cancel => {
                self.overlay = None;
                return;
            }
            Action::Tool(id) => return o.tool(id),
            _ => (),
        }
        let Some(a) = o.target else { return };
        if action == Action::Ocr && self.ocr.is_some() {
            return warn("正在识别上一张图片。");
        }
        let path = if action == Action::Save {
            let Some(path) = file(o.h, true) else { return };
            Some(path)
        } else {
            None
        };
        let Some(b) = o.output() else {
            return warn("无法裁剪图片，已保留选区。");
        };
        match action {
            Action::Copy if !b.copy(self.owner) => return warn("复制失败，已保留选区。"),
            Action::Save if path.is_some_and(|p| !b.save(&p)) => {
                return warn("保存失败，已保留选区。")
            }
            Action::Pin => {
                let Some(pin) = Pin::new(b, a.0, a.1) else {
                    return warn("创建贴片失败，已保留选区。");
                };
                self.overlay = None;
                return self.show_pin(Some(pin));
            }
            Action::Ocr => {
                ocr::start(self.owner, &mut self.ocr, &b);
                if self.ocr.is_none() {
                    return;
                }
            }
            _ => (),
        }
        self.overlay = None;
    }
    unsafe fn complete(&mut self, a: Area) {
        if let Some(o) = self.overlay.as_mut().filter(|o| o.wants_editor()) {
            o.lock();
            return;
        }
        let Some(o) = self.overlay.take() else { return };
        let mode = o.mode();
        if mode == Some(LIVE) {
            drop(o);
            if let Some(v) = live::Live::new(a) {
                self.live.push(v)
            } else {
                warn("无法显示动态贴片，请框选单个可见窗口。")
            }
            return;
        }
        let b = o.output();
        drop(o);
        let Some(b) = b else {
            return warn("裁剪截图失败");
        };
        match mode {
            Some(OCR) => ocr::start(self.owner, &mut self.ocr, &b),
            Some(SCROLL) => {
                self.scroll = scroll::Scroll::new(a, &b, self.owner);
                if self.scroll.is_none() {
                    warn("长截图启动失败，请调整区域大小或预留预览位置。")
                }
            }
            _ => self.show_pin(Pin::new(b, a.0, a.1)),
        }
    }
    unsafe fn capture(&mut self, mode: Option<usize>) {
        if !self.cfg.enabled(0)
            || !self.can_draw()
            || mode.is_some_and(|i| !CAPTURE_TOOLS.contains(&i) || !self.cfg.tool(i))
        {
            return;
        }
        self.overlay = Overlay::begin(&self.cfg, mode);
        if let Some(o) = &self.overlay {
            ShowWindow(o.h, SW_SHOW);
            SetForegroundWindow(o.h);
            SetTimer(o.h, 6, 30_000, None);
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
            1..=4 => {
                if id == 1
                    && self.cfg.enabled(0)
                    && (self.overlay.is_some()
                        || self.scroll.is_some()
                        || self.canvas.as_ref().is_some_and(|c| c.base.is_some()))
                {
                    return warn("请先完成或取消当前长截图或标注。");
                }
                let mut next = self.cfg.clone();
                let i = id as usize - 1;
                if id == 4 {
                    // Hidden -> monitor -> capsule -> hidden.
                    let visible = self.cfg.enabled(3);
                    let capsule = self.cfg.0["Performance"]["Capsule"] == true;
                    next.0["Modules"][MODULES[3]] = (!visible || !capsule).into();
                    next.0["Performance"]["Capsule"] = (visible && !capsule).into();
                } else {
                    next.0["Modules"][MODULES[i]] = (!next.enabled(i)).into();
                }
                let result = if id <= 3 {
                    release_keys(h);
                    next.register_keys(h)
                } else {
                    Ok(())
                };
                if let Err(e) = result
                    .map_err(std::io::Error::other)
                    .and_then(|_| next.save())
                {
                    if id <= 3 {
                        release_keys(h);
                        if let Err(message) = self.cfg.register_keys(h) {
                            warn(&message);
                        }
                    }
                    return warn(&format!("无法切换模块 {e}"));
                }
                let old = std::mem::replace(&mut self.cfg, next);
                self.apply(Some(&old));
            }
            5 => self.capture(None),
            52 if !self.bin.is_empty() => self.command(h, 99 + self.bin.len() as u32),
            50 if self.cfg.tool(HISTORY) => {
                self.paused = !self.paused;
                self.configure_history();
            }
            47 => {
                for v in &self.live {
                    v.pass(false)
                }
            }
            48 | 49 => {
                let Some(p) = self.pins.iter().find(|p| p.h == h) else {
                    return;
                };
                if id == 48 && self.cfg.tool(OCR) {
                    ocr::start(self.owner, &mut self.ocr, &p.bmp)
                } else if id == 49 && self.cfg.tool(EDIT) && self.canvas.is_none() {
                    let a = rect(h);
                    let Some(b) = p.bmp.part(Area(0, 0, p.bmp.w, p.bmp.h)) else {
                        return warn("无法读取贴片。");
                    };
                    self.annotate(b, Area(a.0, a.1, p.bmp.w, p.bmp.h));
                }
            }
            6 => self.eye.show(self.owner, &self.cfg, false),
            9 => {
                toggle_startup();
            }
            10 => self.bin.clear(),
            12 => {
                if (self.overlay.is_none()
                    && self.canvas.is_none()
                    && self.scroll.is_none()
                    && self.pins.is_empty())
                    || MessageBoxW(
                        h,
                        w!("退出后未保存的贴片、绘制和长截图将丢失。确定退出？"),
                        NAME,
                        MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING | MB_TOPMOST,
                    ) == IDYES
                {
                    PostQuitMessage(0)
                }
            }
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
                    let target = GetForegroundWindow();
                    let id = menu(h, &self.cfg, false, &self.bin, self.paused);
                    if (40..=46).contains(&id) {
                        self.launch(id as usize - 40, target)
                    } else {
                        self.command(h, id)
                    }
                }
                taskbar::CLEAN if w != 0 || self.cfg.0["Cleanup"]["DoubleCtrl"] == true => {
                    self.meter.start(h, w as HWND)
                }
                WM_TIMER if w == 7 => self.meter.tick(h),
                WM_TIMER if w == 5 && self.cfg.enabled(3) => self.meter.update(h),
                WM_HOTKEY if self.cfg.matches_hotkey(w, l) => match w {
                    98 => {
                        if self.overlay.is_none() && self.eye.h.is_null() {
                            mouse::keyboard();
                        }
                    }
                    40..=46 if STANDALONE.contains(&(w - 40)) => {
                        self.launch(w - 40, GetForegroundWindow())
                    }
                    5 | 40..=46 => {
                        if let Some(overlay) = &mut self.overlay {
                            overlay.switch_mode(w.checked_sub(40));
                        } else {
                            PostMessageW(h, HOTKEY_CAPTURE, w, 0);
                        }
                    }
                    10 => {
                        if !self.bin.is_empty()
                            && MessageBoxW(
                                h,
                                w!("确定清空贴片回收站？"),
                                w!("DeskBox"),
                                MB_YESNO | MB_DEFBUTTON2,
                            ) == IDYES
                        {
                            self.command(h, 10);
                        }
                    }
                    _ => self.command(h, w as u32),
                },
                HOTKEY_CAPTURE => self.capture(w.checked_sub(40)),
                WM_CLIPBOARDUPDATE if self.listening => self.history.update(&self.cfg, h),
                WM_TIMER if w == 15 => ocr::poll(self),
                SCROLL_END if self.scroll.as_ref().is_some_and(|s| s.h == l as HWND) => {
                    if w == 1 {
                        let pin = self.scroll.as_ref().unwrap().finish();
                        if pin.is_none() {
                            return warn("长截图生成失败，已保留预览。");
                        }
                        self.show_pin(pin);
                    }
                    self.scroll = None;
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
        if m == WM_KEYDOWN
            && l & (1 << 30) != 0
            && (draw::tool_key(w as u16).is_some() || w == VK_O as usize)
        {
            return;
        }
        if let Some(c) = self.canvas.as_mut().filter(|c| c.h == h) {
            if close {
                self.canvas = None
            } else if c.input(m, w, p) {
                let canvas = self.canvas.take().unwrap();
                if canvas.base.is_some() {
                    self.show_pin(canvas.finish())
                }
            }
            return;
        }
        if let Some(i) = self.live.iter().position(|s| s.h == h) {
            if m == WM_KEYDOWN && l & (1 << 30) != 0 {
                return;
            }
            if close || self.live[i].input(m, w, p) {
                self.live.swap_remove(i);
            }
            return;
        }
        if let Some(o) = self.overlay.as_mut().filter(|a| a.h == h) {
            if close
                || m == WM_RBUTTONUP
                || (matches!(m, WM_KEYUP | WM_SYSKEYUP) && w == VK_ESCAPE as usize)
                || (m == WM_TIMER && w == 6 && !o.locked())
            {
                self.overlay = None;
                return;
            }
            if matches!(m, WM_SYSKEYDOWN | WM_KEYDOWN)
                && w == VK_MENU as usize
                && l & (1 << 30) == 0
            {
                o.toggle_lens();
                return;
            }
            if m == WM_KEYDOWN && w != VK_TAB as usize {
                if let Some(action) = o.shortcut(w as u16) {
                    if o.target.is_some() && !o.locked() && GetCapture() != h {
                        o.lock();
                    }
                    self.capture_action(action);
                }
                return;
            }
            if o.locked() {
                if let Some(action) = o.edit(m, w, p) {
                    self.capture_action(action);
                }
                return;
            }
            if m == WM_KEYDOWN && w == VK_TAB as usize {
                if l & (1 << 30) == 0 {
                    o.cycle();
                }
                return;
            }
            if m == WM_LBUTTONDOWN && o.choose(p) {
                return;
            }
            if o.mode() == Some(PICK) && m == WM_LBUTTONDOWN {
                let rgb = GetPixel(o.screen.dc, p.0 - o.bounds.0, p.1 - o.bounds.1);
                self.overlay = None;
                if rgb == CLR_INVALID
                    || !bitmap::text(
                        self.owner,
                        &color_text(rgb, self.cfg.0["Picker"]["Format"].as_u64().unwrap_or(0)),
                    )
                {
                    warn("取色失败。")
                }
                return;
            }
            if matches!(m, WM_CANCELMODE | WM_CAPTURECHANGED) {
                self.overlay = None;
                return;
            }
            match m {
                WM_LBUTTONDOWN | WM_MOUSEMOVE => o.update(p, m == WM_LBUTTONDOWN),
                WM_LBUTTONUP if GetCapture() == h => {
                    o.update(p, false);
                    ReleaseCapture();
                    if let Some(a) = o.target {
                        self.complete(a)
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
                    VK_S => self.command(h, 33),
                    VK_0 => self.command(h, 34),
                    VK_R => self.command(h, 35),
                    VK_H => self.command(h, 36),
                    VK_J => self.command(h, 37),
                    VK_O => self.command(h, 48),
                    VK_E | VK_I => self.command(h, 49),
                    _ => (),
                }
            } else if m == WM_RBUTTONUP {
                self.command(h, menu(h, &self.cfg, true, &self.bin, self.paused))
            } else {
                self.pins[i].input(m, w, p)
            }
        }
    }
    unsafe fn paint(&self, h: HWND, dc: HDC) {
        if let Some(c) = self.canvas.as_ref().filter(|c| c.owns(h)) {
            c.paint(h, dc)
        } else if let Some(o) = self.overlay.as_ref().filter(|o| o.h == h) {
            o.paint(dc)
        } else if self.eye.h == h {
            self.eye.paint(dc, &self.cfg)
        } else if let Some(p) = self.pins.iter().find(|p| p.h == h) {
            p.paint(dc)
        }
    }
}
fn color_text(rgb: u32, format: u64) -> String {
    let (r, g, b) = (rgb & 255, rgb >> 8 & 255, rgb >> 16 & 255);
    match format {
        1 => format!("rgb({r}, {g}, {b})"),
        2 => format!(
            "new Color({:.3}f, {:.3}f, {:.3}f, 1f)",
            r as f64 / 255.,
            g as f64 / 255.,
            b as f64 / 255.
        ),
        _ => format!("#{r:02X}{g:02X}{b:02X}"),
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
            | WM_CLIPBOARDUPDATE
            | SCROLL_END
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
        warn(&e);
    }
    app.apply(None);
    APP.set(Some(app));
    let mut msg = zeroed();
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        if msg.hwnd == h && msg.message == OPEN {
            if let Some(active) = APP.with_borrow(|a| {
                a.as_ref().and_then(|s| {
                    s.canvas
                        .as_ref()
                        .map(|c| c.h)
                        .or_else(|| s.overlay.as_ref().map(|o| o.h))
                        .or_else(|| s.scroll.as_ref().map(|v| v.h))
                })
            }) {
                SetForegroundWindow(active);
                warn("请先完成或取消当前绘制、长截图，再打开设置。");
                continue;
            }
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
                APP.with_borrow(|s| {
                    let app = s.as_ref().unwrap();
                    if let Err(e) = app.cfg.register_keys(h) {
                        warn(&e);
                    }
                    app.configure_input();
                });
            }
            continue;
        }
        let dialog = APP.with_borrow(|a| a.as_ref().and_then(|s| s.scroll.as_ref().map(|s| s.h)));
        if dialog.is_some_and(|d| IsDialogMessageW(d, &msg) != 0) {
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
        if app.listening {
            RemoveClipboardFormatListener(h);
        }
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
