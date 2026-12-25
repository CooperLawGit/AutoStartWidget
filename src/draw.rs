use super::*;
use std::cell::OnceCell;

// RGB values for the opaque tile, independent of the underlying image.
const TONES: [(&str, [u32; 7]); 2] = [
    (
        "石墨灰",
        [
            0x232831, 0x2d333d, 0x383f4b, 0x454d5a, 0x535c69, 0x636e7b, 0x75818e,
        ],
    ),
    (
        "珍珠白",
        [
            0x9eacbd, 0xafbccc, 0xbdc9d6, 0xcdd7e2, 0xdce4ec, 0xeaf0f6, 0xf7faff,
        ],
    ),
];
unsafe fn privacy_brush(colors: &[u32; 7]) -> HBRUSH {
    const SIZE: usize = 128;
    #[repr(C)]
    struct Tile {
        header: BITMAPINFOHEADER,
        pixels: [u32; SIZE * SIZE],
    }
    let mut tile = Tile {
        header: Bitmap::info(SIZE as i32, SIZE as i32).bmiHeader,
        pixels: [0; SIZE * SIZE],
    };
    let mut seed = 0x2af95b31u32;
    for y in (0..SIZE).step_by(8) {
        for x in (0..SIZE).step_by(8) {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let wave = ((x + y / 2) / 8 % 16).abs_diff(8);
            let color = colors[(wave + (seed >> 16) as usize % 5) / 2];
            for row in y..y + 8 {
                tile.pixels[row * SIZE + x..row * SIZE + x + 8].fill(color);
            }
        }
    }
    CreateDIBPatternBrushPt((&tile as *const Tile).cast(), DIB_RGB_COLORS)
}
struct Stroke {
    kind: u32,
    color: u32,
    width: i32,
    points: Vec<Point>,
    text: String,
    at: Instant,
}
pub struct Canvas {
    pub h: HWND,
    pub base: Option<Bitmap>,
    layer: HWND,
    strokes: Vec<Stroke>,
    mosaic: OnceCell<HBRUSH>,
    tone: usize,
    pub kind: u32,
    width: i32,
    color: u32,
    fade: bool,
    pub drawing: bool,
    pub region: Option<Area>,
}
unsafe extern "system" fn prompt(h: HWND, m: u32, w: usize, l: isize) -> isize {
    if m == WM_INITDIALOG {
        SetWindowLongPtrW(h, GWLP_USERDATA, l as _);
        return 1;
    }
    if m == WM_COMMAND && matches!(w, 1 | 2) {
        if w == 1 {
            GetDlgItemTextW(h, 10, GetWindowLongPtrW(h, GWLP_USERDATA) as *mut u16, 512);
        }
        EndDialog(h, w as isize);
        return 1;
    }
    0
}
pub fn tool_key(key: u16) -> Option<u32> {
    match key {
        VK_1..=VK_8 => Some([2, 3, 4, 14, 1, 6, 5, 7][(key - VK_1) as usize]),
        VK_C => Some(8),
        VK_B => Some(9),
        _ => None,
    }
}
impl Canvas {
    pub unsafe fn new(base: Option<Bitmap>, area: Area) -> Option<Self> {
        let pen = base.is_none();
        let h = popup(area, true, if pen { WS_EX_LAYERED } else { 0 })?;
        let mut s = Self::embedded(h, area);
        s.base = base;
        s.region = None;
        s.kind = 1;
        if pen {
            SetLayeredWindowAttributes(h, 0, 1, LWA_ALPHA);
            s.layer = popup(
                area,
                true,
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
            )?;
            SetLayeredWindowAttributes(s.layer, 0, 255, LWA_COLORKEY);
        }
        ShowWindow(h, SW_SHOW);
        SetForegroundWindow(h);
        if pen {
            ShowWindow(s.layer, SW_SHOWNOACTIVATE);
            SetWindowPos(
                s.layer,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
            );
        }
        Some(s)
    }
    pub fn embedded(h: HWND, area: Area) -> Self {
        Self {
            h,
            base: None,
            region: Some(area),
            layer: null_mut(),
            strokes: Vec::new(),
            mosaic: OnceCell::new(),
            tone: 0,
            kind: 0,
            width: 3,
            color: 0x3535ff,
            fade: false,
            drawing: false,
        }
    }
    pub fn owns(&self, h: HWND) -> bool {
        self.h == h || self.layer == h
    }
    unsafe fn repaint(&self) {
        if let Some(Area(x, y, w, h)) = self.region {
            let a = rect(self.h);
            InvalidateRect(
                self.h,
                &RECT {
                    left: x - a.0,
                    top: y - a.1,
                    right: x - a.0 + w,
                    bottom: y - a.1 + h,
                },
                0,
            );
            return;
        }
        InvalidateRect(
            if self.layer.is_null() {
                self.h
            } else {
                self.layer
            },
            null(),
            0,
        );
    }
    pub unsafe fn paint(&self, h: HWND, dc: HDC) {
        if let Some(b) = &self.base {
            b.draw(dc, Area(0, 0, b.w, b.h))
        } else {
            let a = rect(h);
            PatBlt(dc, 0, 0, a.2, a.3, BLACKNESS);
            if h == self.h {
                return;
            }
        }
        self.render(dc);
    }
    pub fn masked(&self) -> bool {
        self.kind == 6 || self.strokes.iter().any(|line| line.kind == 6)
    }
    pub fn swatch(&self) -> u32 {
        if self.kind == 6 {
            TONES[self.tone].1[3].swap_bytes() >> 8
        } else {
            self.color
        }
    }
    pub fn color_hint(&self) -> &'static str {
        if self.kind == 6 {
            TONES[self.tone].0
        } else {
            "切换颜色"
        }
    }
    unsafe fn release_brush(&mut self) {
        if let Some(brush) = self.mosaic.take().filter(|b| !b.is_null()) {
            DeleteObject(brush);
        }
    }
    pub unsafe fn render(&self, dc: HDC) -> bool {
        let mut n = 0;
        for line in &self.strokes {
            if line.kind == 6 {
                let brush = *self
                    .mosaic
                    .get_or_init(|| privacy_brush(&TONES[self.tone].1));
                if !line.cover(dc, brush) {
                    return false;
                }
                continue;
            }
            if line.kind == 7 {
                n += 1
            }
            line.draw(dc, n)
        }
        true
    }
    pub unsafe fn finish(mut self) -> Option<Pin> {
        let bmp = self.base.take()?;
        if !self.render(bmp.dc) {
            return None;
        }
        let a = rect(self.h);
        Pin::new(bmp, a.0, a.1)
    }
    unsafe fn menu(&self) -> u32 {
        let menu = CreatePopupMenu();
        for (id, name) in [
            (2, "矩形\t1"),
            (3, "圆形\t2"),
            (4, "箭头\t3"),
            (14, "直线\t4"),
            (1, "画笔\t5"),
            (6, "隐私马赛克\t6"),
            (5, "文字\t7"),
            (7, "编号\t8"),
        ] {
            if id == 6 && self.base.is_none() {
                continue;
            }
            item(menu, id, name, self.kind == id);
        }
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        for (id, s) in [
            (
                8,
                if self.kind == 6 {
                    "切换马赛克配色\tC"
                } else {
                    "切换颜色\tC"
                },
            ),
            (9, "切换粗细\tB"),
            (10, "撤销  Ctrl+Z"),
            (11, "清空"),
        ] {
            item(menu, id, s, false)
        }
        if self.base.is_none() {
            item(menu, 12, "3 秒渐隐", self.fade)
        }
        item(
            menu,
            13,
            if self.base.is_some() {
                "生成贴片  Enter"
            } else {
                "退出画笔  Esc"
            },
            false,
        );
        let (x, y) = cursor();
        let id = TrackPopupMenu(menu, TPM_RETURNCMD, x, y, 0, self.h, null());
        DestroyMenu(menu);
        id as u32
    }
    pub unsafe fn input(&mut self, m: u32, w: usize, p: Point) -> bool {
        let a = self.region.unwrap_or_else(|| rect(self.h));
        let p = (p.0 - a.0, p.1 - a.1);
        let cmd = match m {
            WM_RBUTTONUP => self.menu(),
            WM_KEYDOWN if w == VK_RETURN as usize => 13,
            WM_KEYDOWN if w == VK_BACK as usize => 10,
            WM_KEYDOWN if w == VK_Z as usize && GetKeyState(VK_CONTROL as i32) < 0 => 10,
            WM_KEYDOWN if !self.drawing && GetKeyState(VK_CONTROL as i32) >= 0 => {
                match tool_key(w as u16) {
                    Some(6) if self.base.is_none() => return false,
                    Some(id) => id,
                    None => return false,
                }
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let mut text = String::new();
                if self.kind == 5 {
                    let mut buf = [0u16; 512];
                    DialogBoxParamW(
                        GetModuleHandleW(null()),
                        6 as _,
                        self.h,
                        Some(prompt),
                        buf.as_mut_ptr() as isize,
                    );
                    text = String::from_utf16_lossy(
                        &buf[..buf.iter().position(|&c| c == 0).unwrap_or(512)],
                    );
                    if text.is_empty() {
                        return false;
                    }
                }
                self.strokes.push(Stroke {
                    kind: self.kind,
                    color: self.color,
                    width: self.width,
                    points: vec![p],
                    text,
                    at: Instant::now(),
                });
                self.drawing = !matches!(self.kind, 5 | 7);
                if self.drawing {
                    SetCapture(self.h);
                }
                0
            }
            WM_MOUSEMOVE | WM_LBUTTONUP if self.drawing => {
                if let Some(s) = self.strokes.last_mut() {
                    let mut p = p;
                    if GetKeyState(VK_SHIFT as i32) < 0 {
                        p = constrain(s.kind, s.points[0], p);
                    }
                    if m == WM_MOUSEMOVE && s.points.last() == Some(&p) {
                        return false;
                    }
                    let last = *s.points.last().unwrap();
                    if s.kind != 1 {
                        s.points.truncate(1)
                    }
                    s.points.push(p);
                    s.at = Instant::now();
                    if s.kind == 1 && self.region.is_some() && m == WM_MOUSEMOVE {
                        let bounds = rect(self.h);
                        let (x, y) = (a.0 - bounds.0, a.1 - bounds.1);
                        let pad = s.width + 1;
                        let r = RECT {
                            left: x + last.0.min(p.0) - pad,
                            top: y + last.1.min(p.1) - pad,
                            right: x + last.0.max(p.0) + pad,
                            bottom: y + last.1.max(p.1) + pad,
                        };
                        InvalidateRect(self.h, &r, 0);
                        return false;
                    }
                }
                if m == WM_LBUTTONUP {
                    self.drawing = false;
                    ReleaseCapture();
                }
                0
            }
            WM_CAPTURECHANGED | WM_CANCELMODE => {
                self.drawing = false;
                return false;
            }
            WM_TIMER if w == 16 && self.fade => {
                self.strokes.retain(|s| s.at.elapsed().as_secs() < 3);
                if self.strokes.is_empty() {
                    KillTimer(self.h, 16);
                }
                0
            }
            _ => return false,
        };
        self.command(cmd)
    }
    pub unsafe fn command(&mut self, cmd: u32) -> bool {
        match cmd {
            1..=7 | 14 => self.kind = cmd,
            8 if self.kind == 6 => {
                self.tone = (self.tone + 1) % TONES.len();
                self.release_brush();
                self.repaint();
                return false;
            }
            8 => {
                self.color = match self.color {
                    0x3535ff => 0x41cd29,
                    0x41cd29 => 0xff9720,
                    0xff9720 => 0x23dcff,
                    _ => 0x3535ff,
                }
            }
            9 => {
                self.width = match self.width {
                    3 => 6,
                    6 => 10,
                    _ => 3,
                }
            }
            10 => {
                self.strokes.pop();
            }
            11 => self.strokes.clear(),
            12 => {
                self.fade = !self.fade;
                if !self.fade {
                    KillTimer(self.h, 16);
                    SetLayeredWindowAttributes(self.layer, 0, 255, LWA_COLORKEY);
                }
            }
            13 => return true,
            _ => (),
        }
        if self.fade && !self.strokes.is_empty() {
            SetTimer(self.h, 16, 50, None);
            let age = self.strokes.last().unwrap().at.elapsed().as_millis();
            let alpha = (3000u128.saturating_sub(age) * 255 / 700).min(255) as u8;
            SetLayeredWindowAttributes(self.layer, 0, alpha, LWA_COLORKEY | LWA_ALPHA);
        }
        if self.region.is_none() || !matches!(cmd, 1..=9 | 14) {
            self.repaint();
        }
        false
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            self.release_brush();
            if !self.layer.is_null() {
                DestroyWindow(self.layer);
            }
            if self.region.is_none() {
                DestroyWindow(self.h);
            }
        }
    }
}
fn constrain(kind: u32, (x, y): Point, (u, v): Point) -> Point {
    let (dx, dy) = (u - x, v - y);
    let size = dx.abs().max(dy.abs());
    match kind {
        2 | 3 => (
            x + if dx < 0 { -size } else { size },
            y + if dy < 0 { -size } else { size },
        ),
        4 | 14 if dx.abs() >= dy.abs() => (u, y),
        4 | 14 => (x, v),
        _ => (u, v),
    }
}
impl Stroke {
    unsafe fn cover(&self, dc: HDC, brush: HBRUSH) -> bool {
        let (x, y) = self.points[0];
        let (u, v) = *self.points.last().unwrap();
        let r = RECT {
            left: x.min(u),
            top: y.min(v),
            right: x.max(u) + 1,
            bottom: y.max(v) + 1,
        };
        let mut origin: POINT = zeroed();
        GetViewportOrgEx(dc, &mut origin);
        let mut old: POINT = zeroed();
        SetBrushOrgEx(dc, origin.x + r.left, origin.y + r.top, &mut old);
        let ok = (!brush.is_null() && FillRect(dc, &r, brush) != 0)
            || FillRect(dc, &r, GetStockObject(BLACK_BRUSH)) != 0;
        SetBrushOrgEx(dc, old.x, old.y, null_mut());
        ok
    }
    unsafe fn draw(&self, dc: HDC, n: u32) {
        let (x, y) = self.points[0];
        let (u, v) = *self.points.last().unwrap();
        let (l, t, r, b) = (x.min(u), y.min(v), x.max(u), y.max(v));
        let state = SaveDC(dc);
        let pen = CreatePen(PS_SOLID, self.width, self.color);
        SelectObject(dc, pen);
        SelectObject(dc, GetStockObject(NULL_BRUSH));
        SetTextColor(dc, self.color);
        SetBkMode(dc, TRANSPARENT as i32);
        MoveToEx(dc, x, y, null_mut());
        match self.kind {
            1 => {
                LineTo(dc, x + 1, y);
                for &(a, b) in &self.points[1..] {
                    LineTo(dc, a, b);
                }
            }
            2 => {
                Rectangle(dc, l, t, r, b);
            }
            3 => {
                Ellipse(dc, l, t, r, b);
            }
            14 => {
                LineTo(dc, u, v);
            }
            4 => {
                LineTo(dc, u, v);
                let angle = ((y - v) as f64).atan2((x - u) as f64);
                for a in [angle - 0.5, angle + 0.5] {
                    MoveToEx(dc, u, v, null_mut());
                    LineTo(dc, u + (20. * a.cos()) as i32, v + (20. * a.sin()) as i32);
                }
            }
            5 | 7 => {
                let text = if self.kind == 7 {
                    wide(&n.to_string())
                } else {
                    wide(&self.text)
                };
                if self.kind == 7 {
                    Ellipse(dc, x - 15, y - 15, x + 15, y + 15);
                    SetTextAlign(dc, TA_CENTER);
                }
                TextOutW(
                    dc,
                    x,
                    if self.kind == 7 { y - 8 } else { y },
                    text.as_ptr(),
                    text.len() as i32 - 1,
                );
            }
            _ => (),
        }
        RestoreDC(dc, state);
        DeleteObject(pen);
    }
}
