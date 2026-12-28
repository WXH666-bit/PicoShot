use crate::{
    canvas::{copy_text, Bitmap},
    model::*,
    native::*,
};
use std::sync::mpsc::{self, Receiver};
use windows::{
    Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Security::Cryptography::CryptographicBuffer,
    Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
};

struct Word {
    rect: Area,
    text: String,
    line: usize,
}
type ResultWords = Result<Vec<Word>, &'static str>;
fn recognize(gray: Vec<u8>, w: i32, h: i32) -> ResultWords {
    let engine =
        OcrEngine::TryCreateFromUserProfileLanguages().map_err(|_| "没有可用的文字识别语言包")?;
    if w.max(h) > OcrEngine::MaxImageDimension().unwrap_or(10000) as i32 {
        return Err("图片过大，请缩小识别范围");
    }
    let read = || -> windows::core::Result<Vec<Word>> {
        let buffer = CryptographicBuffer::CreateFromByteArray(&gray)?;
        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&buffer, BitmapPixelFormat::Gray8, w, h)?;
        let result = engine.RecognizeAsync(&bitmap)?.get()?;
        let mut words = Vec::new();
        for (line, row) in result.Lines()?.into_iter().enumerate() {
            for item in row.Words()? {
                let b = item.BoundingRect()?;
                let rect = Area(
                    b.X.floor() as _,
                    b.Y.floor() as _,
                    (b.X + b.Width).ceil() as _,
                    (b.Y + b.Height).ceil() as _,
                );
                words.push(Word {
                    rect,
                    text: item.Text()?.to_string(),
                    line,
                })
            }
        }
        Ok(words)
    };
    let words = read().map_err(|_| "识别失败，请调整选区后重试")?;
    if words.is_empty() {
        Err("没有识别到文字")
    } else {
        Ok(words)
    }
}

pub struct TextLayer {
    source: Area,
    words: Vec<Word>,
    pending: Option<Receiver<ResultWords>>,
    selection: Option<(usize, usize)>,
    status: &'static str,
}
impl TextLayer {
    pub fn start(h: HWND, bitmap: &Bitmap) -> Self {
        let (tx, rx) = mpsc::channel();
        let source = bitmap.bounds();
        let gray = bitmap.gray();
        let hwnd = h as usize;
        let job = std::thread::Builder::new()
            .name("PicoShot OCR".into())
            .spawn(move || {
                let result = unsafe {
                    if RoInitialize(RO_INIT_MULTITHREADED).is_ok() {
                        let result = recognize(gray, source.w(), source.h());
                        RoUninitialize();
                        result
                    } else {
                        Err("无法启动文字识别")
                    }
                };
                if tx.send(result).is_ok() {
                    unsafe {
                        PostMessageW(hwnd as HWND, OCR_READY, 0, 0);
                    }
                }
            });
        let (pending, status) = if job.is_ok() {
            (Some(rx), "正在识别文字…")
        } else {
            (None, "无法启动文字识别")
        };
        Self {
            source,
            words: vec![],
            pending,
            selection: None,
            status,
        }
    }
    pub fn poll(&mut self) {
        let Some(rx) = &self.pending else { return };
        let result = match rx.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => Err("文字识别已中断"),
        };
        self.pending = None;
        match result {
            Ok(words) => {
                self.words = words;
                self.status = "拖动选字 · Ctrl+C 复制"
            }
            Err(msg) => self.status = msg,
        }
    }
    pub fn status(&self) -> &'static str {
        self.status
    }
    pub fn ready(&self) -> bool {
        !self.words.is_empty()
    }
    fn range(&self) -> std::ops::Range<usize> {
        self.selection.map_or(0..0, |(a, b)| a.min(b)..a.max(b) + 1)
    }
    pub fn all(&mut self) {
        if self.ready() {
            self.selection = Some((0, self.words.len() - 1));
            self.status = "已全选 · Ctrl+C 复制"
        }
    }
    fn mapped(&self, a: Area, r: Area) -> Area {
        let x = |v: i32| a.0 + ((v as i64 * a.w() as i64) / self.source.w() as i64) as i32;
        let y = |v: i32| a.1 + ((v as i64 * a.h() as i64) / self.source.h() as i64) as i32;
        Area(x(r.0), y(r.1), x(r.2), y(r.3))
    }
    pub fn select(&mut self, a: Area, p: Pt, start: bool) {
        if !self.ready() {
            return;
        }
        let nearest = self
            .words
            .iter()
            .enumerate()
            .min_by_key(|(_, w)| {
                let q = self.mapped(a, w.rect).bound(p);
                let dx = (q.0 - p.0) as i64;
                let dy = (q.1 - p.1) as i64;
                dx * dx + dy * dy * 6
            })
            .unwrap()
            .0;
        let first = if start {
            nearest
        } else {
            self.selection.map_or(nearest, |s| s.0)
        };
        self.selection = Some((first, nearest));
        self.status = "已选中文字 · Ctrl+C 复制"
    }
    pub fn draw(&self, bitmap: &mut Bitmap, a: Area) {
        bitmap.highlight(
            self.words[self.range()]
                .iter()
                .map(|w| self.mapped(a, w.rect)),
        )
    }
    fn selected_text(&self) -> String {
        let mut out = String::new();
        let mut previous: Option<&Word> = None;
        for word in &self.words[self.range()] {
            if let Some(prev) = previous {
                if prev.line != word.line {
                    out.push_str("\r\n")
                } else if word.rect.0 - prev.rect.2 > (prev.rect.h().min(word.rect.h()) / 3).max(2)
                    || (prev.text.ends_with(|c: char| {
                        c.is_ascii_alphanumeric() || matches!(c, ',' | ';' | '!' | '?')
                    }) && word.text.starts_with(|c: char| c.is_ascii_alphanumeric())
                        && word.rect.0 - prev.rect.2 > 1)
                {
                    out.push(' ')
                }
            }
            out.push_str(&word.text);
            previous = Some(word)
        }
        out
    }
    pub fn copy(&mut self, h: HWND) -> Result<bool, &'static str> {
        if !self.ready() {
            return Ok(false);
        }
        if self.selection.is_none() {
            self.all()
        }
        copy_text(h, &self.selected_text())?;
        self.status = "文字已复制";
        Ok(true)
    }
}

#[cfg(test)]
#[path = "../tests/ocr.rs"]
mod tests;
