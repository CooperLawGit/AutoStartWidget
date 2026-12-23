use super::*;
use windows_sys::Win32::System::{ProcessStatus::*, Threading::*};
pub fn usage() -> Option<u32> {
    stats().map(|v| v.0)
}
fn stats() -> Option<(u32, u64)> {
    use windows_sys::Win32::System::SystemInformation::*;
    unsafe {
        let mut s: MEMORYSTATUSEX = zeroed();
        s.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        (GlobalMemoryStatusEx(&mut s) != 0).then_some((s.dwMemoryLoad, s.ullAvailPhys))
    }
}
pub unsafe fn foreground() -> u32 {
    let mut id = 0;
    GetWindowThreadProcessId(GetForegroundWindow(), &mut id);
    id
}
pub unsafe fn clean(front: u32) -> String {
    let me = GetCurrentProcessId();
    let mut session = 0;
    if ProcessIdToSessionId(me, &mut session) == 0 {
        return "会话不可用".into();
    }

    let mut ids = vec![0; 1024];
    let mut bytes = 0;
    loop {
        let capacity = (ids.len() * 4) as u32;
        if K32EnumProcesses(ids.as_mut_ptr(), capacity, &mut bytes) == 0 {
            return "读取失败".into();
        }
        if bytes < capacity {
            break;
        }
        ids.resize(ids.len() * 2, 0);
    }
    let before = stats().map(|s| s.1);
    let mut count = 0;

    let mut attempted = false;
    for &id in &ids[..bytes as usize / 4] {
        let mut sid = 0;
        if id == 0
            || id == me
            || id == front
            || ProcessIdToSessionId(id, &mut sid) == 0
            || sid != session
            || id == foreground()
        {
            continue;
        }
        attempted = true;
        let process = OpenProcess(PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        if process.is_null() {
            continue;
        }
        count += u32::from(K32EmptyWorkingSet(process) != 0);
        CloseHandle(process);
    }
    if count > 0 {
        summary(count, before, stats().map(|s| s.1))
    } else if attempted {
        "清理失败".into()
    } else {
        "无需清理".into()
    }
}
fn summary(count: u32, before: Option<u64>, after: Option<u64>) -> String {
    let mb = before
        .zip(after)
        .map_or(0, |(a, b)| b.saturating_sub(a) >> 20);
    if mb > 0 {
        format!("内存已清理 · {count} 项 · 可用 +{mb} MB")
    } else {
        format!("内存已清理 · {count} 项")
    }
}

#[derive(Default)]
struct CtrlTap {
    down: Option<(u32, u32)>,
    last: Option<u32>,
}
impl CtrlTap {
    fn event(&mut self, key: u32, down: bool, t: u32) -> bool {
        if key == 0 {
            *self = Self::default();
            return false;
        }
        if down {
            if let Some((k, _)) = self.down {
                if k != key {
                    *self = Self::default();
                }
            } else {
                self.down = Some((key, t));
            }
            return false;
        }
        if !self
            .down
            .take()
            .is_some_and(|(k, start)| k == key && t.wrapping_sub(start) <= 350)
        {
            self.last = None;
            return false;
        }
        if self
            .last
            .take()
            .is_some_and(|last| t.wrapping_sub(last) <= 400)
        {
            return true;
        }
        self.last = Some(t);
        false
    }
}
thread_local! {
 static TAP:RefCell<CtrlTap>=RefCell::default();
 static OWNER:std::cell::Cell<HWND>=const{std::cell::Cell::new(null_mut())};
}
pub fn cancel_tap() {
    TAP.replace(CtrlTap::default());
}
unsafe extern "system" fn keyboard(code: i32, w: usize, l: isize) -> isize {
    if code == HC_ACTION as i32 {
        let k = &*(l as *const KBDLLHOOKSTRUCT);
        let key = if !matches!(k.vkCode, 162 | 163)
            || k.flags & LLKHF_INJECTED != 0
            || [VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN]
                .iter()
                .any(|v| GetAsyncKeyState(*v as i32) < 0)
        {
            0
        } else {
            k.vkCode
        };
        if TAP.with_borrow_mut(|tap| tap.event(key, k.flags & LLKHF_UP == 0, k.time)) {
            PostMessageW(OWNER.get(), taskbar::CLEAN, 0, 0);
        }
    }
    CallNextHookEx(null_mut(), code, w, l)
}
pub unsafe fn shortcut(owner: HWND, on: bool) {
    thread_local! {static HOOK:std::cell::Cell<HHOOK>=const{std::cell::Cell::new(null_mut())};}
    if on == !HOOK.get().is_null() {
        return;
    }
    cancel_tap();
    OWNER.set(owner);
    if on {
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), GetModuleHandleW(null()), 0);
        if hook.is_null() {
            warn("无法启用双击 Ctrl，请使用托盘菜单清理。");
        }
        HOOK.set(hook);
    } else {
        UnhookWindowsHookEx(HOOK.replace(null_mut()));
    }
}
