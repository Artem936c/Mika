//! Page-by-page comparison of a picked document with its visible rendering.
//! A layer is evidence to compare with ink, never a second set of records.
mod geometry;
mod review;
pub use review::{Approved, ScanFragment};
pub(crate) mod pdf;
#[cfg(not(windows))]
mod portable;
use crate::{
    papers::Error,
    sys::OcrWord,
    table_ocr::{classify, layout, Row},
};
pub(crate) use geometry::Raster;
#[cfg(windows)]
pub(crate) use geometry::MAX_SIDE;
pub use geometry::{Fragment, Rect};
use pdf::Pdf;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Read,
    Render,
    Limit,
    NoLanguage,
    Blank,
    Unreadable,
    OcrError,
    Clipped,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    Ru,
    En,
    Profile,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TextLayer {
    None,
    Verified,
    Different,
    Unchecked,
    Broken,
}

pub(crate) struct Ocr {
    pub words: Vec<OcrWord>,
    pub angle: f32,
}
pub(crate) trait Reader {
    fn count(&self) -> u32;
    fn installed(&self) -> Vec<Language>;
    fn render(&self, index: usize) -> Result<Raster, Status>;
    fn recognize(&self, frame: &Raster, language: Language) -> Result<Ocr, Status>;
}

#[derive(Clone, Debug, Serialize)]
pub struct Page {
    pub number: u32,
    pub status: Status,
    pub layer: TextLayer,
    pub language: Option<Language>,
    pub width: u32,
    pub height: u32,
    pub turn: u16,
    pub skew: f32,
    pub text: String,
    pub rows: Vec<Row>,
    #[serde(skip)]
    fingerprint: String,
    #[serde(skip)]
    layer_digest: Option<[u8; 32]>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PageCoverage {
    pub review: u64,
    pub file: usize,
    pub total: u32,
    pub signed: bool,
    pub installed: Vec<Language>,
    pub pages: Vec<Page>,
    pub ready: bool,
    #[serde(skip)]
    proof: Option<(u64, u32, [usize; 2])>,
}

const MAX_PAGES: u32 = 60;
pub(crate) const MAX_WORDS: usize = 4096;
const MAX_CELLS: usize = 16_000;
const MAX_TEXT: usize = 500_000;
pub(crate) fn revision() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn live_now(live: &dyn Fn() -> bool) -> Result<(), Error> {
    if live() {
        Ok(())
    } else {
        Err(Error::Stopped)
    }
}

fn read_pages(
    reader: &dyn Reader,
    pdf: Option<&Pdf>,
    file: usize,
    language: Option<Language>,
    limit: u32,
    live: &dyn Fn() -> bool,
) -> Result<PageCoverage, Error> {
    live_now(live)?;
    let total = reader.count();
    if total == 0 || pdf.is_some_and(|p| p.ids.len() != total as usize) {
        return Err(Error::Unreadable);
    }
    let installed = reader.installed();
    let mut pages = vec![];
    let (mut cells, mut text) = (0, 0);
    for index in 0..total.min(limit).min(MAX_PAGES) as usize {
        live_now(live)?;
        let page = inspect(reader, pdf, index, language, None, live)?;
        cells += page.rows.iter().map(|r| r.cells.len()).sum::<usize>();
        text += page.text.len();
        if cells > MAX_CELLS || text > MAX_TEXT {
            pages.push(Page::empty(index, Status::Limit));
            break;
        }
        pages.push(page)
    }
    let mut scan = PageCoverage {
        review: revision(),
        file,
        total,
        signed: pdf.is_some_and(|p| p.signed),
        installed,
        pages,
        ready: false,
        proof: None,
    };
    scan.arrange();
    live_now(live)?;
    Ok(scan)
}

fn normalized(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}
fn fingerprint(frame: &Raster) -> String {
    let mut hash = Sha256::new();
    hash.update(frame.w.to_le_bytes());
    hash.update(frame.h.to_le_bytes());
    hash.update(&frame.rgb);
    format!("{:x}", hash.finalize())
}
pub(crate) fn inspect(
    reader: &dyn Reader,
    pdf: Option<&Pdf>,
    index: usize,
    language: Option<Language>,
    turn: Option<u16>,
    live: &dyn Fn() -> bool,
) -> Result<Page, Error> {
    let layer = pdf.and_then(|p| p.layer(index));
    let mut page = Page::empty(index, Status::Render);
    page.turn = turn.unwrap_or(0);
    page.layer = match layer.as_ref() {
        Some(l) if !l.text.is_empty() => TextLayer::Unchecked,
        None if pdf.is_some() => TextLayer::Broken,
        _ => TextLayer::None,
    };
    let result = (|| -> Result<(), Status> {
        if !live() {
            return Err(Status::Render);
        }
        let frame = reader.render(index)?;
        page.fingerprint = fingerprint(&frame);
        (page.width, page.height) = (frame.w, frame.h);
        let langs = reader
            .installed()
            .into_iter()
            .filter(|l| language.is_none_or(|x| *l == x))
            .collect::<Vec<_>>();
        if langs.is_empty() {
            return Err(Status::NoLanguage);
        }
        if frame.rgb.iter().all(|p| *p >= 250) {
            return Err(Status::Blank);
        }
        let expected = layer
            .as_ref()
            .map(|l| normalized(&l.text))
            .unwrap_or_default();
        let best = recognize(reader, &frame, &langs, turn, live)?;
        page.turn = best.turn;
        page.skew = best.skew;
        page.language = Some(best.language);
        page.rows = layout(best.words, frame.w, frame.h, page.turn, page.skew)?;
        if page.rows.is_empty() {
            return Err(Status::Unreadable);
        }
        let visible = page
            .rows
            .iter()
            .map(|r| {
                r.cells
                    .iter()
                    .map(|c| c.text.as_str())
                    .collect::<Vec<_>>()
                    .join("\t")
            })
            .collect::<Vec<_>>()
            .join("\n");
        if let Some(layer) = layer.as_ref().filter(|l| !l.text.is_empty()) {
            page.layer_digest = Some(Sha256::digest(expected.as_bytes()).into());
            if normalized(&visible) == expected {
                page.layer = TextLayer::Verified;
                // Visible table cells and hidden OCR must not be appended to
                // one another. Retain native text only when it agrees.
                let same_words = visible.split_whitespace().eq(layer.text.split_whitespace());
                page.text = if layer.image || !same_words {
                    visible
                } else {
                    layer.text.clone()
                };
            } else {
                page.layer = TextLayer::Different;
                page.text = visible;
            }
        } else {
            page.text = visible
        }
        if page.rows.iter().flat_map(|r| &r.cells).any(|c| {
            let a = c.original;
            a.x == 0 || a.y == 0 || a.x + a.w >= frame.w || a.y + a.h >= frame.h
        }) {
            return Err(Status::Clipped);
        }
        Ok(())
    })();
    live_now(live)?;
    page.status = result.err().unwrap_or(Status::Read);
    Ok(page)
}

pub(crate) struct Reading {
    pub language: Language,
    pub turn: u16,
    pub skew: f32,
    pub words: Vec<OcrWord>,
    score: i64,
}

// This is a ranking of possible orientations, not a confidence score. In
// particular it makes no use of a price, expected total or user correction.
fn rank(words: &[OcrWord]) -> i64 {
    words
        .iter()
        .map(|w| {
            let n = w.text.chars().filter(|c| c.is_alphanumeric()).count() as i64;
            let noise = w
                .text
                .chars()
                .filter(|c| {
                    !c.is_alphanumeric()
                        && !c.is_whitespace()
                        && !matches!(c, ',' | '.' | '-' | '/' | '₽' | '@' | ':')
                })
                .count() as i64;
            let digits = w.text.bytes().filter(u8::is_ascii_digit).count() as i64;
            let shape = if n >= 3 && (digits == 0 || digits == n) {
                3
            } else if digits == n {
                1
            } else {
                -2
            };
            n + shape - noise * 3
        })
        .sum()
}

pub(crate) fn recognize(
    reader: &dyn Reader,
    source: &Raster,
    langs: &[Language],
    turn: Option<u16>,
    live: &dyn Fn() -> bool,
) -> Result<Reading, Status> {
    let mut best = None::<Reading>;
    let mut failure = Status::OcrError;
    let angles = turn
        .as_ref()
        .map(std::slice::from_ref)
        .unwrap_or(&[0, 90, 270, 180]);
    for &turn in angles {
        if !live() {
            return Err(Status::OcrError);
        }
        let rotated;
        let image = if turn == 0 {
            source
        } else {
            rotated = source.align(turn, 0.)?;
            &rotated
        };
        for &language in langs {
            if !live() {
                return Err(Status::OcrError);
            }
            let mut result = match reader.recognize(image, language) {
                Ok(result) if result.words.len() > MAX_WORDS => return Err(Status::Limit),
                Ok(result) => result,
                Err(Status::Limit) => return Err(Status::Limit),
                Err(e) => {
                    failure = e;
                    continue;
                }
            };
            failure = Status::Unreadable;
            if result.words.is_empty() || !result.angle.is_finite() || result.angle.abs() > 15. {
                continue;
            }
            let mut skew = 0.;
            if result.angle.abs() >= 0.65 && live() {
                let aligned = source.align(turn, -result.angle)?;
                if let Ok(next) = reader.recognize(&aligned, language) {
                    if next.angle.abs() < result.angle.abs()
                        && rank(&next.words) >= rank(&result.words)
                    {
                        skew = -result.angle;
                        result = next;
                    }
                }
            }
            let mut score = rank(&result.words);
            if score <= 0
                && result.words.len() == 1
                && result.words[0].text.chars().all(char::is_alphanumeric)
            {
                score = 1;
            }
            if score <= 0 {
                continue;
            }
            if best.as_ref().is_none_or(|b| score > b.score) {
                best = Some(Reading {
                    language,
                    turn,
                    skew,
                    words: result.words,
                    score,
                });
            }
        }
        // Rotated lines often look like many short noise fragments. Only
        // skip the other turns for a substantial, coherent first reading.
        if best
            .as_ref()
            .is_some_and(|b| b.score >= 16 && b.score >= b.words.len() as i64 * 4)
        {
            break;
        }
    }
    best.ok_or(failure)
}

impl Page {
    fn empty(index: usize, status: Status) -> Self {
        Self {
            number: index as u32 + 1,
            status,
            layer: TextLayer::None,
            language: None,
            width: 0,
            height: 0,
            turn: 0,
            skew: 0.,
            text: String::new(),
            rows: vec![],
            fingerprint: String::new(),
            layer_digest: None,
        }
    }
    fn review_size(&self) -> usize {
        self.text.len()
            + self
                .rows
                .iter()
                .flat_map(|r| &r.cells)
                .filter_map(|c| c.confirmed.as_ref())
                .map(String::len)
                .sum::<usize>()
    }
    fn displayed_width(&self) -> u32 {
        if self.turn.is_multiple_of(180) {
            self.width
        } else {
            self.height
        }
    }
    fn ready(&self) -> bool {
        self.status == Status::Read
            && matches!(self.layer, TextLayer::None | TextLayer::Verified)
            && !self.rows.is_empty()
            && self.rows.iter().all(Row::ready)
    }
    pub(crate) fn aligned(&self, reader: &dyn Reader) -> Result<Raster, Error> {
        let frame = reader
            .render((self.number - 1) as usize)
            .map_err(|_| Error::Unreadable)?;
        if self.fingerprint != fingerprint(&frame) {
            return Err(Error::Changed);
        }
        frame
            .align(self.turn, self.skew)
            .map_err(|_| Error::Invalid)
    }
}
/// Flatten alpha on paper white. Transparent pixels may carry hidden RGB.
pub(crate) fn opaque(value: u8, alpha: u8) -> u8 {
    255 - ((255 - u16::from(value)) * u16::from(alpha) / 255) as u8
}

/// Decode only immutable, bounded bytes. Never take a user path from IPC or
/// let a PDF renderer fetch a later revision by name.
pub(crate) fn with_reader<T: Send + 'static>(
    bytes: Vec<u8>,
    pdf: bool,
    job: impl FnOnce(&dyn Reader, Option<&Pdf>) -> Result<T, Error> + Send + 'static,
) -> Result<T, Error> {
    if bytes.len()
        > if pdf {
            50 * 1024 * 1024
        } else {
            20 * 1024 * 1024
        }
    {
        return Err(Error::Many);
    }
    let layer = pdf.then(|| Pdf::open(&bytes)).transpose()?;
    #[cfg(windows)]
    {
        crate::win::pdf::with_reader(bytes, pdf, move |reader| job(reader, layer.as_ref()))
    }
    #[cfg(not(windows))]
    {
        let reader = portable::Portable::open(&bytes, layer.as_ref())?;
        job(&reader, layer.as_ref())
    }
}

pub(crate) fn snapshot(
    bytes: Vec<u8>,
    pdf: bool,
    limit: u32,
    live: impl Fn() -> bool + Send + 'static,
) -> Result<PageCoverage, Error> {
    live_now(&live)?;
    with_reader(bytes, pdf, move |reader, pdf| {
        read_pages(reader, pdf, 0, None, limit, &live)
    })
}

#[cfg(test)]
mod controls;
#[cfg(test)]
pub(crate) mod tests;
