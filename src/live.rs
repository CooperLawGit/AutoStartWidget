use super::*;
use windows_sys::Win32::Graphics::Dwm::*;
pub struct Live {
    pub h: HWND,
    id: isize,
    source: HWND,
    video: Option<video::Video>,
    presenting: bool,
    src: RECT,
    zoom: i32,
    alpha: u8,
    drag: Option<Point>,
}
impl Live {
    pub unsafe fn new(Area(x, y, w, h): Area) -> Option<Self> {
        let source = GetAncestor(
            WindowFromPoint(POINT {
                x: x + w / 2,
                y: y + h / 2,
            }),
            GA_ROOT,
        );
        if source.is_null() || source == GetDesktopWindow() || source == GetShellWindow() {
            return None;
        }
        let Area(l, t, _, _) = rect(source);
        let mut s = Self {
            h: popup(Area(x, y, w, h), true, WS_EX_LAYERED)?,
            id: 0,
            source,
            video: None,
            presenting: false,
            src: RECT {
                left: x - l,
                top: y - t,
                right: x - l + w,
                bottom: y - t + h,
            },
            zoom: 100,
            alpha: 255,
            drag: None,
        };
        SetLayeredWindowAttributes(s.h, 0, 255, LWA_ALPHA);
        if DwmRegisterThumbnail(s.h, source, &mut s.id) < 0 {
            return None;
        }
        let mut size = zeroed();
        if DwmQueryThumbnailSourceSize(s.id, &mut size) < 0 {
            return None;
        }
        s.src.left = s.src.left.max(0);
        s.src.top = s.src.top.max(0);
        s.src.right = s.src.right.min(size.cx);
        s.src.bottom = s.src.bottom.min(size.cy);
        if s.src.left >= s.src.right || s.src.top >= s.src.bottom || !s.update() {
            return None;
        }
        ShowWindow(s.h, SW_SHOW);
        Some(s)
    }
    unsafe fn update(&self) -> bool {
        let (w, h) = Area(
            0,
            0,
            self.src.right - self.src.left,
            self.src.bottom - self.src.top,
        )
        .scaled(self.zoom);
        SetWindowPos(
            self.h,
            null_mut(),
            0,
            0,
            w,
            h,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        let mut p: DWM_THUMBNAIL_PROPERTIES = zeroed();
        p.dwFlags = DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_VISIBLE;
        p.rcDestination = RECT {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        };
        p.rcSource = self.src;
        p.fVisible = (!self.presenting) as i32;
        DwmUpdateThumbnailProperties(self.id, &p) >= 0
    }
    unsafe fn stop_video(&mut self) {
        KillTimer(self.h, 17);
        self.video = None;
        self.presenting = false;
        self.update();
    }
    unsafe fn toggle_video(&mut self) {
        if self.video.is_some() {
            self.stop_video();
            return;
        }
        if IsIconic(self.source) != 0 || IsWindow(self.source) == 0 {
            return warn("请先还原源窗口并保持视频标签打开。");
        }
        match video::Video::start(self.source, self.h, self.src) {
            Ok(v) if SetTimer(self.h, 17, 33, None) != 0 => self.video = Some(v),
            _ => warn(
                "无法开启增强捕获，已保留普通贴片。请在可见窗口内重新框选，或使用浏览器画中画。",
            ),
        }
    }
    pub unsafe fn pass(&self, on: bool) {
        let style = GetWindowLongW(self.h, GWL_EXSTYLE) as u32;
        SetWindowLongW(
            self.h,
            GWL_EXSTYLE,
            if on {
                style | WS_EX_TRANSPARENT
            } else {
                style & !WS_EX_TRANSPARENT
            } as i32,
        );
    }
    pub unsafe fn input(&mut self, m: u32, w: usize, p: Point) -> bool {
        match m {
            WM_TIMER if w == 17 => {
                if IsWindow(self.source) == 0 {
                    return true;
                }
                if IsIconic(self.source) == 0 {
                    if let Some(v) = &self.video {
                        match v.present() {
                            Ok(true) if !self.presenting => {
                                self.presenting = true;
                                self.update();
                            }
                            Err(_) => {
                                self.stop_video();
                                warn("增强捕获已中断，已恢复普通贴片。");
                            }
                            _ => (),
                        }
                    }
                }
            }
            WM_KEYDOWN if w == VK_G as usize && GetKeyState(VK_CONTROL as i32) < 0 => {
                self.toggle_video()
            }
            WM_MOUSEWHEEL => {
                let d = ((w >> 16) as i16).signum() as i32;
                if w & 4 != 0 {
                    self.alpha = (self.alpha as i32 + d * 20).clamp(45, 255) as u8;
                    SetLayeredWindowAttributes(self.h, 0, self.alpha, LWA_ALPHA);
                } else {
                    self.zoom = (self.zoom + 10 * d).clamp(10, 500);
                    if !self.update() {
                        warn("源窗口不可用。");
                        return true;
                    }
                }
            }
            WM_KEYDOWN if w == VK_P as usize && GetKeyState(VK_CONTROL as i32) < 0 => {
                self.pass(true)
            }
            WM_RBUTTONUP => {
                let menu = CreatePopupMenu();
                item(
                    menu,
                    3,
                    "增强捕获（窗口被遮挡）\tCtrl+G",
                    self.video.is_some(),
                );
                item(menu, 4, "最小化或切换标签时怎么办？", false);
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
                item(menu, 1, "鼠标穿透（托盘恢复）\tCtrl+P", false);
                item(menu, 2, "关闭动态贴片\tEsc", false);
                let result = TrackPopupMenu(menu, TPM_RETURNCMD, p.0, p.1, 0, self.h, null());
                DestroyMenu(menu);
                if result == 1 {
                    self.pass(true)
                } else if result == 3 {
                    self.toggle_video()
                } else if result == 4 {
                    MessageBoxW(self.h,w!("窗口被遮挡时，可开启增强捕获。Windows 可能为源窗口显示捕获边框。\n\n最小化或切换标签前，请在视频播放器中开启浏览器自带的「画中画」。切换标签后，贴片会显示新标签的同一区域。受保护视频可能无法捕获。"),w!("动态贴片"),MB_OK | MB_ICONINFORMATION);
                }
                return result == 2;
            }
            _ => drag_window(self.h, &mut self.drag, m, w, p),
        }
        false
    }
}
impl Drop for Live {
    fn drop(&mut self) {
        unsafe {
            if self.video.is_some() {
                KillTimer(self.h, 17);
                self.video = None;
            }
            if self.id != 0 {
                DwmUnregisterThumbnail(self.id);
            }
            DestroyWindow(self.h);
        }
    }
}
