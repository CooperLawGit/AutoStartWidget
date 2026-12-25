use super::*;
use windows_sys::Win32::{Graphics::Dwm::DwmSetWindowAttribute, System::Registry::*};
pub const THEMES: [&str; 3] = ["system", "light", "dark"];
pub unsafe fn dark(mode: &str) -> bool {
    if mode != "system" {
        return mode == "dark";
    }
    system_dark(w!("AppsUseLightTheme"))
}
pub unsafe fn system_dark(key: *const u16) -> bool {
    let mut value = 1u32;
    let mut len = 4;
    RegGetValueW(
        HKEY_CURRENT_USER,
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
        key,
        RRF_RT_REG_DWORD,
        null_mut(),
        (&mut value as *mut u32).cast(),
        &mut len,
    ) == 0
        && value == 0
}
pub unsafe fn title(h: HWND, dark: bool) {
    let flag = dark as i32;
    DwmSetWindowAttribute(h, 20, (&flag as *const i32).cast(), 4);
}

use windows_sys::Win32::UI::Controls::{
    IsDlgButtonChecked, BST_CHECKED, HKM_GETHOTKEY, HKM_SETHOTKEY,
};
pub unsafe fn font(h: HWND, size: i32, weight: i32, icon: bool) -> HFONT {
    CreateFontW(
        -scale(h, size),
        0,
        0,
        0,
        weight,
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
    )
}
unsafe fn scale(h: HWND, n: i32) -> i32 {
    (n * GetDpiForWindow(h) as i32 + 48) / 96
}
struct Palette {
    bg: u32,
    surface: u32,
    line: u32,
    text: u32,
    muted: u32,
    blue: u32,
    tint: u32,
    field: u32,
    off: u32,
    accent: [u32; 5],
}
fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            bg: 0x231b15,
            surface: 0x312720,
            line: 0x483a30,
            text: 0xf9f3ea,
            muted: 0xcdbaaa,
            blue: 0xffb373,
            tint: 0x553820,
            field: 0x281f18,
            off: 0x746252,
            accent: [0xffb373, 0xc9d657, 0x78bcff, 0xffabca, 0xa4d97a],
        }
    } else {
        Palette {
            bg: 0xfbf8f5,
            surface: 0xffffff,
            line: 0xf1e8e1,
            text: 0x503523,
            muted: 0x846951,
            blue: 0xd16a15,
            tint: 0xfff5e9,
            field: 0xfcfaf7,
            off: 0xd6c9bd,
            accent: [0xd16a15, 0x777f00, 0x1461c1, 0xc95180, 0x598517],
        }
    }
}
pub(super) unsafe fn block(dc: HDC, r: RECT, color: u32, border: u32, radius: i32) {
    let old = SelectObject(dc, GetStockObject(DC_BRUSH));
    let pen = SelectObject(dc, GetStockObject(DC_PEN));
    SetDCBrushColor(dc, color);
    SetDCPenColor(dc, border);
    RoundRect(dc, r.left, r.top, r.right, r.bottom, radius, radius);
    SelectObject(dc, old);
    SelectObject(dc, pen);
}
unsafe fn fill(dc: HDC, r: RECT, color: u32) {
    SetDCBrushColor(dc, color);
    FillRect(dc, &r, GetStockObject(DC_BRUSH));
}
unsafe fn bounds(h: HWND, x: i32, y: i32, w: i32, height: i32) -> RECT {
    let mut r = RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + height,
    };
    MapDialogRect(h, &mut r);
    r
}
pub unsafe fn background(h: HWND, dc: HDC, dark: bool) {
    let p = palette(dark);
    let mut client = zeroed();
    GetClientRect(h, &mut client);
    fill(dc, client, p.bg);
    let side = bounds(h, 0, 0, 112, 304);
    let header = bounds(h, 112, 0, 504, 36);
    fill(dc, side, p.surface);
    fill(dc, header, p.surface);
    fill(
        dc,
        RECT {
            left: side.right,
            right: side.right + 1,
            ..side
        },
        p.line,
    );
    fill(
        dc,
        RECT {
            top: header.bottom,
            bottom: header.bottom + 1,
            ..header
        },
        p.line,
    );
    let card = |x, y, w, height| {
        block(
            dc,
            bounds(h, x, y, w, height),
            p.surface,
            p.line,
            scale(h, 14),
        )
    };
    if IsDlgButtonChecked(h, 104) != 0 {
        card(124, 47, 480, 76);
        for y in [131, 187] {
            card(124, y, 234, 48);
            card(370, y, 234, 48);
        }
        card(124, 243, 480, 50);
    } else if GetWindowLongW(GetDlgItem(h, 76), GWL_STYLE) as u32 & WS_VISIBLE != 0 {
        card(124, 47, 480, 246);
    } else {
        card(124, 47, 480, 116);
        card(124, 174, 480, 119);
    }
}
fn is_edit(id: i32) -> bool {
    matches!(id, 13..=16 | 61 | 63 | 74 | 133)
}
fn is_hotkey(id: i32) -> bool {
    matches!(id, 11 | 48 | 98 | 120..=126 | 180..=188 | 190..=191)
}
fn is_combo(id: i32) -> bool {
    matches!(id, 68 | 71 | 94 | 131 | 171)
}
pub unsafe fn control_color(c: HWND, dc: HDC, dark: bool) -> isize {
    let p = palette(dark);
    let id = GetDlgCtrlID(c);
    let bg = if is_edit(id) { p.field } else { p.surface };
    SetBkColor(dc, bg);
    SetTextColor(
        dc,
        match id {
            158 => p.accent[2],
            140 | 99 => p.blue,
            38 | 49 | 51 | 69 | 142 | 150..=169 => p.muted,
            _ => p.text,
        },
    );
    SetDCBrushColor(dc, bg);
    GetStockObject(DC_BRUSH) as isize
}
unsafe fn caption(h: HWND) -> String {
    let mut buf = [0; 96];
    let len = GetWindowTextW(h, buf.as_mut_ptr(), 96);
    String::from_utf16_lossy(&buf[..len as usize])
}
pub unsafe fn shortcut(key: u32) -> String {
    if key & 255 == 0 {
        return "未设置".into();
    }
    let mut name = String::new();
    for (mask, label) in [(512, "Ctrl + "), (1024, "Alt + "), (256, "Shift + ")] {
        if key & mask != 0 {
            name.push_str(label)
        }
    }
    if key & 255 == VK_OEM_3 as u32 {
        name.push('·');
        return name;
    }
    let scan = MapVirtualKeyW(key & 255, MAPVK_VK_TO_VSC) << 16;
    let mut buf = [0; 64];
    let n = GetKeyNameTextW((scan | ((key & 2048) << 13)) as i32, buf.as_mut_ptr(), 64);
    name.push_str(&String::from_utf16_lossy(&buf[..n as usize]));
    name
}
const NAV: [&str; 7] = [
    "\u{e718}", "\u{e722}", "\u{e962}", "\u{e77f}", "\u{e7b3}", "\u{e950}", "\u{e713}",
];
pub unsafe fn draw(c: HWND, dc: HDC, cfg: &Settings, focus: bool) {
    let id = GetDlgCtrlID(c);
    let h = GetParent(c);
    let dark = dark(cfg.theme());
    let p = palette(dark);
    let mut r: RECT = zeroed();
    GetClientRect(c, &mut r);
    let mid = r.bottom / 2;
    let px = |n| scale(h, n);
    let saved = SaveDC(dc);
    SetBkMode(dc, TRANSPARENT as i32);
    let text = |s: &str,
                left: i32,
                right: i32,
                size: i32,
                weight: i32,
                color: u32,
                flags: u32,
                icon: bool| {
        let f = font(h, size, weight, icon);
        let old = SelectObject(dc, f);
        let mut area = RECT { left, right, ..r };
        SetTextColor(dc, color);
        DrawTextW(
            dc,
            wide(s).as_ptr(),
            -1,
            &mut area,
            DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS | flags,
        );
        SelectObject(dc, old);
        DeleteObject(f);
    };
    let icon = |s: &str, x: i32, color| text(s, px(x), px(x + 24), 17, 400, color, DT_CENTER, true);
    let checked = || SendMessageW(c, BM_GETCHECK, 0, 0) == BST_CHECKED as isize;
    let label = || caption(c);
    let active = IsWindowEnabled(c) != 0;
    fill(dc, r, p.surface);
    match id {
        40 => {
            let size = px(28);
            let img = LoadImageW(
                GetModuleHandleW(null()),
                1 as _,
                IMAGE_ICON,
                size,
                size,
                LR_SHARED,
            );
            DrawIconEx(
                dc,
                0,
                mid - size / 2,
                img,
                size,
                size,
                0,
                null_mut(),
                DI_NORMAL,
            );
            text("DeskBox", px(38), r.right, 21, 700, p.text, DT_LEFT, false);
        }
        39 => text("外观", 0, r.right, 13, 400, p.muted, DT_LEFT, false),
        43 => {
            let tab = (103..=109)
                .find(|&i| IsDlgButtonChecked(h, i) != 0)
                .unwrap_or(104);
            icon("\u{e713}", 0, p.muted);
            text("设置", px(32), px(78), 15, 400, p.muted, DT_LEFT, false);
            text("/", px(82), px(98), 15, 400, p.off, DT_LEFT, false);
            text(
                &caption(GetDlgItem(h, tab)),
                px(105),
                r.right,
                17,
                600,
                p.text,
                DT_LEFT,
                false,
            );
        }
        20..=22 => {
            let on = cfg.theme() == THEMES[(id - 20) as usize];
            if on {
                block(dc, r, p.tint, p.tint, px(12))
            }
            text(
                ["\u{e7f4}", "\u{e706}", "\u{e708}"][(id - 20) as usize],
                0,
                r.right,
                18,
                400,
                if on { p.blue } else { p.muted },
                DT_CENTER,
                true,
            );
        }
        103..=109 => {
            let on = checked();
            let color = if on { p.blue } else { p.text };
            if on {
                fill(dc, r, p.tint);
                fill(
                    dc,
                    RECT {
                        left: r.right - px(3),
                        ..r
                    },
                    p.blue,
                )
            }
            icon(
                NAV[(id - 103) as usize],
                18,
                if on { p.blue } else { p.muted },
            );
            text(
                &label(),
                px(54),
                r.right - px(6),
                15,
                if on { 600 } else { 400 },
                color,
                DT_LEFT,
                false,
            );
        }
        30..=32 | 34 | 110..=116 | 42 | 44 | 45 | 136..=138 | 220..=221 | 230..=236 => {
            let (glyph, index) = match id {
                220 => ("\u{e718}", 0),
                30 => ("\u{e722}", 0),
                235 => ("\u{e8cb}", 1),
                221 | 236 => ("\u{e8b9}", 3),
                231 => ("\u{e70f}", 2),
                233 => ("\u{e8a5}", 0),
                230 => ("\u{e790}", 4),
                31 => ("\u{e962}", 0),
                112 => ("\u{ed63}", 2),
                114 => ("\u{e77f}", 3),
                136 => ("\u{e72e}", 1),
                32 => ("\u{e7b3}", 4),
                44 => ("\u{e91b}", 1),
                45 => ("\u{e74d}", 3),
                42 => ("\u{e950}", 0),
                137 => ("\u{e946}", 0),
                138 => ("\u{e895}", 1),
                _ => ("", 0),
            };
            let switch = matches!(id,30..=32|34|110..=116);
            let x = (r.right - px(42)).max(0);
            if switch {
                let on = active && checked();
                let color = if on { 0xe57a1c } else { p.off };
                block(
                    dc,
                    RECT {
                        left: x,
                        top: mid - px(11),
                        right: r.right,
                        bottom: mid + px(11),
                    },
                    color,
                    color,
                    px(22),
                );
                let x = if on { r.right - px(12) } else { x + px(12) };
                block(
                    dc,
                    RECT {
                        left: x - px(8),
                        top: mid - px(8),
                        right: x + px(8),
                        bottom: mid + px(8),
                    },
                    0xffffff,
                    0xffffff,
                    px(16),
                );
            }
            // Capture modes have separate labels, leaving the hotkey field clickable.
            if !matches!(id, 110 | 111 | 113 | 115 | 116) {
                if id != 34 {
                    icon(glyph, 0, p.accent[index])
                }
                let source = if id >= 230 {
                    GetDlgItem(h, id - 120)
                } else {
                    c
                };
                text(
                    &caption(source),
                    if id == 34 { 0 } else { px(32) },
                    if switch { x - px(5) } else { r.right },
                    if id == 137 { 19 } else { 16 },
                    600,
                    if active { p.text } else { p.muted },
                    DT_LEFT,
                    false,
                );
            }
        }
        _ if is_edit(id) || is_combo(id) => {
            let right = r.right - px(if is_combo(id) { 26 } else { 8 });
            block(dc, r, p.field, p.line, px(10));
            text(
                &label(),
                px(10),
                right,
                14,
                400,
                if active { p.text } else { p.muted },
                DT_LEFT,
                false,
            );
            if is_combo(id) {
                text(
                    "\u{e70d}",
                    right,
                    r.right - px(4),
                    12,
                    400,
                    p.muted,
                    DT_CENTER,
                    true,
                );
            }
        }
        _ if is_hotkey(id) => {
            block(dc, r, p.field, p.line, px(11));
            let s = shortcut(SendMessageW(c, HKM_GETHOTKEY, 0, 0) as u32);
            text(
                &s,
                px(8),
                r.right - px(8),
                14,
                400,
                if !active || s == "未设置" {
                    p.muted
                } else {
                    p.text
                },
                DT_CENTER,
                false,
            );
        }
        _ => {
            let primary = id == IDOK;
            let on = matches!(id,33|35..=37|46..=47|80..=93) && checked();
            let (bg, edge, ink) = if primary {
                (0xd66816, 0xd66816, 0xffffff)
            } else if on {
                (p.tint, p.blue, p.blue)
            } else {
                (p.surface, p.off, p.text)
            };
            block(dc, r, bg, edge, px(11));
            if primary {
                icon("\u{e74e}", 12, ink)
            }
            text(
                &label(),
                if primary { px(20) } else { 0 },
                r.right,
                14,
                if primary { 600 } else { 400 },
                ink,
                DT_CENTER,
                false,
            );
        }
    }
    if focus && SendMessageW(c, WM_QUERYUISTATE, 0, 0) & UISF_HIDEFOCUS as isize == 0 {
        InflateRect(&mut r, -3, -3);
        DrawFocusRect(dc, &r);
    }
    RestoreDC(dc, saved);
}
// Keep native dialog button semantics, keyboard navigation and accessibility.
pub unsafe fn decorate(c: HWND) {
    let id = GetDlgCtrlID(c);
    if is_edit(id) || is_hotkey(id) {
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
    } else if is_combo(id) {
        SendMessageW(c, CB_SETITEMHEIGHT, usize::MAX, scale(c, 29) as isize);
    } else if !matches!(id, 1 | 2 | 18 | 30..=37 | 42 | 44..=47 | 50 | 76 | 79..=93 | 103..=116 | 136..=138 | 143..=145 | 220..=221 | 230..=236)
    {
        return;
    }
    SetWindowSubclass(c, Some(paint_control), 1, 0);
}
unsafe extern "system" fn paint_control(
    c: HWND,
    msg: u32,
    w: usize,
    l: isize,
    _: usize,
    _: usize,
) -> isize {
    let id = GetDlgCtrlID(c);
    if matches!(msg, WM_PAINT | WM_PRINTCLIENT | WM_PRINT)
        && !((is_edit(id) || is_hotkey(id)) && GetFocus() == c)
    {
        let cfg = GetWindowLongPtrW(GetParent(c), GWLP_USERDATA) as *const Settings;
        if !cfg.is_null() {
            let mut ps = zeroed();
            let dc = if msg == WM_PAINT {
                BeginPaint(c, &mut ps)
            } else {
                w as HDC
            };
            draw(c, dc, &*cfg, GetFocus() == c);
            if msg == WM_PAINT {
                EndPaint(c, &ps);
            }
            return 0;
        }
    }
    let result = DefSubclassProc(c, msg, w, l);
    if matches!(
        msg,
        BM_SETCHECK
            | BM_SETSTATE
            | WM_SETFOCUS
            | WM_KILLFOCUS
            | WM_ENABLE
            | WM_THEMECHANGED
            | WM_LBUTTONUP
            | WM_KEYUP
            | HKM_SETHOTKEY
            | WM_SETTEXT
            | CB_SETCURSEL
            | CB_SHOWDROPDOWN
    ) {
        InvalidateRect(c, null(), 0);
    }
    result
}
