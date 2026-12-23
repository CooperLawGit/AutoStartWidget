use super::*;
use windows::{
    core::{Result, HSTRING},
    Globalization::Language,
    Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Storage::Streams::DataWriter,
    Win32::System::WinRT::*,
};

fn read(w: i32, h: i32, p: &[u32]) -> Result<String> {
    let writer = DataWriter::new()?;
    writer.WriteBytes(unsafe {
        std::slice::from_raw_parts(p.as_ptr().cast(), std::mem::size_of_val(p))
    })?;
    let bmp = SoftwareBitmap::CreateCopyFromBuffer(
        &writer.DetachBuffer()?,
        BitmapPixelFormat::Bgra8,
        w,
        h,
    )?;
    let engine =
        OcrEngine::TryCreateFromLanguage(&Language::CreateLanguage(&HSTRING::from("zh-Hans"))?)
            .or_else(|_| OcrEngine::TryCreateFromUserProfileLanguages())?;
    let result = engine.RecognizeAsync(&bmp)?.get()?;
    let mut lines = Vec::new();
    for line in result.Lines()? {
        lines.push(line.Text()?.to_string());
    }
    Ok(lines.join("\r\n"))
}
pub type Job = std::thread::JoinHandle<std::result::Result<String, String>>;

pub unsafe fn start(owner: HWND, current: &mut Option<Job>, b: &Bitmap) {
    if current.is_some() {
        return warn("正在识别上一张图片。");
    }
    let Some(p) = b.pixels() else {
        return warn("图片太大或无法读取。");
    };
    let (w, h) = (b.w, b.h);
    match std::thread::Builder::new().spawn(move || {
        RoInitialize(RO_INIT_MULTITHREADED).map_err(|e| e.to_string())?;
        let result = read(w, h, &p).map_err(|e| e.to_string());
        RoUninitialize();
        result
    }) {
        Ok(job) => {
            if SetTimer(owner, 15, 80, None) != 0 {
                *current = Some(job);
            } else {
                warn("无法接收 OCR 结果。")
            }
        }
        Err(e) => warn(&e.to_string()),
    }
}
pub unsafe fn poll(app: &mut App) {
    if app.ocr.as_ref().is_some_and(|j| j.is_finished()) {
        KillTimer(app.owner, 15);
        let result = app.ocr.take().unwrap().join();
        if !app.cfg.tool(OCR) {
            return;
        }
        match result {
            Ok(Ok(s)) if s.trim().is_empty() => warn("未识别到文字。"),
            Ok(Ok(s)) => {
                if !bitmap::text(app.owner, &s) {
                    warn("无法复制识别结果。")
                }
            }
            Ok(Err(e)) => warn(&format!(
                "OCR 失败，请检查 Windows OCR 语言包和图片尺寸。{e}"
            )),
            Err(_) => warn("OCR 任务异常。"),
        }
    }
}
