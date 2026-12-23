use super::*;

pub unsafe fn action(h: HWND, id: usize) {
    let url = match id {
        143 => "https://github.com/CooperLawGit/DeskBox/releases/latest",
        144 if cfg!(target_arch = "x86") => {
            "https://github.com/CooperLawGit/DeskBox/releases/latest/download/DeskBox-x32.exe"
        }
        144 => "https://github.com/CooperLawGit/DeskBox/releases/latest/download/DeskBox-x64.exe",
        145 => "https://github.com/CooperLawGit/DeskBox/releases",
        _ => return,
    };
    if ShellExecuteW(
        h,
        w!("open"),
        wide(url).as_ptr(),
        null(),
        null(),
        SW_SHOWNORMAL,
    ) as isize
        <= 32
    {
        warn("无法打开浏览器，请检查默认浏览器设置。")
    }
}
