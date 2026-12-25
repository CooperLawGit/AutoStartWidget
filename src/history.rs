use super::*;
use windows_sys::Win32::System::{DataExchange::*, Memory::*};
#[derive(PartialEq)]
enum Clip {
    Text(String),
    Image(i32, Vec<u32>),
}
impl Clip {
    fn bytes(&self) -> usize {
        match self {
            Self::Text(s) => s.len(),
            Self::Image(_, p) => p.len() * 4,
        }
    }
    fn title(&self) -> String {
        match self {
            Self::Text(s) => s
                .chars()
                .take(140)
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect(),
            Self::Image(w, p) => format!("图片  {} × {}", w, p.len() / *w as usize),
        }
    }
    unsafe fn copy(&self, h: HWND) -> bool {
        match self {
            Self::Text(s) => bitmap::text(h, s),
            Self::Image(w, p) => Bitmap::from_pixels(*w, p).is_some_and(|b| b.copy(h)),
        }
    }
}
#[derive(Default)]
pub struct History {
    items: Vec<(bool, Clip)>,
    selected: usize,
}
impl History {
    pub fn trim(&mut self, c: &Settings) {
        self.items.retain(|(_, v)| {
            c.0["History"][if matches!(v, Clip::Text(_)) {
                "Text"
            } else {
                "Image"
            }] != false
        });
        let mut size: usize = self.items.iter().map(|(_, v)| v.bytes()).sum();
        while self.items.len() > c.limit() || size > 32 * 1024 * 1024 {
            size -= self.items.pop().unwrap().1.bytes()
        }
    }
    fn push(&mut self, c: &Settings, v: Clip) {
        if let Some(i) = self.items.iter().position(|(_, a)| a == &v) {
            if self.items[i].0 {
                return;
            }
            self.items.remove(i);
        }
        let i = self.items.partition_point(|a| a.0);
        self.items.insert(i, (false, v));
        self.trim(c)
    }
    pub unsafe fn update(&mut self, c: &Settings, h: HWND) {
        if OpenClipboard(h) == 0 {
            return;
        }
        let v = read(c);
        CloseClipboard();
        if let Some(v) = v {
            self.push(c, v)
        }
    }
    unsafe fn refresh(&self, h: HWND) {
        let mut buf = [0; 256];
        let n = GetDlgItemTextW(h, 10, buf.as_mut_ptr(), 256);
        let q = String::from_utf16_lossy(&buf[..n as usize]).to_lowercase();
        SendDlgItemMessageW(h, 11, LB_RESETCONTENT, 0, 0);
        for (i, (fixed, v)) in self.items.iter().enumerate() {
            let mut s = v.title();
            if !q.is_empty()
                && !match v {
                    Clip::Text(t) => t.to_lowercase().contains(&q),
                    _ => s.contains(&q),
                }
            {
                continue;
            }
            if *fixed {
                s.insert_str(0, "★ ")
            }
            let row = SendDlgItemMessageW(h, 11, LB_ADDSTRING, 0, wide(&s).as_ptr() as isize);
            if row >= 0 {
                SendDlgItemMessageW(h, 11, LB_SETITEMDATA, row as usize, i as isize);
            }
        }
        SendDlgItemMessageW(h, 11, LB_SETCURSEL, 0, 0);
    }
    pub unsafe fn show(&mut self, h: HWND, target: HWND) -> Option<Pin> {
        let id = DialogBoxParamW(
            GetModuleHandleW(null()),
            4 as _,
            h,
            Some(dialog),
            self as *mut _ as isize,
        );
        if !matches!(id, 1 | 14 | 15) {
            return None;
        }
        let v = &self.items[self.selected].1;
        if id == 14 {
            if let Clip::Image(w, p) = v {
                let (x, y) = cursor();
                return Bitmap::from_pixels(*w, p).and_then(|b| Pin::new(b, x, y));
            }
        } else if !v.copy(h) {
            warn("复制失败，剪贴板可能正在使用。")
        } else if id == 1 {
            if [VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN]
                .iter()
                .any(|&k| GetAsyncKeyState(k as i32) < 0)
                || target.is_null()
                || SetForegroundWindow(target) == 0
                || GetForegroundWindow() != target
            {
                warn("已复制，无法恢复原窗口，请手动粘贴。");
                return None;
            }
            let mut keys: [INPUT; 4] = zeroed();
            for (i, k) in [VK_CONTROL, VK_V, VK_V, VK_CONTROL].iter().enumerate() {
                keys[i].r#type = INPUT_KEYBOARD;
                keys[i].Anonymous.ki.wVk = *k;
                if i >= 2 {
                    keys[i].Anonymous.ki.dwFlags = KEYEVENTF_KEYUP;
                }
            }
            if SendInput(4, keys.as_ptr(), size_of::<INPUT>() as i32) != 4 {
                warn("已复制，请手动粘贴。")
            }
        }
        None
    }
}
unsafe fn read(c: &Settings) -> Option<Clip> {
    for (name, exclude) in [
        ("ExcludeClipboardContentFromMonitorProcessing", true),
        ("CanIncludeInClipboardHistory", false),
    ] {
        let fmt = RegisterClipboardFormatW(wide(name).as_ptr());
        if IsClipboardFormatAvailable(fmt) != 0 {
            if exclude {
                return None;
            }
            let b = GetClipboardData(fmt);
            if GlobalSize(b) < 4 {
                return None;
            }
            let p = GlobalLock(b).cast::<u32>();
            if p.is_null() {
                return None;
            }
            let allow = *p == 1;
            GlobalUnlock(b);
            if !allow {
                return None;
            }
        }
    }
    if c.0["History"]["Text"] != false && IsClipboardFormatAvailable(13) != 0 {
        let b = GetClipboardData(13);
        let len = GlobalSize(b) / 2;
        if !(2..=524288).contains(&len) {
            return None;
        }
        let p = GlobalLock(b).cast::<u16>();
        if p.is_null() {
            return None;
        }
        let raw = std::slice::from_raw_parts(p, len);
        let text = raw
            .iter()
            .position(|&v| v == 0)
            .filter(|&n| n > 0)
            .and_then(|n| String::from_utf16(&raw[..n]).ok());
        GlobalUnlock(b);
        return text.map(Clip::Text);
    }
    if c.0["History"]["Image"] != false && IsClipboardFormatAvailable(2) != 0 {
        let b = Bitmap::clipboard_image(GetClipboardData(2))?;
        return Some(Clip::Image(b.w, b.pixels()?));
    }
    None
}
unsafe extern "system" fn dialog(h: HWND, m: u32, w: usize, l: isize) -> isize {
    if m == WM_INITDIALOG {
        SetWindowLongPtrW(h, GWLP_USERDATA, l as _);
        (*(l as *const History)).refresh(h);
        SetForegroundWindow(h);
        return 1;
    }
    if m != WM_COMMAND {
        return 0;
    }
    let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut History;
    if p.is_null() {
        return 0;
    }
    let state = &mut *p;
    let id = (w & 65535) as i32;
    if id == IDCANCEL {
        EndDialog(h, 0);
        return 1;
    }
    if id == 10 && w >> 16 == EN_CHANGE as usize {
        state.refresh(h);
        return 1;
    }
    if id == 13 {
        if MessageBoxW(
            h,
            w!("确定清空全部剪贴板历史，包括固定项？"),
            w!("DeskBox"),
            MB_YESNO | MB_DEFBUTTON2,
        ) != IDYES
        {
            return 1;
        }
        state.items.clear();
        state.refresh(h);
        return 1;
    }
    let row = SendDlgItemMessageW(h, 11, LB_GETCURSEL, 0, 0);
    if row < 0 {
        return 0;
    }
    let i = SendDlgItemMessageW(h, 11, LB_GETITEMDATA, row as usize, 0) as usize;
    if i >= state.items.len() {
        return 0;
    }
    state.selected = i;
    match id {
        12 => {
            state.items[i].0 = !state.items[i].0;
            state.items.sort_by_key(|a| !a.0);
            state.refresh(h);
        }
        11 if w >> 16 == LBN_DBLCLK as usize => {
            EndDialog(h, 1);
        }
        14 if matches!(state.items[i].1, Clip::Text(_)) => warn("请选择图片。"),
        1 | 14 | 15 => {
            EndDialog(h, id as isize);
        }
        _ => return 0,
    }
    1
}
