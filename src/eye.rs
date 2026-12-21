use super::*;
#[derive(Default)]
pub struct Eye {
    pub h: HWND,
    until: Option<Instant>,
    background: Option<Image>,
    skips: u32,
    automatic: bool,
    locked: bool,
}
impl Eye {
    pub unsafe fn reset(&mut self, owner: HWND, c: &Settings) {
        KillTimer(owner, 1);
        if !c.enabled(2) {
            self.locked = false;
        }
        if !self.h.is_null() {
            DestroyWindow(self.h);
            self.h = null_mut()
        }
        self.background = None;
        self.until = None;
        if c.enabled(2) && !self.locked {
            SetTimer(owner, 1, (c.seconds(true) * 1000.) as u32, None);
        }
    }
    pub unsafe fn session(&mut self, owner: HWND, c: &Settings, event: u32) {
        if matches!(
            event,
            WTS_SESSION_LOCK | WTS_SESSION_UNLOCK | WTS_SESSION_LOGON
        ) {
            self.locked = event == WTS_SESSION_LOCK;
            self.reset(owner, c);
        }
    }
    pub unsafe fn show(&mut self, owner: HWND, c: &Settings, auto: bool) {
        if !self.h.is_null() || self.locked || !c.enabled(2) {
            return;
        }
        let e = &c.0["EyeCare"];
        let a = if e["ScreenScope"] == 1 {
            desktop()
        } else {
            Area(
                0,
                0,
                GetSystemMetrics(SM_CXSCREEN),
                GetSystemMetrics(SM_CYSCREEN),
            )
        };
        let Some(h) = popup(a, true, 0) else {
            return warn("无法打开护眼屏");
        };
        self.h = h;
        self.automatic = auto;
        self.background = e["BackgroundMediaPath"]
            .as_str()
            .and_then(|s| Image::load(s));
        self.until = Some(Instant::now() + Duration::from_secs_f64(c.seconds(false)));
        SetTimer(owner, 1, 1000, None);
        ShowWindow(h, SW_SHOW);
        SetForegroundWindow(h);
    }
    pub unsafe fn tick(&mut self, owner: HWND, c: &Settings) {
        if let Some(t) = self.until {
            if Instant::now() >= t {
                self.skips = 0;
                self.reset(owner, c)
            } else {
                InvalidateRect(self.h, null(), 0);
            }
        } else {
            self.show(owner, c, true)
        }
    }
    pub unsafe fn skip(&mut self, owner: HWND, c: &Settings) {
        if self.automatic {
            self.skips += 1
        }
        self.reset(owner, c)
    }
    pub unsafe fn paint(&self, dc: HDC, c: &Settings) {
        let Area(_, _, w, h) = rect(self.h);
        PatBlt(dc, 0, 0, w, h, BLACKNESS);
        if let Some(bg) = &self.background {
            let (mut x, mut y) = (0, 0);
            GdipGetImageWidth(bg.0, &mut x);
            GdipGetImageHeight(bg.0, &mut y);
            if x > 0 && y > 0 {
                let s = (w as f64 / x as f64).min(h as f64 / y as f64);
                let (a, b) = ((s * x as f64) as i32, (s * y as f64) as i32);
                bg.draw(dc, Area((w - a) / 2, (h - b) / 2, a, b));
            }
        }
        let left = self.until.map_or(0, |t| {
            t.saturating_duration_since(Instant::now())
                .as_secs_f64()
                .ceil() as u64
        });
        let tips = c.0["EyeCare"]["Tips"].as_str().unwrap_or_default();
        let mut text = format!("{tips}\n\n{left} 秒\n\n双击或 Esc 提前关闭");
        if self.skips > 0 {
            text.push_str(&format!("\n已提前关闭 {} 次", self.skips))
        }
        let font = CreateFontW(
            -32,
            0,
            0,
            0,
            500,
            0,
            0,
            0,
            1,
            0,
            0,
            0,
            0,
            w!("Microsoft YaHei UI"),
        );
        let old = SelectObject(dc, font);
        SetTextColor(dc, 0xffffff);
        SetBkColor(dc, 0x382920);
        let mut r = RECT {
            left: 20,
            top: h / 2 - 100,
            right: w - 20,
            bottom: h,
        };
        DrawTextW(
            dc,
            wide(&text).as_ptr(),
            -1,
            &mut r,
            DT_CENTER | DT_WORDBREAK | DT_NOPREFIX,
        );
        SelectObject(dc, old);
        DeleteObject(font);
    }
}
