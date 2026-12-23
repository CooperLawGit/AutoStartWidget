use super::*;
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
    kind: u32,
    width: i32,
    color: u32,
    fade: bool,
    drawing: bool,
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
impl Canvas {
    pub unsafe fn new(base: Option<Bitmap>, area: Area) -> Option<Self> {
        let pen = base.is_none();
        let h = popup(area, true, if pen { WS_EX_LAYERED } else { 0 })?;
        let mut s = Self {
            h,
            base,
            layer: null_mut(),
            strokes: Vec::new(),
            kind: 1,
            width: 3,
            color: 0x3535ff,
            fade: false,
            drawing: false,
        };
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
    pub fn owns(&self, h: HWND) -> bool {
        self.h == h || self.layer == h
    }
    unsafe fn repaint(&self) {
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
    unsafe fn render(&self, dc: HDC) {
        let mut n = 0;
        for line in &self.strokes {
            if line.kind == 7 {
                n += 1
            }
            line.draw(dc, n)
        }
    }
    pub unsafe fn finish(mut self) -> Option<Pin> {
        let bmp = self.base.take()?;
        self.render(bmp.dc);
        let a = rect(self.h);
        Pin::new(bmp, a.0, a.1)
    }
    unsafe fn menu(&self) -> u32 {
        let menu = CreatePopupMenu();
        for (i, name) in ["画笔", "矩形", "圆形", "箭头", "文字", "马赛克", "编号"]
            .iter()
            .enumerate()
        {
            if i == 5 && self.base.is_none() {
                continue;
            }
            item(menu, i as u32 + 1, name, self.kind == i as u32 + 1);
        }
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        for (id, s) in [
            (8, "切换颜色"),
            (9, "切换粗细"),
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
        let a = rect(self.h);
        let p = (p.0 - a.0, p.1 - a.1);
        let cmd = match m {
            WM_RBUTTONUP => self.menu(),
            WM_KEYDOWN if w == VK_RETURN as usize => 13,
            WM_KEYDOWN if w == VK_BACK as usize => 10,
            WM_KEYDOWN if w == VK_Z as usize && GetKeyState(VK_CONTROL as i32) < 0 => 10,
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
                    if s.kind != 1 {
                        s.points.truncate(1)
                    }
                    s.points.push(p);
                    s.at = Instant::now();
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
        match cmd {
            1..=7 => self.kind = cmd,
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
        self.repaint();
        false
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            if !self.layer.is_null() {
                DestroyWindow(self.layer);
            }
            DestroyWindow(self.h);
        }
    }
}
impl Stroke {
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
            6 => {
                let mut clip = zeroed();
                GetClipBox(dc, &mut clip);
                let brush = GetStockObject(DC_BRUSH);
                for j in (t.max(0)..b.min(clip.bottom)).step_by(10) {
                    for i in (l.max(0)..r.min(clip.right)).step_by(10) {
                        SetDCBrushColor(dc, GetPixel(dc, i, j));
                        FillRect(
                            dc,
                            &RECT {
                                left: i,
                                top: j,
                                right: (i + 10).min(r),
                                bottom: (j + 10).min(b),
                            },
                            brush,
                        );
                    }
                }
            }
            _ => (),
        }
        RestoreDC(dc, state);
        DeleteObject(pen);
    }
}
