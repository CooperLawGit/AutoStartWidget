use super::*;
pub unsafe fn rect(h: HWND) -> Area {
    let mut r = zeroed();
    GetWindowRect(h, &mut r);
    Area(r.left, r.top, r.right - r.left, r.bottom - r.top)
}
pub unsafe fn drag_window(h: HWND, offset: &mut Option<Point>, m: u32, w: usize, p: Point) {
    match m {
        WM_LBUTTONDOWN => {
            let a = rect(h);
            *offset = Some((p.0 - a.0, p.1 - a.1));
            SetCapture(h);
        }
        WM_MOUSEMOVE if w & 1 != 0 && GetCapture() == h => {
            if let Some((x, y)) = *offset {
                SetWindowPos(
                    h,
                    null_mut(),
                    p.0 - x,
                    p.1 - y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER,
                );
            }
        }
        WM_LBUTTONUP | WM_CANCELMODE | WM_CAPTURECHANGED => {
            *offset = None;
            if GetCapture() == h {
                ReleaseCapture();
            }
        }
        _ => (),
    }
}
pub unsafe fn desktop() -> Area {
    Area(
        GetSystemMetrics(SM_XVIRTUALSCREEN),
        GetSystemMetrics(SM_YVIRTUALSCREEN),
        GetSystemMetrics(SM_CXVIRTUALSCREEN),
        GetSystemMetrics(SM_CYVIRTUALSCREEN),
    )
}
pub unsafe fn cursor() -> Point {
    let mut p = zeroed();
    GetCursorPos(&mut p);
    (p.x, p.y)
}
pub unsafe fn popup(Area(x, y, w, h): Area, top: bool, flags: u32) -> Option<HWND> {
    let win = CreateWindowExW(
        WS_EX_TOOLWINDOW | flags | if top { WS_EX_TOPMOST } else { 0 },
        NAME,
        NAME,
        WS_POPUP,
        x,
        y,
        w,
        h,
        null_mut(),
        null_mut(),
        GetModuleHandleW(null()),
        null(),
    );
    (!win.is_null()).then_some(win)
}
pub unsafe fn outline(dc: HDC, Area(x, y, w, h): Area, color: u32) {
    let brush = GetStockObject(DC_BRUSH);
    SetDCBrushColor(dc, color);
    FrameRect(
        dc,
        &RECT {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        },
        brush,
    );
}
pub unsafe fn label(dc: HDC, x: i32, y: i32, s: &str) {
    SetTextColor(dc, 0xffffff);
    SetBkColor(dc, 0x292423);
    let txt = wide(s);
    TextOutW(dc, x, y, txt.as_ptr(), (txt.len() - 1) as i32);
}
// Each PNG is prefixed with its little-endian u16 length. The app icon closes the turn.
thread_local! {static FRAMES: std::cell::Cell<&'static [u8]> = const { std::cell::Cell::new(&[]) };}
unsafe fn cube_frame() -> HICON {
    let [lo, hi, rest @ ..] = FRAMES.get() else {
        return null_mut();
    };
    let size = u16::from_le_bytes([*lo, *hi]);
    let Some((png, remaining)) = rest.split_at_checked(size as usize) else {
        return null_mut();
    };
    FRAMES.set(remaining);
    CreateIconFromResourceEx(
        png.as_ptr(),
        size.into(),
        1,
        0x30000,
        GetSystemMetrics(SM_CXSMICON),
        GetSystemMetrics(SM_CYSMICON),
        0,
    )
}
pub unsafe fn app_icon() -> HICON {
    LoadImageW(
        GetModuleHandleW(null()),
        1 as _,
        IMAGE_ICON,
        GetSystemMetrics(SM_CXSMICON),
        GetSystemMetrics(SM_CYSMICON),
        LR_SHARED,
    )
}
pub unsafe fn spin(h: HWND) {
    FRAMES.set(include_bytes!("../assets/spin.bin"));
    SetTimer(h, 8, 60, Some(rotate));
}
pub unsafe fn spin_if_enabled(h: HWND) {
    let mut enabled = 0i32;
    if SystemParametersInfoW(
        SPI_GETCLIENTAREAANIMATION,
        0,
        (&mut enabled as *mut i32).cast(),
        0,
    ) != 0
        && enabled != 0
    {
        spin(h);
    }
}
unsafe extern "system" fn rotate(h: HWND, _: u32, id: usize, _: u32) {
    let icon = cube_frame();
    if icon.is_null() {
        KillTimer(h, id);
        notify_icon(h, NIM_MODIFY, app_icon());
    } else {
        notify_icon(h, NIM_MODIFY, icon);
        DestroyIcon(icon);
    }
}
pub unsafe fn tray(h: HWND, cmd: u32) -> bool {
    if cmd == NIM_DELETE {
        KillTimer(h, 8);
    }
    let ok = notify_icon(h, cmd, app_icon());
    if ok && cmd == NIM_ADD {
        spin_if_enabled(h);
    }
    ok
}
unsafe fn notify_icon(h: HWND, cmd: u32, icon: HICON) -> bool {
    let mut data: NOTIFYICONDATAW = zeroed();
    data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = h;
    data.uID = 1;
    data.uFlags = NIF_ICON;
    data.hIcon = icon;
    if cmd == NIM_ADD {
        data.uFlags |= NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = WM_APP;
        let tip = wide("DeskBox · 桌面百宝箱");
        let mut buffer = [0u16; 128];
        buffer[..tip.len()].copy_from_slice(&tip);
        data.szTip = buffer;
    }
    Shell_NotifyIconW(cmd, &data) != 0
}
pub unsafe fn item(m: HMENU, id: u32, text: &str, checked: bool) {
    AppendMenuW(
        m,
        if checked { MF_CHECKED } else { 0 },
        id as usize,
        wide(text).as_ptr(),
    );
}
pub unsafe fn menu(h: HWND, cfg: &Settings, pin: bool, bin: &[Pin], paused: bool) -> u32 {
    let m = CreatePopupMenu();
    if pin {
        for (id, name) in [
            (30, "关闭\tEsc"),
            (31, "复制\tCtrl+C"),
            (32, "剪切\tCtrl+X"),
            (33, "另存为…\tCtrl+S"),
            (34, "还原缩放\tCtrl+0"),
            (35, "旋转 90°\tCtrl+R"),
            (36, "水平翻转\tCtrl+H"),
            (37, "垂直翻转\tCtrl+J"),
        ] {
            item(m, id, name, false)
        }
        if cfg.tool(OCR) {
            item(m, 48, "提取文字\tCtrl+O", false)
        }
        if cfg.tool(EDIT) {
            item(m, 49, "标注…\tCtrl+E", false)
        }
    } else {
        item(
            m,
            13,
            if cfg.0["Cleanup"]["DoubleCtrl"] == true {
                "清理内存\t双击 Ctrl"
            } else {
                "清理内存"
            },
            false,
        );
        AppendMenuW(m, MF_SEPARATOR, 0, null());
        for (i, name) in ["截图工具", "鼠标框选", "护眼助手"].iter().enumerate() {
            item(m, 1 + i as u32, name, cfg.enabled(i))
        }
        AppendMenuW(m, MF_SEPARATOR, 0, null());
        if cfg.enabled(0) {
            item(m, 5, "截图", false)
        }
        if cfg.enabled(2) {
            item(m, 6, "立即护眼", false)
        }

        for i in STANDALONE {
            if cfg.tool(i) {
                item(m, 40 + i as u32, TOOLS[i].1, false)
            }
        }
        if cfg.tool(HISTORY) {
            item(
                m,
                50,
                if paused {
                    "恢复剪贴板记录"
                } else {
                    "暂停剪贴板记录"
                },
                false,
            )
        }
        if cfg.tool(LIVE) {
            item(m, 47, "取消动态贴片穿透", false)
        }
        item(m, 9, "开机自启", startup());
    }
    if !bin.is_empty() {
        if !pin {
            item(m, 99 + bin.len() as u32, "恢复最近关闭", false);
        }
        let sub = CreatePopupMenu();
        for (i, p) in bin.iter().enumerate().rev() {
            item(
                sub,
                100 + i as u32,
                &format!("{} · {} × {}", i + 1, p.bmp.w, p.bmp.h),
                false,
            )
        }
        item(sub, 10, "清空回收站", false);
        AppendMenuW(m, MF_POPUP, sub as usize, w!("回收站"));
    }
    item(m, 11, "设置…", false);
    if !pin {
        item(m, 12, "退出", false)
    }
    let (x, y) = cursor();
    SetForegroundWindow(h);
    let id = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, x, y, 0, h, null());
    DestroyMenu(m);
    PostMessageW(h, WM_NULL, 0, 0);
    id as u32
}
