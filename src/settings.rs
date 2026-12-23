use super::*;
use serde_json::{json, Value};
use std::{fs, io, path::PathBuf};
use windows_sys::Win32::{
    System::Registry::*,
    UI::Controls::{Dialogs::*, *},
};
thread_local! {static DIALOG_FONT:std::cell::Cell<HFONT>=const{std::cell::Cell::new(null_mut())};}

#[derive(Clone)]
pub struct Settings(pub Value);
impl Default for Settings {
    fn default() -> Self {
        Self(json!({
        "Cleanup":{"DoubleCtrl":false,"HotKeyEnabled":false,"HotKeyData":196685},
        "Performance":{"Capsule":false,"LabelColor":"color","ValueColor":"single","LabelRgb":"#46CFF4","ValueRgb":"#FFFFFF","Format":"compact","FontSize":11,"FontBold":true,"Font":"Microsoft YaHei UI","Opacity":100,"Offset":0,"Left":false},
        "Modules":{"ScreenshotEnabled":true,"MouseSelectionEnabled":true,"EyeCareEnabled":true,"MemoryCleanupEnabled":false},
        "Selection":{"HotKeyData":131078},
        "Screenshot":{"HotKeyEnabled":true,"HotKeyData":131121,"TopMost":true,"SaveDirectory":null},
        "EyeCare":{"WorkMinutes":20,"BreakSeconds":20,"ScreenScope":0,"Tips":"看看 20 英尺（约 6 米）外，放松眼睛。","BackgroundMediaPath":null}
        }))
    }
}
pub const MODULES: [&str; 4] = [
    "ScreenshotEnabled",
    "MouseSelectionEnabled",
    "EyeCareEnabled",
    "MemoryCleanupEnabled",
];
fn modifiers(key: u32) -> u32 {
    MOD_NOREPEAT | ((key >> 16) & 2) | ((key >> 14) & 4) | ((key >> 18) & 1)
}
pub unsafe fn release_keys(owner: HWND) {
    for id in [1, 2, 3] {
        UnregisterHotKey(owner, id);
    }
}
impl Settings {
    pub fn selection_key(&self) -> u32 {
        self.0["Selection"]["HotKeyData"]
            .as_u64()
            .unwrap_or_default() as u32
    }
    fn keys(&self) -> Result<[u32; 3], &'static str> {
        let mut keys = [0; 3];
        for (i, name) in ["Screenshot", "Cleanup", "Selection"].iter().enumerate() {
            let s = &self.0[*name];
            if i == 2 {
                if !self.enabled(1) || matches!(self.selection_key() & 255, 5 | 6) {
                    continue;
                }
            } else if s["HotKeyEnabled"] != true || (i == 0 && !self.enabled(0)) {
                continue;
            }
            let key = s["HotKeyData"].as_u64().unwrap_or_default();
            let vk = key & 255;
            if key & !0x700ff != 0
                || matches!(vk, 0..=6 | 16..=18 | 91 | 92 | 123 | 160..=165)
                || (i != 0 && key <= 255 && !(112..=135).contains(&vk))
            {
                return Err("请使用 Ctrl、Alt 或 Shift 组合键，或独立功能键。F12 由系统保留。");
            }
            if keys[..i].contains(&(key as u32)) {
                return Err("截图、选框和内存清理不能使用同一快捷键。");
            }
            keys[i] = key as u32;
        }
        Ok(keys)
    }
    pub unsafe fn register_keys(&self, owner: HWND) -> Result<(), &'static str> {
        let keys = self.keys()?;
        let mut result = Ok(());
        for (i, key) in keys.into_iter().enumerate() {
            if key != 0 && RegisterHotKey(owner, i as i32 + 1, modifiers(key), key & 255) == 0 {
                result = Err(match i {
                    0 => "截图快捷键已被占用，请更换。",
                    1 => "清理快捷键已被占用，请更换。",
                    _ => "选框快捷键已被占用，请更换。",
                });
            }
        }
        result
    }

    pub fn theme(&self) -> &str {
        match self.0["Theme"].as_str() {
            Some(t @ ("light" | "dark")) => t,
            _ => "system",
        }
    }
    fn path() -> io::Result<PathBuf> {
        Ok(PathBuf::from(
            std::env::var_os("LOCALAPPDATA").ok_or_else(|| io::Error::other("LOCALAPPDATA"))?,
        )
        .join("DeskBox")
        .join("settings.json"))
    }
    fn parse(s: &str) -> io::Result<Self> {
        let mut v: Value = serde_json::from_str(s.trim_start_matches('\u{feff}'))?;
        let err = || io::Error::other("配置格式错误");
        let defaults = Self::default();
        if !v.is_object() {
            return Err(err());
        }
        for (section, fields) in defaults.0.as_object().unwrap() {
            if v[section].is_null() {
                v[section] = json!({});
            }
            if !v[section].is_object() {
                return Err(err());
            }
            for (key, d) in fields.as_object().unwrap() {
                if v[section][key].is_null() {
                    v[section][key] = d.clone();
                }
                let a = &v[section][key];
                if (d.is_boolean() && !a.is_boolean())
                    || (d.is_string() && !a.is_string())
                    || (d.is_number() && !a.is_number())
                    || (d.is_null() && !a.is_null() && !a.is_string())
                {
                    return Err(err());
                }
            }
        }
        let cfg = Self(v);
        if !cfg.valid() {
            return Err(err());
        }
        Ok(cfg)
    }
    fn valid(&self) -> bool {
        let p = &self.0["Performance"];
        if GROUPS
            .iter()
            .any(|(_, key, choices)| !choices.iter().any(|v| p[*key] == *v))
            || ["LabelRgb", "ValueRgb"]
                .iter()
                .any(|key| rgb(&p[*key]).is_none())
            || !FONTS.iter().any(|f| p["Font"] == *f)
            || !matches!(p["FontSize"].as_u64(), Some(10 | 11 | 14))
            || !p["FontBold"].is_boolean()
            || !p["Left"].is_boolean()
            || !p["Opacity"]
                .as_u64()
                .is_some_and(|n| (10..=100).contains(&n) && n % 10 == 0)
            || !p["Offset"].as_u64().is_some_and(|n| n <= 1000)
        {
            return false;
        }
        self.0["Selection"]["HotKeyData"]
            .as_u64()
            .is_some_and(|k| k & !0x700ff == 0 && k & 255 >= 5)
            && self.0["Screenshot"]["HotKeyData"]
                .as_u64()
                .is_some_and(|k| k <= 0x7ffff)
            && self.0["EyeCare"]["ScreenScope"]
                .as_u64()
                .is_some_and(|n| n <= 1)
            && [self.seconds(true), self.seconds(false)]
                .iter()
                .all(|&n| (0.001..=2147483.).contains(&n))
    }
    pub fn load() -> io::Result<Self> {
        match fs::read_to_string(Self::path()?) {
            Ok(s) => Self::parse(&s),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }
    pub fn save(&self) -> io::Result<()> {
        let path = Self::path()?;
        fs::create_dir_all(path.parent().unwrap())?;
        let staging = path.with_extension("json.new");
        fs::write(&staging, serde_json::to_vec_pretty(&self.0)?)?;
        fs::rename(staging, path)
    }
    pub fn enabled(&self, i: usize) -> bool {
        self.0["Modules"][MODULES[i]] == true
    }
    pub fn seconds(&self, work: bool) -> f64 {
        let eye = &self.0["EyeCare"];
        if work {
            eye["WorkMinutes"].as_f64().unwrap_or_default() * 60.
        } else {
            eye["BreakSeconds"].as_f64().unwrap_or_default()
        }
    }
    pub unsafe fn dialog(&mut self, h: HWND) -> bool {
        InitCommonControls();
        let result = DialogBoxParamW(
            GetModuleHandleW(null()),
            2 as _,
            h,
            Some(dialog),
            self as *mut _ as isize,
        );
        let font = DIALOG_FONT.replace(null_mut());
        if !font.is_null() {
            DeleteObject(font);
        }
        if result == -1 {
            warn("设置窗口创建失败")
        }
        result == 1
    }
}
const COLORS: &[&str] = &["single", "color", "custom"];
const GROUPS: [(i32, &str, &[&str]); 3] = [
    (80, "LabelColor", COLORS),
    (83, "ValueColor", COLORS),
    (86, "Format", &["standard", "compact", "smooth"]),
];
const FONTS: [&str; 4] = ["Microsoft YaHei UI", "Segoe UI", "Arial", "Consolas"];
pub fn rgb(v: &Value) -> Option<u32> {
    let s = v.as_str()?.strip_prefix('#')?;
    (s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| u32::from_str_radix(s, 16).ok())
        .flatten()
}
unsafe fn shortcut_mode(h: HWND) {
    let custom = IsDlgButtonChecked(h, 47) != 0;
    ShowWindow(GetDlgItem(h, 48), if custom { SW_SHOW } else { SW_HIDE });
    ShowWindow(GetDlgItem(h, 51), if custom { SW_HIDE } else { SW_SHOW });
}
unsafe fn selection_mode(h: HWND) {
    let mode = SendDlgItemMessageW(h, 94, CB_GETCURSEL, 0, 0);
    let keyboard = mode == 2;
    let enabled = IsDlgButtonChecked(h, 31) as i32;
    let hint = if enabled == 0 {
        ""
    } else if keyboard {
        "请避开应用内快捷键"
    } else if (95..=97).any(|id| IsDlgButtonChecked(h, id) != 0) {
        "先按修饰键，再按侧键"
    } else if mode == 0 {
        "单按将占用后退键"
    } else {
        "单按将占用前进键"
    };
    SetDlgItemTextW(h, 99, wide(hint).as_ptr());
    EnableWindow(GetDlgItem(h, 94), enabled);
    for id in 95..=98 {
        let c = GetDlgItem(h, id);
        EnableWindow(c, enabled);
        ShowWindow(
            c,
            if keyboard == (id == 98) {
                SW_SHOW
            } else {
                SW_HIDE
            },
        );
    }
}
unsafe fn appearance(h: HWND, open: bool) {
    for id in [33, 35, 36, 37, 38, 42, 45, 46, 47, 48, 49, 50, 51] {
        ShowWindow(GetDlgItem(h, id), if open { SW_HIDE } else { SW_SHOW });
    }
    for id in (60..=76).chain(79..=93) {
        ShowWindow(GetDlgItem(h, id), if open { SW_SHOW } else { SW_HIDE });
    }
    if !open {
        shortcut_mode(h);
    }
    SetFocus(GetDlgItem(h, if open { 76 } else { 50 }));
    InvalidateRect(h, null(), 1);
}
unsafe fn mode_hint(h: HWND) {
    let hint = if IsDlgButtonChecked(h, 36) != 0 {
        "隐藏后停止采样，仍可用快捷键或托盘清理"
    } else if IsDlgButtonChecked(h, 35) != 0 {
        "单击胶囊清理内存，停止监控采样"
    } else {
        "双击监控区清理内存"
    };
    SetDlgItemTextW(h, 38, wide(hint).as_ptr());
}
unsafe fn update_choices(h: HWND) {
    for (edit, id) in [(61, 82), (63, 85)] {
        EnableWindow(GetDlgItem(h, edit), IsDlgButtonChecked(h, id) as i32);
    }
    let hint = if IsDlgButtonChecked(h, 86) != 0 {
        "标准单位  ·  1.3 MB/s"
    } else if IsDlgButtonChecked(h, 88) != 0 {
        "最近 3 次采样的平均值  ·  1.3 MB/s"
    } else {
        "简写单位  ·  1.3M"
    };
    SetDlgItemTextW(h, 69, wide(hint).as_ptr());
}
unsafe fn load_choices(h: HWND, p: &Value) {
    for (id, key, choices) in GROUPS {
        let index = choices
            .iter()
            .position(|v| p[key] == *v)
            .unwrap_or_default();
        CheckRadioButton(h, id, id + 2, id + index as i32);
    }
    for (id, key) in [(61, "LabelRgb"), (63, "ValueRgb")] {
        SetDlgItemTextW(h, id, wide(p[key].as_str().unwrap_or_default()).as_ptr());
    }
    CheckRadioButton(
        h,
        89,
        91,
        match p["FontSize"].as_u64() {
            Some(10) => 89,
            Some(14) => 91,
            _ => 90,
        },
    );
    CheckRadioButton(h, 92, 93, if p["Left"] == true { 93 } else { 92 });
    CheckDlgButton(h, 66, (p["FontBold"] == true) as u32);
    SetDlgItemTextW(h, 74, wide(&p["Offset"].to_string()).as_ptr());
    SendDlgItemMessageW(
        h,
        71,
        CB_SETCURSEL,
        FONTS
            .iter()
            .position(|f| p["Font"] == *f)
            .unwrap_or_default(),
        0,
    );
    SendDlgItemMessageW(
        h,
        68,
        CB_SETCURSEL,
        (100 - p["Opacity"].as_u64().unwrap_or(100)) as usize / 10,
        0,
    );
    update_choices(h);
}
unsafe fn set_dialog_font(h: HWND) {
    let dpi = GetDpiForWindow(h) as i32;
    let size = 15;
    let font = CreateFontW(
        -(size * dpi / 96),
        0,
        0,
        0,
        600,
        0,
        0,
        0,
        1,
        0,
        0,
        5,
        0,
        w!("Microsoft YaHei UI"),
    );
    if font.is_null() {
        return;
    }
    let old = DIALOG_FONT.replace(font);
    for id in (1..=2)
        .chain(10..=18)
        .chain(30..=38)
        .chain(46..=50)
        .chain([76])
        .chain(52..=55)
        .chain(60..=75)
        .chain(79..=99)
    {
        let c = GetDlgItem(h, id);
        if !c.is_null() {
            SendMessageW(c, WM_SETFONT, font as _, 1);
        }
    }
    if !old.is_null() {
        DeleteObject(old);
    }
}
unsafe fn style(h: HWND, cfg: &Settings) {
    let dark = panel::dark(cfg.theme());
    panel::title(h, dark);
    for id in (1..=2)
        .chain(10..=18)
        .chain(30..=38)
        .chain(46..=50)
        .chain([76])
        .chain(60..=75)
        .chain(79..=98)
    {
        SetWindowTheme(
            GetDlgItem(h, id),
            if dark {
                w!("DarkMode_Explorer")
            } else {
                w!("Explorer")
            },
            null(),
        );
    }
    RedrawWindow(
        h,
        null(),
        null_mut(),
        RDW_ERASE | RDW_INVALIDATE | RDW_ALLCHILDREN,
    );
}
unsafe extern "system" fn dialog(h: HWND, msg: u32, w: usize, l: isize) -> isize {
    let data = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Settings;
    if !data.is_null() && msg == WM_ERASEBKGND {
        let dc = w as HDC;
        let dark = panel::dark((*data).theme());
        let mut r = zeroed();
        GetClientRect(h, &mut r);
        let state = SaveDC(dc);
        let brush = GetStockObject(DC_BRUSH);
        SetDCBrushColor(dc, if dark { 0x242221 } else { 0xf8f6f4 });
        FillRect(dc, &r, brush);
        SelectObject(dc, brush);
        SelectObject(dc, GetStockObject(DC_PEN));
        SetDCPenColor(dc, if dark { 0x443e39 } else { 0xe9e4df });
        SetDCBrushColor(dc, if dark { 0x302c29 } else { 0xffffff });
        let advanced = GetWindowLongW(GetDlgItem(h, 76), GWL_STYLE) as u32 & WS_VISIBLE != 0;
        let right: &[_] = if advanced {
            &[(298, 28, 548, 242)]
        } else {
            &[(298, 28, 548, 125), (298, 133, 548, 242)]
        };
        for (left, top, right, bottom) in
            [(10, 28, 292, 68), (10, 73, 292, 134), (10, 139, 292, 242)]
                .into_iter()
                .chain(right.iter().copied())
        {
            let mut card = RECT {
                left,
                top,
                right,
                bottom,
            };
            MapDialogRect(h, &mut card);
            RoundRect(dc, card.left, card.top, card.right, card.bottom, 22, 22);
        }
        RestoreDC(dc, state);
        return 1;
    }
    if !data.is_null() && msg == WM_DRAWITEM && (41..=45).contains(&w) {
        let item = &*(l as *const DRAWITEMSTRUCT);
        let dc = item.hDC;
        let dark = panel::dark((*data).theme());
        let index = w - 41;
        let icons = [
            w!("\u{e713}"),
            w!("\u{e950}"),
            w!("\u{e722}"),
            w!("\u{e7b3}"),
            w!("\u{e74d}"),
        ];
        let colors = if dark {
            [0xffbd80, 0xd8df48, 0x78baff, 0x89da66, 0xf389d3]
        } else {
            [0xb76815, 0x888000, 0x1264ba, 0x368322, 0xb3458b]
        };
        SetDCBrushColor(dc, if dark { 0x302c29 } else { 0xffffff });
        FillRect(dc, &item.rcItem, GetStockObject(DC_BRUSH));
        SetBkMode(dc, TRANSPARENT as i32);
        let mut r = item.rcItem;
        let size = (r.bottom - r.top) * 11 / 20;
        let mut name = [0; 32];
        GetWindowTextW(item.hwndItem, name.as_mut_ptr(), 32);
        for icon in [true, false] {
            let font = CreateFontW(
                -size,
                0,
                0,
                0,
                if icon { 400 } else { 700 },
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                if icon {
                    w!("Segoe MDL2 Assets")
                } else {
                    w!("Microsoft YaHei UI")
                },
            );
            let old = SelectObject(dc, font);
            SetTextColor(
                dc,
                if icon {
                    colors[index]
                } else if dark {
                    0xfff8f4
                } else {
                    0x332922
                },
            );
            DrawTextW(
                dc,
                if icon { icons[index] } else { name.as_ptr() },
                -1,
                &mut r,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            SelectObject(dc, old);
            DeleteObject(font);
            r.left += size * 3 / 2;
        }
        return 1;
    }
    if !data.is_null() && msg == WM_SETTINGCHANGE {
        style(h, &*data);
    }
    if !data.is_null() && msg == WM_DRAWITEM && ((20..=22).contains(&w) || w == 40) {
        let item = &*(l as *const DRAWITEMSTRUCT);
        let dc = item.hDC;
        let mode = (*data).theme();
        let active = w != 40 && mode == panel::THEMES[w - 20];
        let dark = panel::dark(mode);
        let bg = match (active, dark) {
            (true, true) => 0x524130,
            (true, false) => 0xfcead4,
            (false, true) => 0x242221,
            _ => 0xf8f6f4,
        };
        SetDCBrushColor(dc, bg);
        FillRect(dc, &item.rcItem, GetStockObject(DC_BRUSH));
        SetTextColor(
            dc,
            match (active, dark) {
                (true, true) => 0xffd38a,
                (true, false) => 0x984f00,
                (_, true) => 0xececec,
                _ => 0x504840,
            },
        );
        let font = CreateFontW(
            -((item.rcItem.bottom - item.rcItem.top) * 5 / 10),
            0,
            0,
            0,
            if w == 40 { 600 } else { 400 },
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            if w == 40 {
                w!("Microsoft YaHei UI")
            } else {
                w!("Segoe MDL2 Assets")
            },
        );
        let old = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT as i32);
        let mut r = item.rcItem;
        DrawTextW(
            dc,
            if w == 40 {
                w!("设置")
            } else {
                [w!("\u{e7f4}"), w!("\u{e706}"), w!("\u{e708}")][w - 20]
            },
            -1,
            &mut r,
            DT_SINGLELINE | DT_VCENTER | if w == 40 { DT_LEFT } else { DT_CENTER },
        );
        if item.itemState & ODS_FOCUS != 0 {
            DrawFocusRect(dc, &r);
        }
        SelectObject(dc, old);
        DeleteObject(font);
        return 1;
    }
    if matches!(msg, WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORBTN) {
        let settings = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Settings;
        if !settings.is_null() {
            let dark = panel::dark((*settings).theme());
            let dc = w as HDC;
            let color = if !dark && msg == WM_CTLCOLOREDIT {
                0xf6f3ef
            } else if !dark {
                0xffffff
            } else if msg == WM_CTLCOLOREDIT {
                0x393533
            } else {
                0x302c29
            };
            SetBkColor(dc, color);
            SetTextColor(dc, if dark { 0xffffff } else { 0x352e29 });
            SetDCBrushColor(dc, color);
            return GetStockObject(DC_BRUSH) as isize;
        }
    }
    if msg == WM_INITDIALOG {
        SendMessageW(h, WM_SETICON, ICON_SMALL as usize, app_icon() as isize);
        spin_if_enabled(GetWindow(h, GW_OWNER));
        SetWindowLongPtrW(h, GWLP_USERDATA, l as _);
        let data = l as *const Settings;
        let v = &(*data).0;
        style(h, &*data);

        let mode = if !(*data).enabled(3) {
            36
        } else if v["Performance"]["Capsule"] == true {
            35
        } else {
            33
        };
        CheckDlgButton(h, mode, 1);
        CheckDlgButton(h, 34, startup() as u32);
        let cleanup = &v["Cleanup"];
        CheckDlgButton(
            h,
            if cleanup["HotKeyEnabled"] == true {
                47
            } else if cleanup["DoubleCtrl"] == true {
                37
            } else {
                46
            },
            1,
        );
        for i in 0..3 {
            CheckDlgButton(h, 30 + i, (*data).enabled(i as usize) as u32);
        }

        set_dialog_font(h);
        for label in ["侧键 4", "侧键 5", "键盘组合"] {
            SendDlgItemMessageW(h, 94, CB_ADDSTRING, 0, wide(label).as_ptr() as isize);
        }
        let key = (*data).selection_key();
        let mode = match key & 255 {
            5 => 0,
            6 => 1,
            _ => 2,
        };
        SendDlgItemMessageW(h, 94, CB_SETCURSEL, mode, 0);
        for (id, mask) in [(95, 0x20000), (96, 0x40000), (97, 0x10000)] {
            CheckDlgButton(h, id, (key & mask != 0) as u32);
        }
        selection_mode(h);
        let s = &v["Screenshot"];
        let e = &v["EyeCare"];
        for (i, b) in [
            (10, s["HotKeyEnabled"] == true),
            (12, s["TopMost"] == true),
            (17, e["ScreenScope"] == 1),
        ] {
            CheckDlgButton(h, i, b as u32);
        }
        for (id, section) in [(11, s), (48, cleanup), (98, &v["Selection"])] {
            if id == 98 && mode != 2 {
                continue;
            }
            let key = section["HotKeyData"].as_u64().unwrap_or_default() as usize;
            SendDlgItemMessageW(h, id, HKM_SETHOTKEY, (key & 255) | ((key >> 8) & 0x700), 0);
        }
        for (i, t) in [
            (13, e["WorkMinutes"].to_string()),
            (14, e["BreakSeconds"].to_string()),
            (15, e["Tips"].as_str().unwrap_or_default().into()),
            (
                16,
                e["BackgroundMediaPath"].as_str().unwrap_or_default().into(),
            ),
        ] {
            SetDlgItemTextW(h, i, wide(&t).as_ptr());
        }
        for face in FONTS {
            SendDlgItemMessageW(h, 71, CB_ADDSTRING, 0, wide(face).as_ptr() as isize);
        }
        for n in (1..=10).rev() {
            SendDlgItemMessageW(
                h,
                68,
                CB_ADDSTRING,
                0,
                wide(&format!("{}%", n * 10)).as_ptr() as isize,
            );
        }
        load_choices(h, &v["Performance"]);
        appearance(h, false);
        mode_hint(h);
        SetLayeredWindowAttributes(h, 0, 247, LWA_ALPHA);
        for id in (80..=93).chain([
            33, 35, 36, 37, 46, 47, 48, 50, 76, 79, 18, 1, 2, 11, 13, 14, 15, 16, 61, 63, 74, 98,
        ]) {
            let c = GetDlgItem(h, id);
            let Area(_, _, w, height) = rect(c);
            if matches!(id, 13..=16 | 61 | 63 | 74) {
                SetWindowLongW(
                    c,
                    GWL_EXSTYLE,
                    GetWindowLongW(c, GWL_EXSTYLE) & !(WS_EX_CLIENTEDGE as i32),
                );
                SetWindowLongW(
                    c,
                    GWL_STYLE,
                    GetWindowLongW(c, GWL_STYLE) & !(WS_BORDER as i32),
                );
                SetWindowPos(
                    c,
                    null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED | SWP_NOACTIVATE,
                );
                SendMessageW(c, EM_SETMARGINS, 3, 6 | (6 << 16));
            }
            let radius = height / 2;
            let region = CreateRoundRectRgn(0, 0, w + 1, height + 1, radius, radius);
            if SetWindowRgn(c, region, 1) == 0 {
                DeleteObject(region);
            }
        }
        return 1;
    }
    if msg != WM_COMMAND {
        return 0;
    }
    match (w & 65535) as i32 {
        20..=22 if !data.is_null() && w >> 16 == 0 => {
            (&mut *data).0["Theme"] = json!(panel::THEMES[w - 20]);
            style(h, &*data);
        }
        46 | 47 | 37 => shortcut_mode(h),
        31 | 94..=97 => selection_mode(h),
        50 | 76 => appearance(h, w == 50),
        33 | 35 | 36 => mode_hint(h),
        79 => load_choices(h, &Settings::default().0["Performance"]),
        80..=88 => update_choices(h),
        IDCANCEL => {
            EndDialog(h, 0);
        }
        18 => {
            if let Some(path) = file(h, false) {
                SetDlgItemTextW(h, 16, wide(&path).as_ptr());
            }
        }
        IDOK => {
            let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Settings;
            if p.is_null() {
                return 0;
            }
            let mut cfg = (*p).clone();
            let text = |id| {
                let mut buf = [0u16; 32768];
                let n = GetDlgItemTextW(h, id, buf.as_mut_ptr(), buf.len() as i32);
                String::from_utf16_lossy(&buf[..n as usize])
            };
            let hotkey = |id| {
                let k = SendDlgItemMessageW(h, id, HKM_GETHOTKEY, 0, 0) as u32;
                json!((k & 255) | ((k & 0x700) << 8))
            };
            let mode = SendDlgItemMessageW(h, 94, CB_GETCURSEL, 0, 0);
            if mode == 2 {
                let key = hotkey(98);
                if key.as_u64().unwrap_or_default() & 255 > 6 {
                    cfg.0["Selection"]["HotKeyData"] = key;
                } else if IsDlgButtonChecked(h, 31) != 0 {
                    warn("请在选框快捷键输入框中按下键盘组合键。");
                    return 1;
                }
            } else if matches!(mode, 0 | 1) {
                cfg.0["Selection"]["HotKeyData"] = json!(
                    (5 + mode as u32)
                        | (IsDlgButtonChecked(h, 95) << 17)
                        | (IsDlgButtonChecked(h, 96) << 18)
                        | (IsDlgButtonChecked(h, 97) << 16)
                );
            } else {
                return 1;
            }
            let s = &mut cfg.0["Screenshot"];
            s["HotKeyEnabled"] = json!(IsDlgButtonChecked(h, 10) != 0);
            s["TopMost"] = json!(IsDlgButtonChecked(h, 12) != 0);
            s["HotKeyData"] = hotkey(11);
            let e = &mut cfg.0["EyeCare"];
            e["WorkMinutes"] = json!(text(13).trim().parse::<f64>().ok());
            e["BreakSeconds"] = json!(text(14).trim().parse::<f64>().ok());
            e["Tips"] = json!(text(15));
            let path = text(16);
            e["BackgroundMediaPath"] = json!((!path.is_empty()).then_some(&path));
            e["ScreenScope"] = json!(IsDlgButtonChecked(h, 17));
            let perf = &mut cfg.0["Performance"];
            for (id, key, choices) in GROUPS {
                let i = (0..3)
                    .find(|i| IsDlgButtonChecked(h, id + i) != 0)
                    .unwrap_or_default();
                perf[key] = json!(choices[i as usize]);
            }
            for (id, key, mode) in [
                (61, "LabelRgb", "LabelColor"),
                (63, "ValueRgb", "ValueColor"),
            ] {
                let v = json!(text(id).trim());
                if perf[mode] == "custom" || rgb(&v).is_some() {
                    perf[key] = v;
                }
            }
            perf["Font"] =
                json!(FONTS.get(SendDlgItemMessageW(h, 71, CB_GETCURSEL, 0, 0) as usize));
            perf["FontBold"] = json!(IsDlgButtonChecked(h, 66) != 0);
            perf["FontSize"] = json!(if IsDlgButtonChecked(h, 89) != 0 {
                10
            } else if IsDlgButtonChecked(h, 91) != 0 {
                14
            } else {
                11
            });
            perf["Opacity"] = json!(100 - 10 * SendDlgItemMessageW(h, 68, CB_GETCURSEL, 0, 0));
            perf["Offset"] = json!(text(74).trim().parse::<u64>().ok());
            perf["Left"] = json!(IsDlgButtonChecked(h, 93) != 0);
            if !cfg.valid() {
                warn("请检查热键、工作和休息时长、偏移（0–1000）及颜色（#RRGGBB）。");
                return 1;
            }
            if !path.is_empty() && Image::load(&path).is_none() {
                warn("无法打开背景图片。");
                return 1;
            }
            cfg.0["Cleanup"]["DoubleCtrl"] = json!(IsDlgButtonChecked(h, 37) != 0);
            cfg.0["Performance"]["Capsule"] = json!(IsDlgButtonChecked(h, 35) != 0);
            cfg.0["Modules"][MODULES[3]] = json!(IsDlgButtonChecked(h, 36) == 0);
            for (i, k) in MODULES.iter().take(3).enumerate() {
                cfg.0["Modules"][k] = json!(IsDlgButtonChecked(h, 30 + i as i32) != 0);
            }
            let cleanup = &mut cfg.0["Cleanup"];
            cleanup["HotKeyEnabled"] = json!(IsDlgButtonChecked(h, 47) != 0);
            cleanup["HotKeyData"] = hotkey(48);
            let owner = GetWindow(h, GW_OWNER);
            if let Err(e) = cfg.register_keys(owner) {
                release_keys(owner);
                warn(e);
                return 1;
            }
            if let Err(e) = cfg.save() {
                release_keys(owner);
                warn(&format!("无法保存设置 {e}"));
                return 1;
            }
            if (IsDlgButtonChecked(h, 34) != 0) != startup() {
                toggle_startup();
            }
            *p = cfg;
            EndDialog(h, 1);
        }
        _ => return 0,
    }
    1
}

pub unsafe fn file(h: HWND, save: bool) -> Option<String> {
    let mut buf = [0u16; 32768];
    let mut o: OPENFILENAMEW = zeroed();
    o.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    o.hwndOwner = h;
    o.lpstrFile = buf.as_mut_ptr();
    o.nMaxFile = buf.len() as u32;
    o.Flags = OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST;
    let filter = if save {
        o.Flags |= OFN_OVERWRITEPROMPT;
        o.lpstrDefExt = w!("png");
        wide("PNG\0*.png\0JPEG\0*.jpg;*.jpeg\0BMP\0*.bmp\0")
    } else {
        o.Flags |= OFN_FILEMUSTEXIST;
        wide("图片\0*.png;*.jpg;*.jpeg;*.bmp;*.gif\0")
    };
    o.lpstrFilter = filter.as_ptr();
    let ok = if save {
        GetSaveFileNameW(&mut o)
    } else {
        GetOpenFileNameW(&mut o)
    };
    if ok == 0 {
        if CommDlgExtendedError() != 0 {
            warn("文件对话框打开失败")
        }
        return None;
    }
    Some(String::from_utf16_lossy(
        &buf[..buf.iter().position(|x| *x == 0)?],
    ))
}

const RUN: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
pub unsafe fn startup() -> bool {
    RegGetValueW(
        HKEY_CURRENT_USER,
        RUN,
        NAME,
        RRF_RT_REG_SZ,
        null_mut(),
        null_mut(),
        null_mut(),
    ) == 0
}
pub unsafe fn toggle_startup() {
    let status = if startup() {
        RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME)
    } else {
        let Ok(path) = std::env::current_exe() else {
            return warn("找不到程序路径");
        };
        let data = wide(&format!("\"{}\"", path.display()));
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            RUN,
            NAME,
            REG_SZ,
            data.as_ptr().cast(),
            (data.len() * 2) as u32,
        )
    };
    if status != 0 {
        warn("无法修改开机自启设置")
    }
}
