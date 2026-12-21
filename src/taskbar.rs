use super::*;

use std::thread::JoinHandle;
const CLASS: *const u16 = w!("WidgetMemory");
unsafe fn buttons_left_aligned() -> bool {
    use windows_sys::Win32::System::Registry::*;
    let mut alignment = 1u32;
    RegGetValueW(
        HKEY_CURRENT_USER,
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced"),
        w!("TaskbarAl"),
        RRF_RT_REG_DWORD,
        null_mut(),
        (&mut alignment as *mut u32).cast(),
        &mut 4,
    ) == 0
        && alignment == 0
}
fn place(right: i32, left: i32, width: i32, occupied: &[(i32, i32)]) -> Option<i32> {
    let mut x = right - 6 - width;
    while let Some(&(a, _)) = occupied.iter().find(|&&(a, b)| x < b && x + width > a) {
        x = a - 6 - width
    }
    (x >= left).then_some(x)
}
#[derive(Default)]
pub struct Meter {
    h: HWND,
    job: Option<JoinHandle<String>>,
    toast: Option<(HWND, Instant)>,
    dark: bool,
    last_cpu: Option<(u64, u64, u64)>,
    last_net: Option<(u64, u64, Instant)>,
    style: MeterStyle,
    samples: std::collections::VecDeque<[f64; 4]>,
}
struct MeterStyle {
    capsule: bool,
    notice: bool,
    colors: [Option<u32>; 2],
    compact: bool,
    smooth: bool,
    size: i32,
    bold: bool,
    face: Vec<u16>,
    opacity: u8,
    left: bool,
    offset: i32,
}
impl Default for MeterStyle {
    fn default() -> Self {
        Self::from_settings(&Settings::default())
    }
}
impl MeterStyle {
    fn from_settings(cfg: &Settings) -> Self {
        let p = &cfg.0["Performance"];
        let color = |key: &str, custom: &str| match p[key].as_str() {
            Some("color") => None,
            Some("custom") => rgb(&p[custom]),
            _ => Some(u32::MAX),
        };
        Self {
            notice: false,
            capsule: p["Capsule"] == true,
            colors: [
                color("LabelColor", "LabelRgb"),
                color("ValueColor", "ValueRgb"),
            ],
            compact: p["Format"] == "compact",
            smooth: p["Format"] == "smooth",
            size: p["FontSize"].as_i64().unwrap_or(11) as i32,
            bold: p["FontBold"] == true,
            face: wide(p["Font"].as_str().unwrap_or("Microsoft YaHei UI")),
            opacity: ((p["Opacity"].as_u64().unwrap_or(100) * 255 + 50) / 100) as u8,
            left: p["Left"] == true,
            offset: p["Offset"].as_i64().unwrap_or_default() as i32,
        }
    }
    fn extra(&self) -> i32 {
        if self.compact {
            0
        } else {
            24
        }
    }
    fn width(&self) -> i32 {
        if self.capsule {
            104
        } else {
            282 + 2 * self.extra()
        }
    }
}
impl Meter {
    pub fn configure(&mut self, cfg: &Settings) {
        self.style = MeterStyle::from_settings(cfg);
    }
    fn average(&mut self, sample: [f64; 4]) -> [f64; 4] {
        if self.samples.len() == 3 {
            self.samples.pop_front();
        }
        self.samples.push_back(sample);
        std::array::from_fn(|i| {
            self.samples.iter().map(|s| s[i]).sum::<f64>() / self.samples.len() as f64
        })
    }
    pub unsafe fn enable(&mut self, owner: HWND, on: bool) {
        KillTimer(owner, 5);
        self.samples.clear();
        self.last_cpu = None;
        self.last_net = None;
        if !self.h.is_null()
            && IsWindow(self.h) != 0
            && GetWindowThreadProcessId(self.h, null_mut())
                == windows_sys::Win32::System::Threading::GetCurrentThreadId()
        {
            DestroyWindow(self.h);
        }
        self.h = null_mut();
        if !on {
            return;
        }
        SetTimer(owner, 5, if self.style.capsule { 3000 } else { 1000 }, None);
        self.update(owner);
    }
    pub unsafe fn update(&mut self, owner: HWND) {
        let bar = FindWindowW(w!("Shell_TrayWnd"), null());
        if bar.is_null() {
            return;
        }
        let Area(bx, by, bw, bh) = rect(bar);
        let dpi = GetDpiForWindow(bar) as i32;
        let width = self.style.width() * dpi * self.style.size / (96 * 11);
        let mut right = bx + bw;
        let mut left = bx;
        let mut busy = Vec::new();
        let mut child = GetWindow(bar, GW_CHILD);
        while !child.is_null() {
            if child != self.h && IsWindowVisible(child) != 0 {
                let Area(x, _, w, _) = rect(child);
                let mut name = [0u16; 64];
                let n = GetClassNameW(child, name.as_mut_ptr(), 64);
                let is = |class: &str| name[..n as usize].iter().copied().eq(class.encode_utf16());
                if is("TrayNotifyWnd") {
                    right = x;
                } else if w > 0 && w < bw / 2 {
                    if is("ReBarWindow32") {
                        left = left.max(x + w);
                    } else if !is("Windows.UI.Input.InputSite.WindowClass") && !is("MSTaskSwWClass")
                    {
                        busy.push((x, x + w));
                    }
                }
            }
            child = GetWindow(child, GW_HWNDNEXT);
        }
        let offset = (self.style.offset * dpi / 96).min((right - left - width - 6).max(0));
        let position = if self.style.left && !buttons_left_aligned() {
            let mut x = left + 6 + offset;
            while let Some(&(_, b)) = busy.iter().find(|&&(a, b)| x < b && x + width > a) {
                x = b + 6;
            }
            (x + width <= right).then_some(x)
        } else {
            place(right - offset, left, width, &busy)
        };
        let Some(x) = position.filter(|_| bw > bh && bh > 0) else {
            if !self.h.is_null() && GetParent(self.h) == bar {
                ShowWindow(self.h, SW_HIDE);
            }
            return;
        };
        if self.h.is_null()
            || GetParent(self.h) != bar
            || GetWindowThreadProcessId(self.h, null_mut())
                != windows_sys::Win32::System::Threading::GetCurrentThreadId()
        {
            let module = GetModuleHandleW(null());
            let mut wc: WNDCLASSW = zeroed();
            wc.lpszClassName = CLASS;
            wc.hInstance = module;
            wc.lpfnWndProc = Some(meter_proc);
            wc.style = CS_DBLCLKS;
            wc.hCursor = LoadCursorW(null_mut(), IDC_HAND);
            RegisterClassW(&wc);
            self.h = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
                CLASS,
                w!("任务栏性能 · 双击清理内存"),
                WS_CHILD,
                x - bx,
                0,
                width,
                bh,
                bar,
                null_mut(),
                module,
                null(),
            );
            if self.h.is_null() {
                return;
            }
            if self.style.capsule {
                SetPropW(self.h, w!("Capsule"), 1usize as _);
                SetWindowTextW(self.h, w!("清理内存"));
            }
            SetWindowLongPtrW(self.h, GWLP_USERDATA, owner as _);
        }
        let moved = rect(self.h) != Area(x, by, width, bh) || IsWindowVisible(self.h) == 0;
        if moved {
            SetWindowPos(
                self.h,
                HWND_TOP,
                x - bx,
                0,
                width,
                bh,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        let dark = panel::system_dark(w!("SystemUsesLightTheme"));
        let changed = self.dark != dark;
        self.dark = dark;
        if self.style.capsule {
            if moved || changed {
                render(self.h, "清理内存", dark, &self.style);
            }
            return;
        }
        let load = memory::usage();
        let ready = self.last_cpu.is_some() && self.last_net.is_some();
        let cpu = system_cpu(&mut self.last_cpu);
        let net = network_rate(&mut self.last_net);
        let raw = [
            cpu as f64,
            load.unwrap_or_default() as f64,
            net.0 as f64,
            net.1 as f64,
        ];
        let [cpu, mem, down, up] = if self.style.smooth && ready && load.is_some() {
            self.average(raw)
        } else {
            raw
        };
        let text = {
            let memory = load.map_or_else(|| "--".into(), |_| format!("{mem:.0}%"));
            format!(
                "{cpu:.0}|{memory}|{}|{}",
                fmt_rate_mode(down as u64, self.style.compact),
                fmt_rate_mode(up as u64, self.style.compact)
            )
        };
        let mut current = [0; 64];
        let n = GetWindowTextW(self.h, current.as_mut_ptr(), 64);
        if moved
            || changed
            || !current[..n as usize]
                .iter()
                .copied()
                .eq(text.encode_utf16())
        {
            SetWindowTextW(self.h, wide(&text).as_ptr());
            render(self.h, &text, dark, &self.style);
        }
    }
    pub unsafe fn start(&mut self, owner: HWND, h: HWND) {
        if (!h.is_null() && h != self.h) || self.job.is_some() {
            return;
        }
        let front = memory::foreground();
        if SetTimer(owner, 7, 40, None) == 0 {
            warn("无法启动清理计时器");
            return;
        }
        match std::thread::Builder::new().spawn(move || memory::clean(front)) {
            Ok(j) => {
                self.job = Some(j);
                spin(owner);
            }
            Err(_) => self.notify("清理启动失败"),
        }
    }
    unsafe fn notify(&mut self, text: &str) {
        self.dismiss();
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        let (x, y) = cursor();
        GetMonitorInfoW(
            MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTOPRIMARY),
            &mut info,
        );
        let r = info.rcWork;
        let h = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("Static"),
            wide(text).as_ptr(),
            WS_POPUP,
            r.left,
            r.top,
            1,
            1,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if h.is_null() {
            warn(text);
            return;
        }
        let dpi = GetDpiForWindow(h) as i32;
        let (w, height) = (390 * dpi / 96, 56 * dpi / 96);
        SetWindowPos(
            h,
            HWND_TOPMOST,
            (r.left + r.right - w) / 2,
            r.bottom - height - 24,
            w,
            height,
            SWP_NOACTIVATE,
        );
        let style = MeterStyle {
            notice: true,
            ..Default::default()
        };
        render(h, text, true, &style);
        ShowWindow(h, SW_SHOWNOACTIVATE);
        self.toast = Some((h, Instant::now()));
    }
    pub unsafe fn dismiss(&mut self) {
        if let Some((h, _)) = self.toast.take() {
            DestroyWindow(h);
        }
    }
    pub unsafe fn tick(&mut self, owner: HWND) {
        if self.job.as_ref().is_some_and(|j| j.is_finished()) {
            let note = self
                .job
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| "清理失败".into());
            self.notify(&note);
        }
        if let Some((h, t)) = self.toast {
            if t.elapsed().as_millis() > 2400 {
                self.dismiss();
            } else if t.elapsed().as_millis() < 360 {
                let Area(x, y, _, _) = rect(h);
                SetWindowPos(
                    h,
                    null_mut(),
                    x,
                    y - 2,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
        if self.job.is_none() && self.toast.is_none() {
            KillTimer(owner, 7);
        }
    }
}
pub const CLEAN: u32 = WM_APP + 21;
unsafe extern "system" fn meter_proc(h: HWND, m: u32, w: usize, l: isize) -> isize {
    if m == WM_LBUTTONDBLCLK || (m == WM_LBUTTONUP && GetPropW(h, w!("Capsule")) as usize == 1) {
        if m == WM_LBUTTONDBLCLK && !GetPropW(h, w!("Capsule")).is_null() {
            return 0;
        }
        let owner = GetWindowLongPtrW(h, GWLP_USERDATA) as HWND;
        if !owner.is_null() {
            PostMessageW(owner, CLEAN, h as usize, 0);
        }
        return 0;
    }
    match m {
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize,
        WM_ERASEBKGND => return 1,

        _ => (),
    }
    DefWindowProcW(h, m, w, l)
}
unsafe fn system_cpu(last: &mut Option<(u64, u64, u64)>) -> f32 {
    use windows_sys::Win32::System::Threading::GetSystemTimes;
    let mut idle = zeroed();
    let mut kernel = zeroed();
    let mut user = zeroed();
    if GetSystemTimes(&mut idle, &mut kernel, &mut user) == 0 {
        return 0.;
    }
    let to_u64 = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
    let (i, k, u) = (to_u64(idle), to_u64(kernel), to_u64(user));
    let value = last
        .map(|(pi, pk, pu)| {
            let total = k.saturating_sub(pk) + u.saturating_sub(pu);
            if total == 0 {
                0.
            } else {
                100. * (1. - (i.saturating_sub(pi) as f32 / total as f32))
            }
        })
        .unwrap_or(0.);
    *last = Some((i, k, u));
    value.clamp(0., 100.)
}
fn fmt_rate(value: u64) -> String {
    let k = value as f64 / 1024.;
    if k < 999.5 {
        format!("{k:.0}K")
    } else if k < 9.95 * 1024. {
        format!("{:.1}M", k / 1024.)
    } else if k < 999.5 * 1024. {
        format!("{:.0}M", k / 1024.)
    } else if k < 9.95 * 1048576. {
        format!("{:.1}G", k / 1048576.)
    } else {
        format!("{:.0}G", k / 1048576.)
    }
}
fn fmt_rate_mode(value: u64, compact: bool) -> String {
    let mut s = fmt_rate(value);
    if !compact {
        let unit = s.pop().unwrap();
        s.push(' ');
        s.push(unit);
        s.push_str("B/s");
    }
    s
}
unsafe fn network_rate(last: &mut Option<(u64, u64, Instant)>) -> (u64, u64) {
    use windows_sys::Win32::NetworkManagement::IpHelper::*;
    let mut table = null_mut();
    if GetIfTable2(&mut table) != 0 || table.is_null() {
        return (0, 0);
    }
    let count = (*table).NumEntries as usize;
    let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), count);
    let down: u64 = rows.iter().map(|r| r.InOctets).sum();
    let up: u64 = rows.iter().map(|r| r.OutOctets).sum();
    FreeMibTable(table.cast());
    let now = Instant::now();
    let out = last
        .map(|(pd, pu, t)| {
            let secs = now.duration_since(t).as_secs_f64().max(0.001);
            (
                (down.saturating_sub(pd) as f64 / secs) as u64,
                (up.saturating_sub(pu) as f64 / secs) as u64,
            )
        })
        .unwrap_or((0, 0));
    *last = Some((down, up, now));
    out
}
// Draw grayscale text on black, then composite the mask over translucent pills.
// UpdateLayeredWindow expects premultiplied BGRA, including antialiased edges.
fn composite(
    pixels: &mut [u32],
    width: usize,
    height: usize,
    dark: bool,
    metrics: bool,
    style: &MeterStyle,
) {
    let scale = width as f32 / style.width() as f32;
    let extra = style.extra() as f32;
    let mono = if dark { 0xffffff } else { 0x17191d };
    let accents = if dark {
        [0x46cff4, 0x9b8cff, 0x50da93]
    } else {
        [0x006985, 0x613abb, 0x007445]
    };
    let opacity = if style.notice { 224. } else { 22. };
    for (y, row) in pixels.chunks_exact_mut(width).enumerate() {
        let dy = (y as f32 + 0.5 - height as f32 / 2.) / scale;
        let distance = |dx: f32| (dx * dx + dy * dy).sqrt();
        for (i, p) in row.iter_mut().enumerate() {
            let x = (i as f32 + 0.5) / scale;
            let (l, r) = if !metrics {
                (9., style.width() as f32 - 9.)
            } else if x < 86. {
                (9., 84.)
            } else if x < 165. {
                (88., 163.)
            } else {
                (167., 264. + 2. * extra)
            };
            let dx = x - x.clamp(l + 13., r - 13.);
            let coverage = ((13. - distance(dx)) * scale + 0.5).clamp(0., 1.);
            let alpha = (coverage * opacity).round() as u32;
            let mut ink = *p & 255;
            let dot = x - (l + 11.);
            if metrics && l < 167. && dot.abs() < 4. {
                ink = (((3. - distance(dot)) * scale + 0.5).clamp(0., 1.) * 255.).round() as u32;
            }
            if ink == 0 {
                let gray = if style.notice {
                    alpha / 7
                } else if dark {
                    alpha
                } else {
                    0
                };
                *p = (alpha << 24) | (gray * 0x010101);
                continue;
            }
            let (idx, is_label) = if x < 86. {
                (0, x < 51.)
            } else if x < 165. {
                (1, x < 131.)
            } else {
                (2, x < 184. || (216. + extra..228. + extra).contains(&x))
            };
            let color = if metrics {
                match style.colors[(!is_label) as usize] {
                    Some(u32::MAX) => mono,
                    Some(c) => c,
                    None => accents[idx],
                }
            } else {
                mono
            };
            let base = alpha * (255 - ink) / 255;
            let channel = |shift: u32| {
                (((color >> shift) & 255u32) * ink + 127) / 255
                    + if style.notice {
                        base / 7
                    } else if dark {
                        base
                    } else {
                        0
                    }
            };
            *p = ((ink + base) << 24) | (channel(16) << 16) | (channel(8) << 8) | channel(0);
        }
    }
}
unsafe fn render(h: HWND, text: &str, dark: bool, style: &MeterStyle) {
    let Area(_, _, w, hgt) = rect(h);
    if w <= 0 || hgt <= 0 {
        return;
    }
    let mut info: BITMAPINFO = zeroed();
    info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = w;
    info.bmiHeader.biHeight = -hgt;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    let mut bits = null_mut();
    let dc = CreateCompatibleDC(null_mut());
    if dc.is_null() {
        return;
    }
    let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if bmp.is_null() {
        DeleteDC(dc);
        return;
    }
    let old = SelectObject(dc, bmp);
    PatBlt(dc, 0, 0, w, hgt, BLACKNESS);
    let extra = style.extra();
    let px = |n: i32| (n * w + style.width() / 2) / style.width();
    let make_font = |size, face| {
        CreateFontW(
            -px(size),
            0,
            0,
            0,
            if style.bold { 700 } else { 400 },
            0,
            0,
            0,
            1,
            0,
            0,
            ANTIALIASED_QUALITY as u32,
            0,
            face,
        )
    };
    let font = make_font(11, style.face.as_ptr());
    let arrows = make_font(11, w!("Microsoft YaHei UI"));
    let small = make_font(9, style.face.as_ptr());
    let previous = SelectObject(dc, font);
    let metrics = text.contains('|');
    SetTextColor(dc, 0xffffff);
    SetBkMode(dc, TRANSPARENT as i32);
    let label = |x, end, s: &str| {
        let mut r = RECT {
            left: px(x),
            top: 0,
            right: px(end),
            bottom: hgt,
        };
        DrawTextW(
            dc,
            wide(s).as_ptr(),
            -1,
            &mut r,
            (if metrics { DT_LEFT } else { DT_CENTER }) | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
    };
    let mut fields = text.split('|');
    if let (Some(cpu), Some(mem), Some(down), Some(up)) =
        (fields.next(), fields.next(), fields.next(), fields.next())
    {
        let value = |x, end, s: &str| {
            let (number, unit) = s.split_at(
                s.find(|c: char| !c.is_ascii_digit() && c != '.')
                    .unwrap_or(s.len()),
            );
            let mut size = SIZE { cx: 0, cy: 0 };
            GetTextExtentPoint32W(dc, wide(number).as_ptr(), number.len() as i32, &mut size);
            label(x, end, number);
            SelectObject(dc, small);
            SetTextColor(dc, 0xaaaaaa);
            let mut r = RECT {
                left: px(x) + size.cx,
                top: px(2),
                right: px(end),
                bottom: hgt,
            };
            DrawTextW(
                dc,
                wide(unit).as_ptr(),
                -1,
                &mut r,
                DT_SINGLELINE | DT_VCENTER,
            );
            SelectObject(dc, font);
            SetTextColor(dc, 0xffffff);
        };
        label(27, 51, "CPU");
        value(53, 83, &format!("{cpu}%"));
        label(106, 131, "内存");
        if mem == "--" {
            label(132, 163, mem)
        } else {
            value(132, 163, mem)
        }
        SelectObject(dc, arrows);
        label(174, 184, "↓");
        label(218 + extra, 228 + extra, "↑");
        SelectObject(dc, font);
        value(184, 216 + extra, down);

        value(228 + extra, 263 + 2 * extra, up);
    } else {
        label(9, style.width() - 9, text);
    }
    GdiFlush();
    composite(
        std::slice::from_raw_parts_mut(bits.cast(), w as usize * hgt as usize),
        w as usize,
        hgt as usize,
        dark,
        metrics,
        style,
    );
    let blend = BLENDFUNCTION {
        BlendOp: 0,
        BlendFlags: 0,
        SourceConstantAlpha: style.opacity,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    UpdateLayeredWindow(
        h,
        null_mut(),
        null(),
        &SIZE { cx: w, cy: hgt },
        dc,
        &POINT { x: 0, y: 0 },
        0,
        &blend,
        ULW_ALPHA,
    );
    SelectObject(dc, previous);
    DeleteObject(font);
    DeleteObject(small);
    DeleteObject(arrows);
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
}
