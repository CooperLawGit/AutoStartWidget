use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Copy,
    Save,
    Pin,
    Cancel,
    Ocr,
    Tool(u32),
}
use Action::*;

const BUTTONS: &[(Action, &str, &str)] = &[
    (Tool(8), "", "切换颜色  C"),
    (Tool(9), "\u{e8fd}", "切换粗细  B"),
    (Tool(2), "", "矩形  1"),
    (Tool(3), "", "椭圆  2"),
    (Tool(4), "", "箭头  3"),
    (Tool(14), "", "直线  4"),
    (Tool(1), "\u{e70f}", "画笔  5"),
    (Tool(6), "\u{e80a}", "隐私马赛克  6"),
    (Tool(5), "\u{e8d2}", "文字  7"),
    (Tool(7), "", "编号  8"),
    (Tool(10), "\u{e7a7}", "撤销  Ctrl+Z"),
    (Pin, "\u{e718}", "贴到屏幕  Ctrl+T"),
    (Ocr, "", "提取文字  O"),
    (Save, "\u{e896}", "保存  Ctrl+S"),
    (Cancel, "\u{e711}", "取消  Esc"),
    (Copy, "\u{e73e}", "复制  Ctrl+C"),
];
fn box_at(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
unsafe fn caption(dc: HDC, mut r: RECT, s: &str, color: u32) {
    SetTextColor(dc, color);
    DrawTextW(
        dc,
        wide(s).as_ptr(),
        -1,
        &mut r,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
}
impl Overlay {
    fn buttons(&self) -> impl Iterator<Item = &'static (Action, &'static str, &'static str)> + '_ {
        BUTTONS.iter().filter(|(cmd, _, _)| match cmd {
            Tool(_) => self.toolbar.tools.contains(&EDIT),
            Ocr => self.toolbar.tools.contains(&OCR),
            _ => true,
        })
    }
    fn strip(&self) -> Area {
        let Area(x, y, w, h) = self.target.unwrap();
        let Area(l, t, mw, mh) = self.monitor;
        let count = self.buttons().count() as i32;
        let unit = self.toolbar.unit.min((mw - 16) / count).max(1);
        let width = unit * count;
        let left = (x + w - width).clamp(l + 8, (l + mw - width - 8).max(l + 8));
        let top = if y + h + unit + 14 <= t + mh {
            y + h + 10
        } else if y - unit - 10 >= t {
            y - unit - 10
        } else {
            t + mh - unit - 8
        };
        Area(left, top, width, unit)
    }
    fn slot(&self, a: Area, p: Point) -> Option<usize> {
        if !a.contains(p) {
            return None;
        }
        Some(((p.0 - a.0) / a.3) as usize)
    }
    fn button(&self, p: Point) -> Option<Action> {
        self.buttons().nth(self.slot(self.strip(), p)?).map(|v| v.0)
    }
    pub fn locked(&self) -> bool {
        self.editor.is_some()
    }
    pub unsafe fn wants_editor(&self) -> bool {
        match self.mode() {
            Some(EDIT) => true,
            None => GetKeyState(self.toolbar.key.1 as i32) < 0,
            _ => false,
        }
    }
    pub unsafe fn lock(&mut self) {
        let Some(a) = self.target else { return };
        self.start = None;
        self.editor = Some(draw::Canvas::embedded(self.h, a));
        if self.mode() == Some(EDIT) {
            self.tool(1);
        }
        self.lens = false;
        KillTimer(self.h, 6);
        InvalidateRect(self.h, null(), 0);
    }
    pub unsafe fn output(&self) -> Option<Bitmap> {
        let Area(x, y, w, h) = self.target?;
        let b = self
            .screen
            .part(Area(x - self.bounds.0, y - self.bounds.1, w, h))?;
        if self
            .editor
            .as_ref()
            .is_some_and(|editor| !editor.render(b.dc))
        {
            return None;
        }
        Some(b)
    }
    pub unsafe fn nudge(&mut self, dx: i32, dy: i32) {
        let Some(Area(x, y, w, h)) = self.target else {
            return;
        };
        let Area(l, t, mw, mh) = self.bounds;
        let a = Area(
            (x + dx).clamp(l, l + mw - w),
            (y + dy).clamp(t, t + mh - h),
            w,
            h,
        );
        if self.target == Some(a) {
            return;
        }
        self.invalidate_editor();
        self.target = Some(a);
        if let Some(c) = &mut self.editor {
            c.region = Some(a);
        }
        self.invalidate_editor();
    }
    unsafe fn invalidate_editor(&self) {
        self.invalidate_target(self.target.unwrap());
        self.invalidate_strip();
    }
    unsafe fn invalidate_strip(&self) {
        let Area(x, y, w, u) = self.strip();
        InvalidateRect(
            self.h,
            &box_at(x - self.bounds.0, y - self.bounds.1 - u, w, u * 3),
            0,
        );
    }
    pub unsafe fn shortcut(&mut self, key: u16) -> Option<Action> {
        if (self.start.is_some() || self.editor.as_ref().is_some_and(|c| c.drawing))
            && (!matches!(key, VK_W | VK_A | VK_S | VK_D) || GetKeyState(VK_CONTROL as i32) < 0)
        {
            return None;
        }
        if GetKeyState(VK_CONTROL as i32) < 0 {
            if !matches!(self.mode(), None | Some(EDIT)) {
                return None;
            }
            return match key {
                VK_C => Some(Copy),
                VK_T => Some(Pin),
                VK_S => Some(Save),
                VK_Z if self.locked() => Some(Tool(10)),
                _ => None,
            };
        }
        if self.locked() {
            if key == VK_O && self.toolbar.tools.contains(&OCR) {
                return Some(Ocr);
            }
            if self.toolbar.tools.contains(&EDIT) {
                if let Some(id) = draw::tool_key(key) {
                    return Some(Tool(id));
                }
            }
        }
        if key == VK_RETURN && matches!(self.mode(), None | Some(EDIT)) {
            return Some(Pin);
        }
        let (dx, dy) = match key {
            VK_W | VK_UP => (0, -1),
            VK_S | VK_DOWN => (0, 1),
            VK_A | VK_LEFT => (-1, 0),
            VK_D | VK_RIGHT => (1, 0),
            _ => return None,
        };
        if matches!(key, VK_W | VK_A | VK_S | VK_D) {
            let (x, y) = self.pointer;
            SetCursorPos(x + dx, y + dy);
        } else if self.target.is_some() && matches!(self.mode(), None | Some(EDIT)) {
            if !self.locked() {
                self.lock();
            }
            self.nudge(dx, dy);
        }
        None
    }
    pub unsafe fn edit(&mut self, m: u32, w: usize, p: Point) -> Option<Action> {
        let a = self.target?;
        let drawing = self.editor.as_ref()?.drawing;
        if let Some(anchor) = self.start {
            if matches!(m, WM_MOUSEMOVE | WM_LBUTTONUP) {
                self.invalidate_lens();
                self.pointer = p;
                let (dx, dy) = (p.0 - anchor.0, p.1 - anchor.1);
                self.nudge(dx, dy);
                self.invalidate_lens();
                self.start = Some((
                    anchor.0 + self.target?.0 - a.0,
                    anchor.1 + self.target?.1 - a.1,
                ));
            }
            if matches!(m, WM_LBUTTONUP | WM_CAPTURECHANGED | WM_CANCELMODE) {
                self.start = None;
                if GetCapture() == self.h {
                    ReleaseCapture();
                }
                if !self.monitor.contains(self.pointer) {
                    self.invalidate_strip();
                    self.invalidate_lens();
                    self.monitor = monitor_at(self.pointer, self.bounds);
                    self.invalidate_strip();
                    self.invalidate_lens();
                }
            }
            return None;
        }
        if m == WM_MOUSEMOVE {
            let strip = self.strip();
            let old = self.slot(strip, self.pointer);
            let next = self.slot(strip, p);
            self.invalidate_lens();
            self.pointer = p;
            self.invalidate_lens();
            if old != next {
                let Area(x, y, w, u) = strip;
                for slot in [old, next].into_iter().flatten() {
                    let left = x - self.bounds.0 + slot as i32 * u;
                    let top = y - self.bounds.1;
                    InvalidateRect(self.h, &box_at(left, top, u, u), 0);
                    InvalidateRect(
                        self.h,
                        &self.tip_rect(left, x - self.bounds.0, top, w, u),
                        0,
                    );
                }
            }
        }
        if matches!(m, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK) && !drawing {
            if let Some(cmd) = self.button(p) {
                return Some(cmd);
            }
            if !a.contains(p) {
                return None;
            }
            if self.editor.as_ref()?.kind == 0 {
                if m == WM_LBUTTONDBLCLK {
                    return Some(Pin);
                }
                SetCapture(self.h);
                self.start = Some(p);
                return None;
            }
        }
        if drawing || matches!(m, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK) {
            self.editor.as_mut()?.input(m, w, p);
        }
        None
    }
    pub unsafe fn tool(&mut self, id: u32) {
        if id == 6 && self.lens {
            self.toggle_lens();
        }
        if let Some(c) = self.editor.as_mut() {
            if c.kind == id {
                c.kind = 0;
            } else {
                c.command(id);
            }
            self.invalidate_strip();
        }
    }
    fn tip_rect(&self, left: i32, x: i32, y: i32, width: i32, u: i32) -> RECT {
        let tw = (4 * u).min(width);
        let tx = (left + u / 2 - tw / 2).clamp(x, x + width - tw);
        let ty = if y + 2 * u <= self.monitor.1 + self.monitor.3 - self.bounds.1 {
            y + u + 3
        } else {
            y - u + 3
        };
        box_at(tx, ty, tw, u - 6)
    }
    pub(super) unsafe fn paint_editor(&self, dc: HDC) {
        let c = self.editor.as_ref().unwrap();
        let Area(x, y, w, h) = self.target.unwrap();
        let (x, y) = (x - self.bounds.0, y - self.bounds.1);
        if RectVisible(dc, &box_at(x, y, w, h)) != 0 {
            let state = SaveDC(dc);
            SetViewportOrgEx(dc, x, y, null_mut());
            IntersectClipRect(dc, 0, 0, w, h);
            c.render(dc);
            RestoreDC(dc, state);
        }
        let Area(x, y, width, u) = self.strip();
        let (x, y) = (x - self.bounds.0, y - self.bounds.1);
        if RectVisible(dc, &box_at(x, y - u, width, u * 3)) == 0 {
            return;
        }
        let hover = self.button(self.pointer);
        let state = SaveDC(dc);
        SetBkMode(dc, TRANSPARENT as i32);
        panel::block(dc, box_at(x, y, width, u), 0x242221, 0x484443, 14);
        let font = *self
            .toolbar
            .icon_font
            .get_or_init(|| panel::font(self.h, 17, 400, true));
        let old = SelectObject(dc, font);
        let mut tip = None;
        for (i, &(cmd, glyph, text)) in self.buttons().enumerate() {
            let left = x + i as i32 * u;
            if hover == Some(cmd) && !c.drawing {
                tip = Some((left, if cmd == Tool(8) { c.color_hint() } else { text }));
            }
            if RectVisible(dc, &box_at(left, y, u, u)) == 0 {
                continue;
            }
            let active = cmd == Tool(c.kind);
            if hover == Some(cmd) || active {
                let bg = if active { 0xb96520 } else { 0x45413e };
                panel::block(dc, box_at(left + 3, y + 3, u - 6, u - 6), bg, bg, 10);
            }
            if matches!(cmd, Tool(2) | Pin | Cancel) {
                fill(dc, Area(left, y + u / 4, 1, u / 2), 0x514e49);
            }
            let color = match cmd {
                Cancel => 0x4764ff,
                Copy => 0x69dc42,
                _ => 0xfff6ee,
            };
            let (cx, cy, r) = (left + u / 2, y + u / 2, u / 5);
            if matches!(cmd, Tool(7) | Ocr) {
                SelectObject(dc, old);
                caption(
                    dc,
                    box_at(left, y, u, u),
                    if cmd == Ocr { "[T]" } else { "①" },
                    color,
                );
                SelectObject(dc, font);
            } else if glyph.is_empty() {
                let save = SaveDC(dc);
                let pen = CreatePen(PS_SOLID, (u / 22).max(1), color);
                SelectObject(dc, pen);
                SelectObject(dc, GetStockObject(NULL_BRUSH));
                match cmd {
                    Tool(2) => {
                        Rectangle(dc, cx - r, cy - r, cx + r, cy + r);
                    }
                    Tool(3 | 8) => {
                        if cmd == Tool(8) {
                            SelectObject(dc, GetStockObject(DC_BRUSH));
                            SetDCBrushColor(dc, c.swatch());
                        }
                        Ellipse(dc, cx - r, cy - r, cx + r, cy + r);
                    }
                    _ => {
                        MoveToEx(dc, cx - r, cy + r, null_mut());
                        LineTo(dc, cx + r, cy - r);
                        if cmd == Tool(4) {
                            LineTo(dc, cx + r, cy);
                            MoveToEx(dc, cx + r, cy - r, null_mut());
                            LineTo(dc, cx, cy - r);
                        }
                    }
                }
                RestoreDC(dc, save);
                DeleteObject(pen);
            } else {
                caption(dc, box_at(left, y, u, u), glyph, color);
            }
        }
        SelectObject(dc, old);
        if let Some((left, text)) = tip {
            let r = self.tip_rect(left, x, y, width, u);
            panel::block(dc, r, PANEL, 0x464341, 10);
            caption(dc, r, text, 0xffffff);
        }
        RestoreDC(dc, state);
    }
    pub(super) unsafe fn paint_help(&self, dc: HDC) {
        let Area(l, t, w, h) = self.monitor;
        let row = self.toolbar.unit * 2 / 3;
        let width = row * 11;
        let modes = !self.toolbar.tools.is_empty();
        let edit = self.toolbar.tools.contains(&EDIT);
        let height = row * (7 + i32::from(modes) + i32::from(edit)) + 16;
        if w < width + 32 || h < height + 2 * self.toolbar.height() + 64 {
            return;
        }
        let x = l + 16 - self.bounds.0;
        let y = t + h
            - height
            - 16
            - self.bounds.1
            - if self.toolbar.bottom {
                self.toolbar.height() + 8
            } else {
                0
            };
        let r = box_at(x, y, width, height);
        if RectVisible(dc, &r) == 0 {
            return;
        }
        panel::block(dc, r, 0x33302e, 0x504d4b, 18);
        let font = *self
            .toolbar
            .help_font
            .get_or_init(|| panel::font(self.h, 14, 500, false));
        let old = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT as i32);
        for (i, (keys, text)) in [
            ("W A S D", "移动鼠标指针"),
            ("↑ ↓ ← →", "移动选择区域"),
            ("Alt", "显示 / 隐藏放大镜"),
            (self.toolbar.key.0, "按住再松手，打开工具栏"),
            ("Ctrl + C", "复制"),
            ("Ctrl + S", "保存"),
            ("Ctrl + T", "贴到屏幕"),
        ]
        .into_iter()
        .chain(edit.then_some(("Shift + 拖动", "正方形 / 圆 / 直线")))
        .chain(modes.then_some(("Tab", "按下 Tab 切换截图模式")))
        .enumerate()
        {
            let y = y + 8 + i as i32 * row;
            let mut right = x + row * 4;
            for key in keys.split_whitespace().rev() {
                if key == "+" {
                    caption(dc, box_at(right - row / 2, y, row / 2, row), key, 0xb0aead);
                    right -= row / 2 + 3;
                    continue;
                }
                let size = if key == "Space" {
                    row * 2
                } else if key.len() > 1 && key.is_ascii() || key == "拖动" {
                    row * 3 / 2
                } else {
                    row - 5
                };
                let r = box_at(right - size, y + 3, size, row - 6);
                panel::block(dc, r, 0x393634, 0x898685, 8);
                caption(dc, r, key, 0xffffff);
                right -= size + 3;
            }
            let mut r = box_at(x + row * 4 + 9, y, width - row * 4 - 12, row);
            DrawTextW(
                dc,
                wide(text).as_ptr(),
                -1,
                &mut r,
                DT_VCENTER | DT_SINGLELINE,
            );
        }
        SelectObject(dc, old);
    }
}
