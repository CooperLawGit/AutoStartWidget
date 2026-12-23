use super::*;
use windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT;
fn shift(a: &[u64], b: &[u64]) -> Option<usize> {
    let n = a.len();
    if n != b.len() || n < 24 {
        return None;
    }
    if a == b {
        return Some(0);
    }
    // Require a unique match with enough detail to reject repeating list backgrounds.
    let mut found = None;
    for d in 1..=n - n.div_ceil(4).max(16) {
        let len = n - d;
        let mut bad = 0;
        for (x, y) in a[d..].iter().zip(b) {
            if x != y {
                bad += 1;
                if bad > len / 25 {
                    break;
                }
            }
        }
        if bad <= len / 25 && b[..len].windows(2).filter(|r| r[0] != r[1]).take(6).count() == 6 {
            if found.is_some() {
                return None;
            }
            found = Some(d);
        }
    }
    found
}
fn hashes(p: &[u32], w: usize) -> Vec<u64> {
    p.chunks_exact(w)
        .map(|row| {
            row.iter().step_by((w / 192).max(1)).fold(0u64, |a, &c| {
                a.wrapping_mul(16777619) ^ u64::from(c & 0xffffff)
            })
        })
        .collect()
}
pub struct Scroll {
    area: Area,
    pixels: Vec<u32>,
    undo: Vec<usize>,
    rows: Vec<u64>,
    last: Vec<u64>,
    pub h: HWND,
}
impl Scroll {
    pub unsafe fn new(a: Area, b: &Bitmap, owner: HWND) -> Option<Box<Self>> {
        if a.2 < 16 || a.3 < 24 {
            return None;
        }
        let p = b.pixels()?;
        let mut s = Box::new(Self {
            area: a,
            rows: hashes(&p, a.2 as usize),
            pixels: p,
            undo: vec![],
            last: vec![],
            h: null_mut(),
        });
        s.h = CreateDialogParamW(
            GetModuleHandleW(null()),
            5 as _,
            owner,
            Some(dialog),
            &mut *s as *mut _ as isize,
        );
        if s.h.is_null() {
            return None;
        }
        let Area(x, y, w, _) = a;
        let Area(_, _, width, height) = rect(s.h);
        let Area(l, t, sw, sh) = desktop();
        let pos = if x + w + width < l + sw {
            x + w + 6
        } else {
            (x - width - 6).max(l)
        };
        SetWindowPos(
            s.h,
            HWND_TOPMOST,
            pos,
            y.min(t + sh - height).max(t),
            0,
            0,
            SWP_NOSIZE,
        );
        if SetWindowDisplayAffinity(s.h, WDA_EXCLUDEFROMCAPTURE) == 0 && rect(s.h).clip(a).is_some()
        {
            return None;
        }
        ShowWindow(s.h, SW_SHOWNOACTIVATE);
        if SetTimer(s.h, 1, 280, None) == 0 {
            return None;
        }
        Some(s)
    }
    pub unsafe fn finish(&self) -> Option<Pin> {
        Pin::new(
            Bitmap::from_pixels(self.area.2, &self.pixels)?,
            self.area.0,
            self.area.1,
        )
    }
    unsafe fn status(&self, s: &str) {
        SetDlgItemTextW(
            self.h,
            11,
            wide(&format!(
                "{} × {}   {}",
                self.area.2,
                self.pixels.len() / self.area.2 as usize,
                s
            ))
            .as_ptr(),
        );
        InvalidateRect(GetDlgItem(self.h, 10), null(), 1);
    }
    unsafe fn tick(&mut self) {
        let Some(p) = Bitmap::capture(self.area).and_then(|b| b.pixels()) else {
            return self.status("捕获失败");
        };
        let w = self.area.2 as usize;
        let next = hashes(&p, w);
        if self.last == next {
            return;
        }
        self.last = next;
        match shift(&self.rows, &self.last) {
            Some(0) => self.status("继续向下滚动"),
            Some(d)
                if self.pixels.len() + d * w <= 32_000_000
                    && self.pixels.len() / w + d <= 32000 =>
            {
                self.undo.push(self.pixels.len());
                self.pixels.extend_from_slice(&p[p.len() - d * w..]);
                self.rows.clone_from(&self.last);
                self.status("已拼接")
            }
            Some(_) => self.status("已达上限，请完成"),
            None => self.status("未匹配，请回滚一些"),
        }
    }
}

impl Drop for Scroll {
    fn drop(&mut self) {
        unsafe {
            if !self.h.is_null() {
                KillTimer(self.h, 1);
                DestroyWindow(self.h);
            }
        }
    }
}
unsafe extern "system" fn dialog(h: HWND, m: u32, w: usize, l: isize) -> isize {
    if m == WM_INITDIALOG {
        SetWindowLongPtrW(h, GWLP_USERDATA, l as _);
        return 1;
    }
    let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Scroll;
    if p.is_null() {
        return 0;
    }
    match m {
        WM_TIMER if w == 1 => (*p).tick(),
        WM_DRAWITEM if w == 10 => {
            let s = &*p;
            let d = &*(l as *const DRAWITEMSTRUCT);
            let (width, height) = (s.area.2, (s.pixels.len() / s.area.2 as usize) as i32);
            let r = d.rcItem;
            FillRect(d.hDC, &r, GetSysColorBrush(COLOR_WINDOW));
            let scale = (r.right as f64 / width as f64).min(r.bottom as f64 / height as f64);
            SetStretchBltMode(d.hDC, HALFTONE);
            StretchDIBits(
                d.hDC,
                0,
                0,
                (width as f64 * scale) as i32,
                (height as f64 * scale) as i32,
                0,
                0,
                width,
                height,
                s.pixels.as_ptr().cast(),
                &Bitmap::info(width, height),
                DIB_RGB_COLORS,
                SRCCOPY,
            );
        }
        WM_COMMAND if w == 12 => {
            let s = &mut *p;
            if let Some(n) = s.undo.pop() {
                s.pixels.truncate(n);
                s.rows = hashes(
                    &s.pixels[n - (s.area.2 * s.area.3) as usize..],
                    s.area.2 as usize,
                );
                s.status("已撤销，请回滚")
            }
        }
        WM_CLOSE | WM_COMMAND if m == WM_CLOSE || w == 1 || w == 2 => {
            PostMessageW(
                GetWindow(h, GW_OWNER),
                SCROLL_END,
                (m == WM_COMMAND && w == 1) as usize,
                h as isize,
            );
        }
        _ => return 0,
    }
    1
}
