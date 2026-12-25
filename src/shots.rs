use super::*;
mod controls;
pub use controls::Action;

const BLUE: u32 = 0xff9020;
const PANEL: u32 = 0x292423;
unsafe fn monitor_at((x, y): Point, fallback: Area) -> Area {
    let m = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
    let mut info: MONITORINFO = zeroed();
    info.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(m, &mut info) == 0 {
        return fallback;
    }
    let r = info.rcMonitor;
    Area(r.left, r.top, r.right - r.left, r.bottom - r.top)
}
unsafe fn fill(dc: HDC, Area(x, y, w, h): Area, c: u32) {
    SetDCBrushColor(dc, c);
    FillRect(
        dc,
        &RECT {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        },
        GetStockObject(DC_BRUSH),
    );
}
unsafe fn markers(dc: HDC, Area(x, y, w, h): Area) {
    if w.min(h) >= 24 {
        let old = SelectObject(dc, GetStockObject(DC_BRUSH));
        let pen = SelectObject(dc, GetStockObject(WHITE_PEN));
        SetDCBrushColor(dc, BLUE);
        for a in [0, w / 2, w] {
            for b in [0, h / 2, h] {
                if a == w / 2 && b == h / 2 {
                    continue;
                }
                Ellipse(dc, x + a - 5, y + b - 5, x + a + 6, y + b + 6);
            }
        }
        SelectObject(dc, old);
        SelectObject(dc, pen);
    }
}

struct Toolbar {
    label_font: std::cell::OnceCell<HFONT>,
    key_font: std::cell::OnceCell<HFONT>,
    icon_font: std::cell::OnceCell<HFONT>,
    help_font: std::cell::OnceCell<HFONT>,
    key: (&'static str, u16),
    shortcuts: Vec<Vec<u16>>,
    tools: Vec<usize>,
    selected: usize,
    bottom: bool,
    unit: i32,
}
impl Drop for Toolbar {
    fn drop(&mut self) {
        for font in [
            &self.label_font,
            &self.key_font,
            &self.icon_font,
            &self.help_font,
        ] {
            if let Some(&f) = font.get() {
                unsafe {
                    DeleteObject(f);
                }
            }
        }
    }
}
impl Toolbar {
    unsafe fn new(cfg: &Settings, dpi: u32, mode: Option<usize>) -> Self {
        let tools: Vec<_> = CAPTURE_TOOLS.into_iter().filter(|&i| cfg.tool(i)).collect();
        let mut bar = Self {
            label_font: Default::default(),
            key_font: Default::default(),
            icon_font: Default::default(),
            help_font: Default::default(),
            key: cfg.toolbar_key(),
            shortcuts: std::iter::once("Screenshot")
                .chain(tools.iter().map(|&i| TOOLS[i].0))
                .map(|name| wide(&cfg.shortcut_text(name)))
                .collect(),
            tools,
            selected: 0,
            bottom: false,
            unit: (dpi.max(96) as i32 * 42 + 48) / 96,
        };
        bar.selected = bar.slot(mode).unwrap_or(0);
        bar
    }
    fn slot(&self, mode: Option<usize>) -> Option<usize> {
        match mode {
            None => Some(0),
            Some(i) => self
                .tools
                .iter()
                .position(|&v| v == i)
                .map(|index| index + 1),
        }
    }
    fn height(&self) -> i32 {
        self.unit * 4 / 3
    }
    fn area(&self, Area(x, y, w, h): Area) -> Area {
        let slots = self.tools.len() as i32 * 2 + 3;
        let width = slots * (self.unit * 5 / 4).min(w / slots);
        let top = if self.bottom {
            y + h - self.height() - 16
        } else {
            y + 16
        };
        Area(x + (w - width) / 2, top, width, self.height())
    }
    fn hit(&self, monitor: Area, p: Point) -> Option<usize> {
        if self.tools.is_empty() {
            return None;
        }
        let a = self.area(monitor);
        if !a.contains(p) {
            return None;
        }
        let step = a.2 / (self.tools.len() as i32 * 2 + 3);
        Some(((p.0 - a.0) / (2 * step.max(1))) as usize)
    }
    unsafe fn paint(&self, h: HWND, dc: HDC, bounds: Area, monitor: Area, p: Point) {
        if self.tools.is_empty() {
            return;
        }
        let Area(x, y, width, height) = self.area(monitor);
        let (x, y) = (x - bounds.0, y - bounds.1);
        let mut r = RECT {
            left: x,
            top: y,
            right: x + width,
            bottom: y + height,
        };
        if RectVisible(dc, &r) == 0 {
            return;
        }
        panel::block(dc, r, 0x33271f, 0x625244, 16);
        let step = width / (self.tools.len() as i32 * 2 + 3);
        let hover = self.hit(monitor, p);
        let font = *self
            .help_font
            .get_or_init(|| panel::font(h, 14, 500, false));
        let old = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT as i32);
        for (i, name) in std::iter::once("普通截图")
            .chain(self.tools.iter().map(|&i| TOOLS[i].1))
            .chain([if self.bottom { "↑" } else { "↓" }])
            .enumerate()
        {
            r.left = x + 2 * i as i32 * step + 4;
            r.right = (r.left + 2 * step - 8).min(x + width - 4);
            r.top = y + 4;
            r.bottom = y + height - 4;
            if i == self.selected || hover == Some(i) {
                let color = if i == self.selected {
                    0xd66816
                } else {
                    0x544333
                };
                panel::block(dc, r, color, color, 12);
            }
            SetTextColor(
                dc,
                if i == self.selected {
                    0xffffff
                } else {
                    0xffe9da
                },
            );
            let key = self.shortcuts.get(i);
            let mut key_rect = r;
            if key.is_some() {
                r.bottom = y + height * 8 / 15;
                key_rect.top = r.bottom;
            }
            let flags = DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS;
            DrawTextW(dc, wide(name).as_ptr(), -1, &mut r, flags);
            let Some(key) = key else { continue };
            SetTextColor(
                dc,
                if i == self.selected {
                    0xffffff
                } else {
                    0xe7c6b8
                },
            );
            let key_font = *self.key_font.get_or_init(|| panel::font(h, 12, 400, false));
            let old_key_font = SelectObject(dc, key_font);
            DrawTextW(dc, key.as_ptr(), -1, &mut key_rect, flags);
            SelectObject(dc, old_key_font);
        }
        SelectObject(dc, old);
    }
}
pub struct Overlay {
    editor: Option<draw::Canvas>,
    toolbar: Toolbar,
    pub h: HWND,
    pub screen: Bitmap,
    pub bounds: Area,
    windows: Vec<Area>,
    start: Option<Point>,
    pub target: Option<Area>,
    pointer: Point,
    lens: bool,
    monitor: Area,
}
unsafe extern "system" fn collect(h: HWND, p: isize) -> i32 {
    if IsWindowVisible(h) != 0 && IsIconic(h) == 0 && h != GetShellWindow() {
        let a = rect(h);
        if a.2.min(a.3) >= 100 {
            (*(p as *mut Vec<Area>)).push(a)
        }
    }
    1
}
impl Overlay {
    pub fn mode(&self) -> Option<usize> {
        self.toolbar
            .selected
            .checked_sub(1)
            .map(|i| self.toolbar.tools[i])
    }
    unsafe fn invalidate_bar(&self) {
        if self.toolbar.tools.is_empty() {
            return;
        }
        let Area(x, y, w, h) = self.toolbar.area(self.monitor);
        let (x, y) = (x - self.bounds.0, y - self.bounds.1);
        InvalidateRect(
            self.h,
            &RECT {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            0,
        );
    }
    unsafe fn select_slot(&mut self, slot: usize, p: Point) {
        if self.start.is_some() || self.locked() {
            return;
        }
        self.toolbar.selected = slot;
        self.update(p, false);
        self.invalidate_bar();
        SetTimer(self.h, 6, 30_000, None);
    }
    pub unsafe fn switch_mode(&mut self, mode: Option<usize>) {
        if let Some(slot) = self.toolbar.slot(mode) {
            self.select_slot(slot, self.pointer);
        }
    }
    pub unsafe fn choose(&mut self, p: Point) -> bool {
        if self.start.is_some() {
            return false;
        }
        let Some(slot) = self.toolbar.hit(self.monitor, p) else {
            return false;
        };
        if slot > self.toolbar.tools.len() {
            self.toolbar.bottom = !self.toolbar.bottom;
            self.update(p, false);
            InvalidateRect(self.h, null(), 0);
        } else {
            self.select_slot(slot, p);
        }
        true
    }
    pub unsafe fn cycle(&mut self) {
        if !self.toolbar.tools.is_empty() {
            self.select_slot(
                (self.toolbar.selected + 1) % (self.toolbar.tools.len() + 1),
                self.pointer,
            );
        }
    }
    fn lens_origin(&self) -> Point {
        let Area(l, t, w, h) = self.monitor;
        let (x, y) = self.pointer;
        let place = |a: i32, start: i32, length: i32, size: i32| {
            let p = if a + 24 + size <= start + length {
                a + 24
            } else {
                a - 24 - size
            };
            p.max(start + 1)
        };
        (
            place(x, l, w, 170) - self.bounds.0,
            place(y, t, h, 220) - self.bounds.1,
        )
    }
    unsafe fn invalidate_lens(&self) {
        if self.lens && !self.h.is_null() {
            let (x, y) = self.lens_origin();
            InvalidateRect(
                self.h,
                &RECT {
                    left: x - 1,
                    top: y - 1,
                    right: x + 169,
                    bottom: y + 217,
                },
                0,
            );
        }
    }
    pub unsafe fn toggle_lens(&mut self) {
        if !self.lens && self.editor.as_ref().is_some_and(draw::Canvas::masked) {
            return;
        }
        self.invalidate_lens();
        self.lens = !self.lens;
        self.invalidate_lens();
    }
    unsafe fn paint_lens(&self, dc: HDC) {
        let (x, y) = self.lens_origin();
        let (cx, cy) = self.pointer;
        fill(dc, Area(x, y, 168, 216), PANEL);
        let c = self
            .screen
            .magnify(dc, (x, y), (cx - self.bounds.0, cy - self.bounds.1));
        for d in [0, 89] {
            fill(dc, Area(x + d, y + 84, 79, 1), BLUE);
            fill(dc, Area(x + 84, y + d, 1, 79), BLUE);
        }
        outline(dc, Area(x + 79, y + 79, 10, 10), 0xffffff);
        outline(dc, Area(x - 1, y - 1, 170, 170), 0xffffff);
        label(dc, x + 8, y + 173, &format!("X {cx}   Y {cy}"));
        fill(dc, Area(x + 8, y + 195, 13, 13), c);
        outline(dc, Area(x + 8, y + 195, 13, 13), 0xffffff);
        label(
            dc,
            x + 28,
            y + 193,
            &format!(
                "#{:02X}{:02X}{:02X}    8×",
                c & 255,
                (c >> 8) & 255,
                (c >> 16) & 255
            ),
        );
    }
    fn thickness(&self) -> i32 {
        let dpi = unsafe { GetDpiForWindow(self.h) }.max(96);
        ((3 * dpi + 48) / 96) as i32
    }
    pub unsafe fn cancel_drag(&mut self) {
        self.start = None;
        InvalidateRect(self.h, null(), 0);
    }
    pub unsafe fn begin(cfg: &Settings, mode: Option<usize>) -> Option<Self> {
        let bounds = desktop();
        let mut windows = Vec::new();
        EnumWindows(Some(collect), &mut windows as *mut _ as isize);
        let screen = Bitmap::capture(bounds)?;
        let h = popup(bounds, true, 0)?;
        let pt = cursor();
        let target = if mode == Some(PICK) {
            None
        } else {
            select(pt, pt, &windows).and_then(|r| r.clip(bounds))
        };
        Some(Self {
            editor: None,
            toolbar: Toolbar::new(cfg, GetDpiForWindow(h), mode),
            monitor: monitor_at(pt, bounds),
            pointer: pt,
            lens: true,
            h,
            screen,
            bounds,
            windows,
            start: None,
            target,
        })
    }
    pub unsafe fn update(&mut self, p: Point, down: bool) {
        if self.pointer != p {
            let moved_monitor = !self.monitor.contains(p);
            if self.start.is_none()
                && (moved_monitor
                    || self.toolbar.hit(self.monitor, self.pointer)
                        != self.toolbar.hit(self.monitor, p))
            {
                self.invalidate_bar();
            }
            self.invalidate_lens();
            self.pointer = p;
            if moved_monitor {
                self.monitor = monitor_at(p, self.bounds);
                self.invalidate_bar();
                InvalidateRect(self.h, null(), 0);
            }
            self.invalidate_lens();
        }
        if down {
            InvalidateRect(self.h, null(), 0);
            SetCapture(self.h);
            self.start = Some(p)
        }
        let next = if self.mode() == Some(PICK)
            || (self.start.is_none() && self.toolbar.hit(self.monitor, p).is_some())
        {
            None
        } else {
            select(self.start.unwrap_or(p), p, &self.windows).and_then(|r| r.clip(self.bounds))
        };
        if self.target != next {
            for a in [self.target, next].into_iter().flatten() {
                self.invalidate_target(a);
            }
            self.target = next;
        }
    }
    fn target_rect(&self, Area(x, y, w, h): Area) -> RECT {
        let margin = self.thickness() + 6;
        let left = x - self.bounds.0;
        let top = y - self.bounds.1;
        RECT {
            left: (left - margin).min(self.bounds.2 - 135),
            top: top - margin - 24,
            right: left + w.max(180) + margin,
            bottom: top + h + margin + 26,
        }
    }
    unsafe fn invalidate_target(&self, a: Area) {
        if !self.h.is_null() {
            InvalidateRect(self.h, &self.target_rect(a), 0);
        }
    }

    pub unsafe fn paint(&self, dc: HDC) {
        let Area(l, t, w, h) = self.bounds;
        self.screen.draw(dc, Area(0, 0, w, h));
        let state = SaveDC(dc);
        let font = *self
            .toolbar
            .label_font
            .get_or_init(|| CreateFontW(-14, 0, 0, 0, 500, 0, 0, 0, 1, 0, 0, 5, 0, w!("Segoe UI")));
        SelectObject(dc, font);
        if let Some(Area(x, y, w, h)) = self
            .target
            .filter(|a| RectVisible(dc, &self.target_rect(*a)) != 0)
        {
            let x = x - l;
            let y = y - t;
            let margin = self.thickness() + 1;
            // Paint outside the crop, moving the frame inward only at screen edges.
            let left = (x - margin).max(0);
            let top = (y - margin).max(0);
            let right = (x + w + margin).min(self.bounds.2);
            let bottom = (y + h + margin).min(self.bounds.3);
            let layers = margin
                .min((right - left + 1) / 2)
                .min((bottom - top + 1) / 2);
            for d in 0..layers {
                outline(
                    dc,
                    Area(
                        left + d,
                        top + d,
                        right - left - 2 * d,
                        bottom - top - 2 * d,
                    ),
                    if d == 0 { 0x402010 } else { 0xff9020 },
                );
            }
            markers(dc, Area(x, y, w, h));
            let label_y = if y >= margin + 24 {
                y - margin - 24
            } else if bottom + 25 <= self.bounds.3 {
                bottom + 2
            } else {
                (y + 6).max(0)
            };
            let label_x = x.min((self.bounds.2 - 135).max(0));
            label(dc, label_x, label_y, &format!("  {w} × {h} px  "));
        }
        if self.editor.is_some() {
            self.paint_editor(dc);
        } else if self.start.is_none() {
            self.toolbar
                .paint(self.h, dc, self.bounds, self.monitor, self.pointer);
            self.paint_help(dc);
        }
        if self.lens
            && (self.locked()
                || self.start.is_some()
                || self.toolbar.hit(self.monitor, self.pointer).is_none())
        {
            self.paint_lens(dc);
        }
        RestoreDC(dc, state);
    }
}
pub struct Pin {
    pub h: HWND,
    pub bmp: Bitmap,
    zoom: i32,
    compact: Option<Point>,
    drag: Option<Point>,
}
impl Pin {
    pub unsafe fn new(bmp: Bitmap, x: i32, y: i32) -> Option<Self> {
        let h = popup(Area(x, y, bmp.w, bmp.h), false, 0)?;
        Some(Self {
            h,
            bmp,
            zoom: 100,
            compact: None,
            drag: None,
        })
    }
    fn scaled(&self) -> Point {
        Area(0, 0, self.bmp.w, self.bmp.h).scaled(self.zoom)
    }
    pub unsafe fn set_topmost(&self, top: bool) {
        SetWindowPos(
            self.h,
            if top { HWND_TOPMOST } else { HWND_NOTOPMOST },
            0,
            0,
            0,
            0,
            SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE,
        );
    }
    unsafe fn resize(&self) {
        let (w, h) = if self.compact.is_some() {
            (50, 50)
        } else {
            self.scaled()
        };
        SetWindowPos(
            self.h,
            null_mut(),
            0,
            0,
            w,
            h,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        InvalidateRect(self.h, null(), 0);
    }
    pub unsafe fn paint(&self, dc: HDC) {
        let (w, h) = self.scaled();
        if let Some((x, y)) = self.compact {
            PatBlt(dc, 0, 0, 50, 50, BLACKNESS);
            self.bmp.draw(dc, Area(25 - x, 25 - y, w, h));
            outline(dc, Area(0, 0, 50, 50), 0xffffff);
        } else {
            self.bmp.draw(dc, Area(0, 0, w, h));
            if w.min(h) > 24 {
                PatBlt(dc, 0, 0, 48, 2, WHITENESS);
                PatBlt(dc, 0, 0, 2, 48, WHITENESS);
            }
        }
    }
    pub unsafe fn input(&mut self, msg: u32, w: usize, p: Point) {
        match msg {
            WM_LBUTTONDBLCLK => {
                let Area(x, y, _, _) = rect(self.h);
                let (dx, dy) = if let Some((a, b)) = self.compact.take() {
                    (25 - a, 25 - b)
                } else {
                    let (a, b) = (p.0 - x, p.1 - y);
                    self.compact = Some((a, b));
                    (a - 25, b - 25)
                };
                SetWindowPos(
                    self.h,
                    null_mut(),
                    x + dx,
                    y + dy,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER,
                );
                self.resize();
            }
            WM_MOUSEWHEEL if w & 8 != 0 && self.compact.is_none() => {
                let delta = (w >> 16) as i16 as i32;
                self.zoom =
                    (self.zoom + delta.signum() * (delta.abs() / 120).max(1) * 10).clamp(10, 500);
                self.resize();
            }
            _ => drag_window(self.h, &mut self.drag, msg, w, p),
        }
    }
    pub unsafe fn action(&mut self, cmd: u32) -> bool {
        match cmd {
            30 => return true,
            31 | 32 => {
                if !self.bmp.copy(self.h) {
                    warn("未能复制图片，贴片已保留。请稍后重试。")
                } else {
                    return cmd == 32;
                }
            }
            33 => {
                if let Some(path) = file(self.h, true) {
                    if !self.bmp.save(&path) {
                        warn("保存失败，请检查文件名和写入权限。")
                    }
                }
            }
            34..=37 => {
                if cmd == 34 {
                    self.zoom = 100
                } else if !self.bmp.transform(
                    [Rotate90FlipNone, RotateNoneFlipX, RotateNoneFlipY][(cmd - 35) as usize],
                ) {
                    warn("变换失败");
                    return false;
                }
                self.compact = None;
                self.resize();
            }
            _ => (),
        }
        false
    }
}
impl Drop for Pin {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.h);
        }
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe {
            KillTimer(self.h, 6);
            if GetCapture() == self.h {
                ReleaseCapture();
            }
            DestroyWindow(self.h);
        }
    }
}
