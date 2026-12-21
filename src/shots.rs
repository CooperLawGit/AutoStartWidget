use super::*;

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

pub struct Overlay {
    pub h: HWND,
    screen: Bitmap,
    bounds: Area,
    windows: Vec<Area>,
    start: Option<Point>,
    target: Option<Area>,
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
    pub fn lens_origin(&self) -> Point {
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
    pub fn cancel_drag(&mut self) {
        self.start = None;
    }
    pub fn has_target(&self) -> bool {
        self.target.is_some()
    }
    pub unsafe fn begin() -> Option<Self> {
        let bounds = desktop();
        let mut windows = Vec::new();
        EnumWindows(Some(collect), &mut windows as *mut _ as isize);
        let screen = Bitmap::capture(bounds)?;
        let h = popup(bounds, true, 0)?;
        let pt = cursor();
        let target = select(pt, pt, &windows).and_then(|r| r.clip(bounds));
        Some(Self {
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
            self.invalidate_lens();
            self.pointer = p;
            if !self.monitor.contains(p) {
                self.monitor = monitor_at(p, self.bounds)
            }
            self.invalidate_lens();
        }
        if down {
            SetCapture(self.h);
            self.start = Some(p)
        }
        let next =
            select(self.start.unwrap_or(p), p, &self.windows).and_then(|r| r.clip(self.bounds));
        if self.target != next {
            let margin = self.thickness() + 6;
            for Area(x, y, w, h) in [self.target, next].into_iter().flatten() {
                let x = x - self.bounds.0;
                let y = y - self.bounds.1;
                let r = RECT {
                    left: (x - margin).min(self.bounds.2 - 135),
                    top: y - 24 - margin,
                    right: x + w.max(180) + margin,
                    bottom: y + h.max(24) + margin,
                };
                if !self.h.is_null() {
                    InvalidateRect(self.h, &r, 0);
                }
            }
            self.target = next;
        }
    }
    pub unsafe fn finish(&self, top: bool) -> Option<Pin> {
        let Area(x, y, w, h) = self.target?;
        let b = self
            .screen
            .part(Area(x - self.bounds.0, y - self.bounds.1, w, h))?;
        Pin::new(b, x, y, top)
    }
    pub unsafe fn paint(&self, dc: HDC) {
        let Area(l, t, w, h) = self.bounds;
        self.screen.draw(dc, Area(0, 0, w, h));
        let state = SaveDC(dc);
        let font = CreateFontW(-14, 0, 0, 0, 500, 0, 0, 0, 1, 0, 0, 5, 0, w!("Segoe UI"));
        SelectObject(dc, font);
        if let Some(Area(x, y, w, h)) = self.target {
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
        if self.lens {
            self.paint_lens(dc);
        }
        RestoreDC(dc, state);
        DeleteObject(font);
    }
}
pub struct Pin {
    pub h: HWND,
    pub bmp: Bitmap,
    pub zoom: i32,
    compact: Option<Point>,
    pub drag: Option<Point>,
}
impl Pin {
    pub unsafe fn new(bmp: Bitmap, x: i32, y: i32, top: bool) -> Option<Self> {
        let h = popup(Area(x, y, bmp.w, bmp.h), top, 0)?;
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
    pub unsafe fn resize(&self) {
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
        let Area(x, y, _, _) = rect(self.h);
        match msg {
            WM_LBUTTONDOWN => {
                SetCapture(self.h);
                self.drag = Some((p.0 - x, p.1 - y));
            }
            WM_MOUSEMOVE if w & 1 != 0 => {
                if let Some((a, b)) = self.drag {
                    SetWindowPos(
                        self.h,
                        null_mut(),
                        p.0 - a,
                        p.1 - b,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOZORDER,
                    );
                }
            }
            WM_LBUTTONUP => {
                self.drag = None;
                ReleaseCapture();
            }
            WM_LBUTTONDBLCLK => {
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
            _ => (),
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
            DestroyWindow(self.h);
        }
    }
}
