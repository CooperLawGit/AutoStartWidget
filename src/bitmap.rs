use super::*;
use windows_sys::core::GUID;
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::Memory::*;

// Windows synthesizes CF_BITMAP from CF_DIB. Use opaque BGR rows to avoid
// consumers treating the unused high byte of a screen bitmap as zero alpha.
const CF_DIB: u32 = 8;
unsafe fn publish(owner: HWND, format: u32, block: HGLOBAL) -> bool {
    for attempt in 0..8 {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(12));
        }
        if OpenClipboard(owner) != 0 {
            let transferred = EmptyClipboard() != 0 && !SetClipboardData(format, block).is_null();
            CloseClipboard();
            return transferred;
        }
    }
    false
}

pub unsafe fn text(owner: HWND, s: &str) -> bool {
    let data = wide(s);
    let block = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2);
    if block.is_null() {
        return false;
    }
    let dst = GlobalLock(block).cast::<u16>();
    if !dst.is_null() {
        std::ptr::copy_nonoverlapping(data.as_ptr(), dst, data.len());
        GlobalUnlock(block);
        if publish(owner, 13, block) {
            return true;
        }
    }
    GlobalFree(block);
    false
}
fn graphics_ready() -> bool {
    thread_local! {static RUNTIME:Option<GraphicsRuntime>=unsafe{GraphicsRuntime::start()};}
    RUNTIME.with(Option::is_some)
}

pub struct Image(pub *mut GpImage);
impl Drop for Image {
    fn drop(&mut self) {
        unsafe {
            GdipDisposeImage(self.0);
        }
    }
}
impl Image {
    pub unsafe fn load(path: &str) -> Option<Self> {
        if !graphics_ready() {
            return None;
        }
        let mut p = null_mut();
        (GdipLoadImageFromFile(wide(path).as_ptr(), &mut p) == 0).then(|| Self(p))
    }
    pub unsafe fn draw(&self, dc: HDC, Area(x, y, w, h): Area) {
        let mut g = null_mut();
        if GdipCreateFromHDC(dc, &mut g) == 0 {
            GdipDrawImageRectI(g, self.0, x, y, w, h);
            GdipDeleteGraphics(g);
        }
    }
}

// Keep the original pixels selected into one memory DC for repaint and exact crops.
pub struct Bitmap {
    pub dc: HDC,
    handle: HBITMAP,
    old: HGDIOBJ,
    pub w: i32,
    pub h: i32,
}
impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.handle);
            DeleteDC(self.dc);
        }
    }
}
impl Bitmap {
    pub unsafe fn pixels(&self) -> Option<Vec<u32>> {
        let mut pixels = vec![
            0;
            (self.w as usize)
                .checked_mul(self.h as usize)
                .filter(|&n| n <= 32_000_000)?
        ];
        let mut info = Self::info(self.w, self.h);
        SelectObject(self.dc, self.old);
        let lines = GetDIBits(
            self.dc,
            self.handle,
            0,
            self.h as u32,
            pixels.as_mut_ptr().cast(),
            &mut info,
            DIB_RGB_COLORS,
        );
        SelectObject(self.dc, self.handle);
        (lines == self.h).then_some(pixels)
    }
    pub fn info(w: i32, h: i32) -> BITMAPINFO {
        let mut info: BITMAPINFO = unsafe { zeroed() };
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as _;
        info.bmiHeader.biWidth = w;
        info.bmiHeader.biHeight = -h;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info
    }
    pub unsafe fn from_pixels(w: i32, p: &[u32]) -> Option<Self> {
        if w <= 0 || p.is_empty() || !p.len().is_multiple_of(w as usize) || p.len() > 32_000_000 {
            return None;
        }
        let h = (p.len() / w as usize) as i32;
        let mut ptr = null_mut();
        let handle = CreateDIBSection(
            null_mut(),
            &Self::info(w, h),
            DIB_RGB_COLORS,
            &mut ptr,
            null_mut(),
            0,
        );
        let bmp = Self::attach(null_mut(), handle, w, h)?;
        std::ptr::copy_nonoverlapping(p.as_ptr(), ptr.cast(), p.len());
        Some(bmp)
    }
    pub unsafe fn clipboard_image(handle: HBITMAP) -> Option<Self> {
        let mut b: BITMAP = zeroed();
        if handle.is_null()
            || GetObjectW(
                handle,
                size_of::<BITMAP>() as i32,
                (&mut b as *mut BITMAP).cast(),
            ) == 0
            || b.bmWidth <= 0
            || b.bmHeight <= 0
            || i64::from(b.bmWidth) * i64::from(b.bmHeight) > 8_388_608
        {
            return None;
        }
        let copy = CopyImage(handle, IMAGE_BITMAP, 0, 0, LR_CREATEDIBSECTION);
        Self::attach(null_mut(), copy, b.bmWidth, b.bmHeight)
    }
    unsafe fn attach(src: HDC, handle: HBITMAP, w: i32, h: i32) -> Option<Self> {
        if handle.is_null() {
            return None;
        }
        let dc = CreateCompatibleDC(src);
        let old = SelectObject(dc, handle);
        let result = Self {
            dc,
            handle,
            old,
            w,
            h,
        };
        (!old.is_null()).then_some(result)
    }
    pub unsafe fn capture(a: Area) -> Option<Self> {
        let screen = GetDC(null_mut());
        if screen.is_null() {
            return None;
        }
        let result = Self::crop(screen, a, SRCCOPY | CAPTUREBLT);
        ReleaseDC(null_mut(), screen);
        result
    }
    unsafe fn crop(src: HDC, Area(x, y, w, h): Area, rop: u32) -> Option<Self> {
        if w <= 0 || h <= 0 {
            return None;
        }
        let bmp = Self::attach(src, CreateCompatibleBitmap(src, w, h), w, h)?;
        (BitBlt(bmp.dc, 0, 0, w, h, src, x, y, rop) != 0).then_some(bmp)
    }
    pub unsafe fn part(&self, a: Area) -> Option<Self> {
        Self::crop(self.dc, a, SRCCOPY)
    }
    pub unsafe fn magnify(&self, dc: HDC, (x, y): Point, (cx, cy): Point) -> u32 {
        // Clip the source, keeping the pointed pixel centered even at desktop edges.
        let source = Area(cx - 10, cy - 10, 21, 21);
        if let Some(Area(l, t, w, h)) = source.clip(Area(0, 0, self.w, self.h)) {
            SetStretchBltMode(dc, COLORONCOLOR);
            StretchBlt(
                dc,
                x + (l - source.0) * 8,
                y + (t - source.1) * 8,
                w * 8,
                h * 8,
                self.dc,
                l,
                t,
                w,
                h,
                SRCCOPY,
            );
        }
        GetPixel(self.dc, cx, cy)
    }
    pub unsafe fn draw(&self, dst: HDC, Area(x, y, w, h): Area) {
        if (w, h) == (self.w, self.h) {
            BitBlt(dst, x, y, w, h, self.dc, 0, 0, SRCCOPY);
        } else {
            SetStretchBltMode(dst, HALFTONE);
            SetBrushOrgEx(dst, 0, 0, null_mut());
            StretchBlt(dst, x, y, w, h, self.dc, 0, 0, self.w, self.h, SRCCOPY);
        }
    }
    pub unsafe fn copy(&self, owner: HWND) -> bool {
        let Some(block) = self.dib() else {
            return false;
        };
        if publish(owner, CF_DIB, block) {
            return true;
        }
        GlobalFree(block);
        false
    }
    unsafe fn dib(&self) -> Option<HGLOBAL> {
        let stride = (self.w as usize).checked_mul(3)?.checked_add(3)? & !3;
        let bytes = stride.checked_mul(self.h as usize)?;
        let mut info: BITMAPINFO = zeroed();
        let header = &mut info.bmiHeader;
        header.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        header.biWidth = self.w;
        header.biHeight = self.h;
        header.biPlanes = 1;
        header.biBitCount = 24;
        header.biCompression = BI_RGB;
        header.biSizeImage = bytes.try_into().ok()?;
        let block = GlobalAlloc(
            GMEM_MOVEABLE | GMEM_ZEROINIT,
            bytes.checked_add(header.biSize as usize)?,
        );
        if block.is_null() {
            return None;
        }
        let p = GlobalLock(block).cast::<BITMAPINFOHEADER>();
        if p.is_null() {
            GlobalFree(block);
            return None;
        }
        *p = *header;
        SelectObject(self.dc, self.old);
        let lines = GetDIBits(
            self.dc,
            self.handle,
            0,
            self.h as u32,
            p.add(1).cast(),
            &mut info,
            DIB_RGB_COLORS,
        );
        SelectObject(self.dc, self.handle);
        GlobalUnlock(block);
        if lines != self.h {
            GlobalFree(block);
            return None;
        }
        Some(block)
    }
    unsafe fn image(&self) -> Option<Image> {
        if !graphics_ready() {
            return None;
        }
        let mut p = null_mut();
        SelectObject(self.dc, self.old);
        let status = GdipCreateBitmapFromHBITMAP(self.handle, null_mut(), &mut p);
        SelectObject(self.dc, self.handle);
        (status == 0).then(|| Image(p.cast()))
    }
    pub unsafe fn transform(&mut self, op: RotateFlipType) -> bool {
        let Some(image) = self.image() else {
            return false;
        };
        let mut bmp = null_mut();
        if GdipImageRotateFlip(image.0, op) != 0
            || GdipCreateHBITMAPFromBitmap(image.0.cast(), &mut bmp, 0) != 0
        {
            return false;
        }
        let (w, h) = if op == Rotate90FlipNone {
            (self.h, self.w)
        } else {
            (self.w, self.h)
        };
        if let Some(next) = Self::attach(self.dc, bmp, w, h) {
            *self = next;
            true
        } else {
            false
        }
    }
    pub unsafe fn save(&self, path: &str) -> bool {
        let Some(image) = self.image() else {
            return false;
        };
        let id = match path
            .rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "bmp" => 0,
            "jpg" | "jpeg" => 1,
            "png" => 6,
            _ => return false,
        };
        let encoder = GUID::from_u128(0x557cf400_1a04_11d3_9a73_0000f81ef32e + (id << 96));
        GdipSaveImageToFile(image.0, wide(path).as_ptr(), &encoder, null()) == 0
    }
}
