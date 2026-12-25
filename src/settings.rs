use super::*;
use serde_json::{json, Value};
use std::{fs, io, path::PathBuf};
use windows_sys::Win32::{
    System::Registry::*,
    UI::Controls::{Dialogs::*, *},
};
thread_local! {static DIALOG_FONT:std::cell::Cell<HFONT>=const{std::cell::Cell::new(null_mut())};}
// Page boundaries follow the control order in widget.rc, including static labels.
unsafe fn show_tab(h: HWND, tab: i32) {
    CheckRadioButton(h, 103, 109, tab);
    let mut page = 0;
    let mut c = GetWindow(h, GW_CHILD);
    while !c.is_null() {
        page = match GetDlgCtrlID(c) {
            30 => 104,
            31 => 105,
            114 => 106,
            32 => 107,
            45 => 108,
            76 => -1,
            137 => 109,
            220 => 103,
            _ => page,
        };
        if page != 0 {
            ShowWindow(c, if tab == page { SW_SHOW } else { SW_HIDE });
        }
        c = GetWindow(c, GW_HWNDNEXT);
    }
    if tab == 105 {
        selection_mode(h)
    }
    if tab == 108 {
        shortcut_mode(h)
    }
    SetFocus(GetDlgItem(h, tab));
    RedrawWindow(
        h,
        null(),
        null_mut(),
        RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
    );
}
#[derive(Clone)]
pub struct Settings(pub Value);
impl Default for Settings {
    fn default() -> Self {
        let mut v = json!({
        "Cleanup":{"DoubleCtrl":false,"HotKeyEnabled":false,"HotKeyData":196685},
        "Performance":{"Capsule":false,"LabelColor":"color","ValueColor":"single","LabelRgb":"#46CFF4","ValueRgb":"#FFFFFF","Format":"compact","FontSize":11,"FontBold":true,"Font":"Microsoft YaHei UI","Opacity":100,"Offset":0,"Left":false},
        "Modules":{"ScreenshotEnabled":true,"MouseSelectionEnabled":true,"EyeCareEnabled":true,"MemoryCleanupEnabled":false},
        "Selection":{"HotKeyData":131078},
        "Screenshot":{"HotKeyEnabled":true,"HotKeyData":131264,"ShortcutDefaultsVersion":2,"TopMost":true,"SaveDirectory":null,"ToolbarKey":"Space"},
        "EyeCare":{"WorkMinutes":20,"BreakSeconds":20,"ScreenScope":0,"Tips":"看看 20 英尺（约 6 米）外，放松眼睛。","BackgroundMediaPath":null}
        });
        for (key, _) in TOOLS {
            v[key] = json!({"Enabled":false});
        }
        for &(_, section, _, _) in &HOTKEYS[3..] {
            v[section]["HotKeyData"] = json!(0);
        }
        for (i, key) in DEFAULT_KEYS {
            v[TOOLS[i].0]["HotKeyData"] = json!(key);
        }
        v["Screenshot"]["ShortcutDefaultsApplied"] = json!(true);
        v["Picker"]["Format"] = json!(0);
        v["History"]["Limit"] = json!(50);
        v["History"]["Text"] = json!(true);
        v["History"]["Image"] = json!(true);
        Self(v)
    }
}
pub const TOOLS: [(&str, &str); 7] = [
    ("Picker", "屏幕取色"),
    ("Annotate", "截图标注"),
    ("Pen", "屏幕画笔"),
    ("Ocr", "文字识别"),
    ("History", "剪贴板历史"),
    ("Scroll", "滚动长截图"),
    ("Live", "动态贴片"),
];
pub const PICK: usize = 0;
pub const EDIT: usize = 1;
pub const PEN: usize = 2;
pub const OCR: usize = 3;
pub const HISTORY: usize = 4;
pub const SCROLL: usize = 5;
pub const LIVE: usize = 6;
pub const CAPTURE_TOOLS: [usize; 5] = [EDIT, SCROLL, LIVE, OCR, PICK];
const TOOLBAR_KEYS: [(&str, u16); 3] = [
    ("Space", VK_SPACE),
    ("Ctrl", VK_CONTROL),
    ("Shift", VK_SHIFT),
];
pub const STANDALONE: [usize; 2] = [PEN, HISTORY];
// Ctrl+Alt, in toolbar order.
const DEFAULT_KEYS: [(usize, u32); 6] = [
    (EDIT, 0x20031),
    (SCROLL, 0x20032),
    (LIVE, 0x20033),
    (OCR, 0x20045),
    (PICK, 0x20051),
    (HISTORY, 0x3005a),
];
const OLD_DEFAULT_KEYS: [(usize, u32); 6] = [
    (EDIT, 0x60034),
    (SCROLL, 0x60032),
    (LIVE, 0x60033),
    (OCR, 0x60035),
    (PICK, 0x60036),
    (HISTORY, 0x60056),
];
// Dialog control, settings section, conflict label, WM_HOTKEY / tray command.
const HOTKEYS: [(i32, &str, &str, u32); 22] = [
    (11, "Screenshot", "普通截图", 5),
    (48, "Cleanup", "内存清理", 13),
    (98, "Selection", "鼠标选框", 98),
    (120, TOOLS[0].0, TOOLS[0].1, 40),
    (121, TOOLS[1].0, TOOLS[1].1, 41),
    (122, TOOLS[2].0, TOOLS[2].1, 42),
    (123, TOOLS[3].0, TOOLS[3].1, 43),
    (124, TOOLS[4].0, TOOLS[4].1, 44),
    (125, TOOLS[5].0, TOOLS[5].1, 45),
    (126, TOOLS[6].0, TOOLS[6].1, 46),
    (180, "EyeCare", "立即护眼", 6),
    (181, "PauseHistory", "暂停 / 恢复记录", 50),
    (182, "RestorePin", "恢复最近贴片", 52),
    (183, "ResetPass", "取消动态贴片穿透", 47),
    (184, "Performance", "切换任务栏显示", 4),
    (185, "OpenSettings", "打开设置", 11),
    (186, "ToggleCapture", "切换截图工具", 1),
    (187, "ToggleSelection", "切换鼠标选框", 2),
    (188, "ToggleEyeCare", "切换护眼提醒", 3),
    (189, "Startup", "切换开机自启", 9),
    (190, "EmptyBin", "清空贴片回收站", 10),
    (191, "Quit", "退出 DeskBox", 12),
];

unsafe fn enable_tools(h: HWND) {
    let checked = |id| IsDlgButtonChecked(h, id) != 0;
    let capture = checked(30);
    for i in CAPTURE_TOOLS {
        EnableWindow(GetDlgItem(h, 110 + i as i32), capture as i32);
    }
    for id in [10, 12, 171] {
        EnableWindow(GetDlgItem(h, id), capture as i32);
    }
    EnableWindow(GetDlgItem(h, 11), (capture && checked(10)) as i32);
    EnableWindow(GetDlgItem(h, 131), (capture && checked(110)) as i32);
    for i in 0..TOOLS.len() {
        EnableWindow(
            GetDlgItem(h, 120 + i as i32),
            (checked(110 + i as i32) && (capture || STANDALONE.contains(&i))) as i32,
        );
    }
    for id in [133, 134, 135, 181] {
        EnableWindow(GetDlgItem(h, id), checked(114) as i32);
    }
    EnableWindow(GetDlgItem(h, 180), checked(32) as i32);
    EnableWindow(GetDlgItem(h, 183), (capture && checked(116)) as i32);
}
unsafe fn load_tool_controls(h: HWND, c: &Settings) {
    for (i, (name, vk)) in TOOLBAR_KEYS.iter().enumerate() {
        SendDlgItemMessageW(h, 171, CB_ADDSTRING, 0, wide(name).as_ptr() as isize);
        if *vk == c.toolbar_key().1 {
            SendDlgItemMessageW(h, 171, CB_SETCURSEL, i, 0);
        }
    }
    for (i, (key, _)) in TOOLS.iter().enumerate() {
        CheckDlgButton(h, 110 + i as i32, (c.0[key]["Enabled"] == true) as u32);
    }
    for s in ["HEX", "RGB", "Unity Color"] {
        SendDlgItemMessageW(h, 131, CB_ADDSTRING, 0, wide(s).as_ptr() as isize);
    }
    SendDlgItemMessageW(
        h,
        131,
        CB_SETCURSEL,
        c.0["Picker"]["Format"].as_u64().unwrap_or(0) as usize,
        0,
    );
    SetDlgItemInt(h, 133, c.limit() as u32, 0);
    for (id, key) in [(134, "Text"), (135, "Image")] {
        CheckDlgButton(h, id, (c.0["History"][key] != false) as u32);
    }
    enable_tools(h);
}
unsafe fn save_tool_controls(h: HWND, c: &mut Settings) -> bool {
    let n = GetDlgItemInt(h, 133, null_mut(), 0);
    if !(1..=200).contains(&n)
        || (IsDlgButtonChecked(h, 114) != 0
            && IsDlgButtonChecked(h, 134) + IsDlgButtonChecked(h, 135) == 0)
    {
        show_tab(h, 106);
        warn("请设置 1–200 条历史，并选择记录类型。");
        return false;
    }
    for (i, (key, _)) in TOOLS.iter().enumerate() {
        c.0[key]["Enabled"] = json!(IsDlgButtonChecked(h, 110 + i as i32) != 0);
    }
    c.0["Picker"]["Format"] = json!(SendDlgItemMessageW(h, 131, CB_GETCURSEL, 0, 0));
    let Some(&(name, _)) =
        TOOLBAR_KEYS.get(SendDlgItemMessageW(h, 171, CB_GETCURSEL, 0, 0) as usize)
    else {
        return false;
    };
    c.0["Screenshot"]["ToolbarKey"] = json!(name);
    c.0["History"]["Limit"] = json!(n);
    for (id, key) in [(134, "Text"), (135, "Image")] {
        c.0["History"][key] = json!(IsDlgButtonChecked(h, id) != 0);
    }
    true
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
    for (_, _, _, cmd) in HOTKEYS {
        UnregisterHotKey(owner, cmd as i32);
    }
}
impl Settings {
    pub fn topmost(&self) -> bool {
        self.0["Screenshot"]["TopMost"] == true
    }
    pub fn selection_key(&self) -> u32 {
        self.0["Selection"]["HotKeyData"]
            .as_u64()
            .unwrap_or_default() as u32
    }
    pub fn toolbar_key(&self) -> (&'static str, u16) {
        TOOLBAR_KEYS
            .into_iter()
            .find(|(name, _)| self.0["Screenshot"]["ToolbarKey"] == *name)
            .unwrap_or(TOOLBAR_KEYS[0])
    }
    pub unsafe fn shortcut_text(&self, section: &str) -> String {
        let key = self.0[section]["HotKeyData"].as_u64().unwrap_or_default() as u32;
        if key & 255 == 0 {
            return "未设置".into();
        }
        let mut text = String::new();
        for (mask, label) in [
            (0x20000, "Ctrl + "),
            (0x40000, "Alt + "),
            (0x10000, "Shift + "),
        ] {
            if key & mask != 0 {
                text.push_str(label);
            }
        }
        let scan = MapVirtualKeyW(key & 255, MAPVK_VK_TO_VSC) << 16;
        let mut buf = [0; 64];
        let n = GetKeyNameTextW(
            (scan | ((((key & 255) == VK_OEM_3 as u32) as u32) << 13)) as i32,
            buf.as_mut_ptr(),
            buf.len() as i32,
        );
        text.push_str(&String::from_utf16_lossy(&buf[..n as usize]));
        text
    }
    pub fn tool(&self, i: usize) -> bool {
        self.0[TOOLS[i].0]["Enabled"] == true && (self.enabled(0) || STANDALONE.contains(&i))
    }
    pub fn limit(&self) -> usize {
        self.0["History"]["Limit"]
            .as_u64()
            .unwrap_or(50)
            .clamp(1, 200) as usize
    }
    fn active_key(&self, i: usize) -> Option<u64> {
        let (_, name, _, cmd) = HOTKEYS[i];
        let s = &self.0[name];
        let active = match cmd {
            5 => self.enabled(0) && s["HotKeyEnabled"] == true,
            13 => s["HotKeyEnabled"] == true,
            98 => self.enabled(1) && !matches!(self.selection_key() & 255, 5 | 6),
            40..=46 => self.tool((cmd - 40) as usize),
            6 => self.enabled(2),
            50 => self.tool(HISTORY),
            47 => self.tool(LIVE),
            _ => true,
        };
        (active && (i < 3 || s["HotKeyData"] != 0))
            .then(|| s["HotKeyData"].as_u64().unwrap_or_default())
    }
    fn keys(&self) -> Result<[u32; HOTKEYS.len()], String> {
        let mut keys = [0; HOTKEYS.len()];
        for (i, (_, _, label, _)) in HOTKEYS.into_iter().enumerate() {
            let Some(key) = self.active_key(i) else {
                continue;
            };
            let vk = key & 255;
            if key & !0x700ff != 0
                || matches!(vk, 0..=6 | 16..=18 | 91 | 92 | 123 | 160..=165)
                || (i != 0 && key <= 255 && !(112..=135).contains(&vk))
            {
                return Err(format!(
                    "「{label}」请使用 Ctrl、Alt 或 Shift 组合键，或独立功能键。F12 由系统保留。"
                ));
            }
            if let Some(j) = keys[..i].iter().position(|&k| k == key as u32) {
                return Err(format!("「{label}」与「{}」的快捷键重复。", HOTKEYS[j].2));
            }
            keys[i] = key as u32;
        }
        Ok(keys)
    }
    pub fn matches_hotkey(&self, cmd: usize, data: isize) -> bool {
        HOTKEYS
            .iter()
            .position(|k| k.3 as usize == cmd)
            .and_then(|i| self.active_key(i))
            .is_some_and(|key| {
                let key = key as u32;
                key != 0
                    && (data as u32 & !MOD_NOREPEAT)
                        == ((key & 255) << 16 | (modifiers(key) & !MOD_NOREPEAT))
            })
    }
    pub unsafe fn register_keys(&self, owner: HWND) -> Result<(), String> {
        let keys = self.keys()?;
        let mut result = Ok(());
        for ((_, _, label, cmd), key) in HOTKEYS.into_iter().zip(keys) {
            if key != 0 && RegisterHotKey(owner, cmd as i32, modifiers(key), key & 255) == 0 {
                result = Err(format!("「{label}」快捷键已被占用，请更换。"));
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
        // Older versions stored zero even for modes without a shortcut editor.
        let migrate = v["Screenshot"]["ShortcutDefaultsApplied"].is_null();
        let upgrade = v["Screenshot"]["ShortcutDefaultsApplied"] == true
            && v["Screenshot"]["ShortcutDefaultsVersion"].is_null();
        let old_keys = HOTKEYS.map(|(_, name, _, _)| v[name]["HotKeyData"].as_u64().unwrap_or(0));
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
        if migrate {
            for (i, key) in DEFAULT_KEYS {
                let name = TOOLS[i].0;
                let old = HOTKEYS
                    .iter()
                    .position(|(_, section, _, _)| *section == name)
                    .and_then(|n| old_keys.get(n))
                    .copied()
                    .unwrap_or_default();
                if old == 0 {
                    v[name]["HotKeyData"] = json!(if old_keys.contains(&(key as u64)) {
                        0
                    } else {
                        key
                    });
                }
            }
        }
        if upgrade {
            if v["Screenshot"]["HotKeyData"].as_u64() == Some(0x20031) {
                v["Screenshot"]["HotKeyData"] = json!(0x200c0);
            }
            for (i, old) in OLD_DEFAULT_KEYS {
                let name = TOOLS[i].0;
                if v[name]["HotKeyData"].as_u64() == Some(old as u64) {
                    if let Some((_, key)) = DEFAULT_KEYS.iter().find(|(n, _)| *n == i) {
                        v[name]["HotKeyData"] = json!(key);
                    }
                }
            }
            v["Screenshot"]["ShortcutDefaultsVersion"] = json!(2);
        }
        let cfg = Self(v);
        if !cfg.valid() {
            return Err(err());
        }
        Ok(cfg)
    }
    fn valid(&self) -> bool {
        if !self.0["Picker"]["Format"].as_u64().is_some_and(|f| f <= 2)
            || !self.0["History"]["Limit"]
                .as_u64()
                .is_some_and(|n| (1..=200).contains(&n))
            || HOTKEYS[3..].iter().any(|&(_, name, _, _)| {
                !self.0[name]["HotKeyData"]
                    .as_u64()
                    .is_some_and(|k| k & !0x700ff == 0)
            })
        {
            return false;
        }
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
    let font = panel::font(h, 14, 400, false);
    if font.is_null() {
        return;
    }
    let old = DIALOG_FONT.replace(font);
    let mut c = GetWindow(h, GW_CHILD);
    while !c.is_null() {
        SendMessageW(c, WM_SETFONT, font as _, 0);
        panel::decorate(c);
        c = GetWindow(c, GW_HWNDNEXT);
    }
    if !old.is_null() {
        DeleteObject(old);
    }
}
unsafe fn style(h: HWND, cfg: &Settings) {
    let dark = panel::dark(cfg.theme());
    panel::title(h, dark);
    for id in [
        10, 12, 17, 66, 95, 96, 97, 134, 135, 68, 71, 94, 131, 171, 13, 14, 15, 16, 61, 63, 74, 133,
    ] {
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
    if !data.is_null() {
        match msg {
            WM_ERASEBKGND => {
                panel::background(h, w as HDC, panel::dark((*data).theme()));
                return 1;
            }
            WM_DRAWITEM => {
                let item = &*(l as *const DRAWITEMSTRUCT);
                panel::draw(
                    item.hwndItem,
                    item.hDC,
                    &*data,
                    item.itemState & ODS_FOCUS != 0,
                );
                return 1;
            }
            WM_SETTINGCHANGE => style(h, &*data),
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORBTN => {
                return panel::control_color(l as HWND, w as HDC, panel::dark((*data).theme()))
            }
            _ => (),
        }
    }
    if msg == WM_INITDIALOG {
        SendMessageW(h, WM_SETICON, ICON_SMALL as usize, app_icon() as isize);
        let owner = GetWindow(h, GW_OWNER);
        if !owner.is_null() {
            spin_if_enabled(owner);
        }
        SetWindowLongPtrW(h, GWLP_USERDATA, l as _);
        let data = l as *mut Settings;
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
        for (id, section, _, _) in HOTKEYS {
            if id == 98 && mode != 2 {
                continue;
            }
            let key = v[section]["HotKeyData"].as_u64().unwrap_or_default() as usize;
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
        load_tool_controls(h, &*data);
        SetDlgItemTextW(
            h,
            140,
            wide(&format!(
                "当前版本  v{}    ·    Windows {} 位",
                env!("CARGO_PKG_VERSION"),
                usize::BITS
            ))
            .as_ptr(),
        );
        show_tab(h, 104);
        mode_hint(h);
        for id in [13, 14, 15, 16, 61, 63, 74, 133] {
            SendDlgItemMessageW(h, id, EM_SETMARGINS, 3, 8 | (8 << 16));
        }
        return 0;
    }
    if msg != WM_COMMAND {
        return 0;
    }
    match (w & 65535) as i32 {
        20..=22 if !data.is_null() && w >> 16 == 0 => {
            (&mut *data).0["Theme"] = json!(panel::THEMES[w - 20]);
            style(h, &*data);
        }
        103..=109 if w >> 16 == 0 => show_tab(h, w as i32),
        143..=145 if w >> 16 == 0 => update::action(h, w),
        10 | 30 | 32 | 110..=116 => enable_tools(h),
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
            if data.is_null() {
                return 0;
            }
            let mut cfg = (*data).clone();
            if !save_tool_controls(h, &mut cfg) {
                return 1;
            }
            let text = |id| {
                let mut buf = [0u16; 32768];
                let n = GetDlgItemTextW(h, id, buf.as_mut_ptr(), buf.len() as i32);
                String::from_utf16_lossy(&buf[..n as usize])
            };
            let hotkey = |id| {
                let k = SendDlgItemMessageW(h, id, HKM_GETHOTKEY, 0, 0) as u32;
                json!((k & 255) | ((k & 0x700) << 8))
            };
            for (id, section, _, _) in HOTKEYS {
                if id != 98 {
                    cfg.0[section]["HotKeyData"] = hotkey(id);
                }
            }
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
                show_tab(h, 107);
                warn("无法打开背景图片。");
                return 1;
            }
            cfg.0["Cleanup"]["DoubleCtrl"] = json!(IsDlgButtonChecked(h, 37) != 0);
            cfg.0["Performance"]["Capsule"] = json!(IsDlgButtonChecked(h, 35) != 0);
            cfg.0["Modules"][MODULES[3]] = json!(IsDlgButtonChecked(h, 36) == 0);
            for (i, k) in MODULES.iter().take(3).enumerate() {
                cfg.0["Modules"][k] = json!(IsDlgButtonChecked(h, 30 + i as i32) != 0);
            }
            cfg.0["Cleanup"]["HotKeyEnabled"] = json!(IsDlgButtonChecked(h, 47) != 0);
            let owner = GetWindow(h, GW_OWNER);
            if let Err(e) = cfg.register_keys(owner) {
                release_keys(owner);
                warn(&e);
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
            *data = cfg;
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
