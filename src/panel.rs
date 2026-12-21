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
