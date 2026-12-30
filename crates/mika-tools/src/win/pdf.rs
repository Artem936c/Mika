//! Windows.Data.Pdf and WIC render an immutable document in memory. Windows
//! OCR sees only that raster, never a window, a file path or the desktop.
use super::picture::{orient, orientation, scaled};
use crate::{
    page_layout::{self, Language, Ocr, Raster, Reader, Status, MAX_SIDE},
    papers::Error,
    sys::OcrWord,
};
use windows::{
    core::Result as WinResult,
    Data::Pdf::{PdfDocument, PdfPageRenderOptions},
    Graphics::Imaging::{
        BitmapAlphaMode, BitmapDecoder, BitmapFrame, BitmapInterpolationMode, BitmapPixelFormat,
        BitmapTransform, ColorManagementMode, ExifOrientationMode, SoftwareBitmap,
    },
    Media::Ocr::OcrEngine,
    Storage::Streams::{DataWriter, InMemoryRandomAccessStream},
    Win32::System::Com::COINIT_MULTITHREADED,
};

enum Input {
    Pdf(PdfDocument),
    Picture(BitmapDecoder),
}
struct Native {
    input: Input,
    count: u32,
    engines: Vec<(Language, OcrEngine)>,
    side: u32,
}

pub(crate) fn with_reader<T: Send + 'static>(
    bytes: Vec<u8>,
    pdf: bool,
    job: impl FnOnce(&dyn Reader) -> Result<T, Error> + Send + 'static,
) -> Result<T, Error> {
    super::with_com(COINIT_MULTITHREADED, move || {
        let reader = Native::open(&bytes, pdf).unwrap_or(Err(Error::Unreadable));
        Ok(reader.and_then(|reader| job(&reader)))
    })
    .map_err(|_| Error::Unreadable)?
}

fn language_tag(tag: &str) -> Language {
    match tag
        .split('-')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "ru" => Language::Ru,
        "en" => Language::En,
        _ => Language::Profile,
    }
}

fn installed() -> Vec<(Language, OcrEngine)> {
    let mut out = vec![];
    if let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() {
        if let Ok(tag) = engine.RecognizerLanguage().and_then(|l| l.LanguageTag()) {
            out.push((language_tag(&tag.to_string()), engine))
        }
    }
    if let Ok(langs) = OcrEngine::AvailableRecognizerLanguages() {
        for lang in langs {
            let Ok(tag) = lang.LanguageTag() else {
                continue;
            };
            let language = language_tag(&tag.to_string());
            if language != Language::Profile && !out.iter().any(|(l, _)| *l == language) {
                if let Ok(engine) = OcrEngine::TryCreateFromLanguage(&lang) {
                    out.push((language, engine))
                }
            }
        }
    }
    out
}

impl Native {
    fn open(bytes: &[u8], pdf: bool) -> WinResult<Result<Self, Error>> {
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream)?;
        writer.WriteBytes(bytes)?;
        writer.StoreAsync()?.join()?;
        writer.FlushAsync()?.join()?;
        writer.DetachStream()?;
        stream.Seek(0)?;
        let (input, count) = if pdf {
            let doc = PdfDocument::LoadFromStreamAsync(&stream)?.join()?;
            if doc.IsPasswordProtected()? {
                return Ok(Err(Error::PdfProtected));
            }
            let count = doc.PageCount()?;
            (Input::Pdf(doc), count)
        } else {
            let decoder = BitmapDecoder::CreateAsync(&stream)?.join()?;
            let count = decoder.FrameCount()?;
            (Input::Picture(decoder), count)
        };
        let side = OcrEngine::MaxImageDimension()
            .unwrap_or(MAX_SIDE)
            .min(MAX_SIDE);
        Ok(Ok(Self {
            input,
            count,
            engines: installed(),
            side,
        }))
    }

    fn page(&self, index: u32) -> WinResult<Result<Raster, Status>> {
        let frame = match &self.input {
            Input::Picture(decoder) => decoder.GetFrameAsync(index)?.join()?,
            Input::Pdf(doc) => {
                let page = doc.GetPage(index)?;
                let size = page.Size()?;
                if !size.Width.is_finite()
                    || !size.Height.is_finite()
                    || size.Width <= 0.
                    || size.Height <= 0.
                {
                    return Ok(Err(Status::Render));
                }
                let scale = self.side as f32 / size.Width.max(size.Height);
                let (w, h) = (
                    (size.Width * scale).round() as u32,
                    (size.Height * scale).round() as u32,
                );
                if w.min(h) < 8 || w.max(h) > self.side {
                    return Ok(Err(Status::Limit));
                }
                let options = PdfPageRenderOptions::new()?;
                options.SetDestinationWidth(w)?;
                options.SetDestinationHeight(h)?;
                let stream = InMemoryRandomAccessStream::new()?;
                page.RenderWithOptionsToStreamAsync(&stream, &options)?
                    .join()?;
                page.Close()?;
                stream.Seek(0)?;
                BitmapDecoder::CreateAsync(&stream)?
                    .join()?
                    .GetFrameAsync(0)?
                    .join()?
            }
        };
        pixels(frame, self.side)
    }
}

fn pixels(frame: BitmapFrame, side: u32) -> WinResult<Result<Raster, Status>> {
    let (width, height) = (frame.PixelWidth()?, frame.PixelHeight()?);
    if width.min(height) == 0
        || width.max(height) > 24_000
        || u64::from(width) * u64::from(height) > 48_000_000
    {
        return Ok(Err(Status::Limit));
    }
    let (w, h) = scaled(width, height, side);
    let transform = BitmapTransform::new()?;
    transform.SetScaledWidth(w)?;
    transform.SetScaledHeight(h)?;
    transform.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
    let data = frame
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Rgba8,
            BitmapAlphaMode::Straight,
            &transform,
            ExifOrientationMode::IgnoreExifOrientation,
            ColorManagementMode::ColorManageToSRgb,
        )?
        .join()?;
    let rgba = data.DetachPixelData()?;
    if rgba.len() != (w * h * 4) as usize {
        return Ok(Err(Status::Render));
    }
    let turn = frame
        .BitmapProperties()
        .ok()
        .and_then(orientation)
        .unwrap_or(1);
    let (rgba, w, h) = orient(&rgba, w, h, turn);
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for p in rgba.as_chunks::<4>().0 {
        rgb.extend([p[0], p[1], p[2]].map(|v| page_layout::opaque(v, p[3])))
    }
    Ok(Raster::new(w, h, rgb))
}

impl Reader for Native {
    fn count(&self) -> u32 {
        self.count
    }
    fn installed(&self) -> Vec<Language> {
        self.engines.iter().map(|(l, _)| *l).collect()
    }
    fn render(&self, index: usize) -> Result<Raster, Status> {
        if index >= self.count as usize {
            return Err(Status::Render);
        }
        self.page(index as u32).map_err(|_| Status::Render)?
    }
    fn recognize(&self, frame: &Raster, language: Language) -> Result<Ocr, Status> {
        let (_, engine) = self
            .engines
            .iter()
            .find(|(l, _)| *l == language)
            .ok_or(Status::NoLanguage)?;
        recognize(engine, frame).map_err(|_| Status::OcrError)?
    }
}

fn recognize(engine: &OcrEngine, frame: &Raster) -> WinResult<Result<Ocr, Status>> {
    let mut bgra = Vec::with_capacity((frame.w * frame.h * 4) as usize);
    for p in frame.rgb.as_chunks::<3>().0 {
        bgra.extend([p[2], p[1], p[0], 255])
    }
    let writer = DataWriter::new()?;
    writer.WriteBytes(&bgra)?;
    let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
        &writer.DetachBuffer()?,
        BitmapPixelFormat::Bgra8,
        frame.w as i32,
        frame.h as i32,
        BitmapAlphaMode::Ignore,
    )?;
    let result = engine.RecognizeAsync(&bitmap)?.join()?;
    let angle = result.TextAngle().and_then(|v| v.Value()).unwrap_or(0.) as f32;
    let mut words = vec![];
    for (i, line) in result.Lines()?.into_iter().enumerate() {
        for word in line.Words()? {
            if words.len() >= page_layout::MAX_WORDS {
                return Ok(Err(Status::Limit));
            }
            let r = word.BoundingRect()?;
            words.push(OcrWord {
                text: word.Text()?.to_string(),
                line: i as u32,
                x: r.X,
                y: r.Y,
                w: r.Width,
                h: r.Height,
            });
        }
    }
    Ok(Ok(Ocr { words, angle }))
}

// Preserve the existing plain-text adapter for callers without a review UI.
pub fn read_snapshot(bytes: Vec<u8>, max_pages: u32) -> Result<(u32, Vec<String>), String> {
    let coverage = page_layout::snapshot(bytes, true, max_pages, || true).map_err(|e| {
        match e {
            Error::PdfProtected => "PDF защищён паролем",
            _ => "PDF не прочитан",
        }
        .to_string()
    })?;
    let pages = each_page(coverage.pages.len() as u32, |i| {
        let page = &coverage.pages[i as usize];
        match page.status {
            Status::Read | Status::Blank => Ok(page.text.clone()),
            Status::NoLanguage => Err("распознавание недоступно".to_string()),
            _ => Err("страница не прочитана".to_string()),
        }
    })?;
    Ok((coverage.total, pages))
}
#[cfg(test)]
pub fn pages_text(path: &std::path::Path, max_pages: u32) -> Result<Vec<String>, String> {
    read_snapshot(std::fs::read(path).map_err(|e| e.to_string())?, max_pages).map(|(_, p)| p)
}

/// Text of every page. A page that fails comes out empty, so one broken page
/// does not cost the whole document and the numbers of the rest stay right.
/// Fails only when no page could be read.
fn each_page<E: std::fmt::Display>(
    count: u32,
    mut page: impl FnMut(u32) -> Result<String, E>,
) -> Result<Vec<String>, E> {
    let mut pages = Vec::with_capacity(count as usize);
    let mut failed = None;
    let mut read_any = false;
    for i in 0..count {
        match page(i) {
            Ok(text) => {
                read_any = true;
                pages.push(text);
            }
            Err(e) => {
                log::debug!("PDF page not read: page={} error={e}", i + 1);
                failed.get_or_insert(e);
                pages.push(String::new());
            }
        }
    }
    match failed {
        Some(e) if !read_any => Err(e),
        _ => Ok(pages),
    }
}

#[cfg(test)]
mod tests {
    use super::each_page;

    #[test]
    fn a_broken_page_does_not_cost_the_document() {
        let pages = each_page(3, |i| {
            if i == 1 {
                Err("render failed")
            } else {
                Ok(format!("page {}", i + 1))
            }
        })
        .unwrap();
        assert_eq!(pages, ["page 1", "", "page 3"]);
        assert_eq!(
            each_page(2, |_| Err::<String, _>("no recognizer")),
            Err("no recognizer")
        );
        assert_eq!(each_page(0, |_| Err::<String, _>("x")), Ok(Vec::new()));
    }

    /// Reads a real PDF: `MIKA_PDF` names it.
    #[test]
    #[ignore = "needs a PDF file and the Windows recognizer"]
    fn live_pdf_pages() {
        let path = std::env::var("MIKA_PDF").expect("MIKA_PDF");
        let pages = super::pages_text(std::path::Path::new(&path), 3).unwrap();
        assert!(!pages.is_empty());
    }
}
