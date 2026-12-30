//! An independent gate for a raster-only release. No original PDF, field
//! values, OCR transcripts or file paths are inputs to this reader.
use crate::{
    page_layout::{pdf::Pdf, Language, Raster, Reader, Rect},
    papers::Error,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
mod structure;
mod visible;

type Check<T> = Result<T, Error>;
const BLOCK: Error = Error::RedactBlocked;
fn require(ok: bool) -> Check<()> {
    ok.then_some(()).ok_or(BLOCK)
}
fn active(live: &dyn Fn() -> bool) -> Check<()> {
    live().then_some(()).ok_or(Error::Stopped)
}

// Ignore separators and common OCR substitutions only while looking for
// residual private data. A value to keep must be read back more strictly.
pub(crate) fn key(text: &str, private: bool) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .map(|c| {
            if !private {
                return c;
            }
            match c {
                'о' | 'o' => '0',
                'і' | 'i' | 'l' => '1',
                'а' => 'a',
                'с' => 'c',
                'е' => 'e',
                'р' => 'p',
                'х' => 'x',
                'у' => 'y',
                'к' => 'k',
                'м' => 'm',
                'т' => 't',
                'в' => 'b',
                'н' => 'h',
                'ё' => 'e',
                other => other,
            }
        })
        .collect()
}

#[derive(Clone, PartialEq, Eq)]
struct Stamp {
    size: usize,
    digest: [u8; 32],
}
impl Stamp {
    fn new(s: &str) -> Self {
        Self {
            size: s.len(),
            digest: Sha256::digest(s.as_bytes()).into(),
        }
    }
    fn matches(&self, bytes: &[u8]) -> bool {
        bytes.len() == self.size && <[u8; 32]>::from(Sha256::digest(bytes)) == self.digest
    }
    fn present(&self, text: &str) -> bool {
        self.size > 0
            && text
                .as_bytes()
                .windows(self.size)
                .any(|part| self.matches(part))
    }
}

#[derive(Clone)]
pub(crate) struct NameGuard(Vec<Stamp>);
impl NameGuard {
    pub(crate) fn allows_name(&self, name: &str) -> bool {
        let name = key(name, true);
        !self.0.iter().any(|stamp| stamp.present(&name))
    }
}

#[derive(Clone)]
pub(crate) struct Expectations {
    pages: Vec<Page>,
    private: Vec<Stamp>,
    retained: Vec<Stamp>,
}
#[derive(Clone)]
struct Page {
    width: u32,
    height: u32,
    points: (f64, f64),
    areas: Vec<Rect>,
    probes: Vec<Rect>,
    pixels: [u8; 32],
    language: Language,
    turn: u16,
}

// Counts and channel names only. In particular the receipt has no source
// identity, filename, matching text, hashes or editable form information.
#[derive(Clone, Serialize)]
pub struct Coverage {
    pub pages: usize,
    pub regions: usize,
    pub kept: usize,
    pub checks: &'static [&'static str],
}

impl Expectations {
    pub(crate) fn new(private: &[String], retained: &[String]) -> Self {
        let stamps = |values: &[String]| values.iter().map(|s| Stamp::new(s)).collect();
        Self {
            pages: vec![],
            private: stamps(private),
            retained: stamps(retained),
        }
    }
    pub(crate) fn confirms(&self, target: usize, observed: &str) -> bool {
        self.private
            .get(target)
            .is_some_and(|s| s.present(observed))
    }
    pub(crate) fn name_guard(&self) -> NameGuard {
        NameGuard(self.private.clone())
    }
    /// Hash the expected scanlines *before* the writer edits the image. The
    /// publisher has no mechanism to replace a failed comparison with a flag.
    pub(crate) fn capture(
        &mut self,
        frame: &Raster,
        points: (f64, f64),
        areas: &[Rect],
        probes: &[Rect],
        language: Language,
        turn: u16,
    ) -> Check<()> {
        require(areas.len() <= 128 && areas.iter().all(|r| r.inside(frame.w, frame.h)))?;
        require(probes.len() <= 16 && probes.iter().all(|r| r.inside(frame.w, frame.h)))?;
        let mut hash = Sha256::new();
        let stride = frame.w as usize * 3;
        let black = vec![0; stride];
        let mut intervals = Vec::with_capacity(areas.len());
        for (row, line) in frame.rgb.chunks_exact(stride).enumerate() {
            intervals.clear();
            for area in areas {
                if (area.y..area.y + area.h).contains(&(row as u32)) {
                    intervals.push((area.x as usize * 3, (area.x + area.w) as usize * 3));
                }
            }
            intervals.sort_unstable();
            let mut position = 0;
            for &(start, end) in &intervals {
                if position < start {
                    hash.update(&line[position..start]);
                }
                if end > position {
                    hash.update(&black[..end - start.max(position)]);
                    position = end;
                }
            }
            hash.update(&line[position..]);
        }
        self.pages.push(Page {
            width: frame.w,
            height: frame.h,
            points,
            areas: areas.to_vec(),
            probes: probes.to_vec(),
            pixels: hash.finalize().into(),
            language,
            turn,
        });
        Ok(())
    }
}

pub(crate) fn verify_redaction(
    bytes: &[u8],
    expected: &Expectations,
    reader: &dyn Reader,
    live: &dyn Fn() -> bool,
) -> Check<Coverage> {
    active(live)?;
    let pages = expected.pages.len();
    let regions = expected.pages.iter().map(|p| p.areas.len()).sum();
    require(
        (1..=60).contains(&pages)
            && pages == reader.count() as usize
            && regions > 0
            && !expected.private.is_empty(),
    )?;
    let pdf = structure::reopen(bytes, pages)?;
    let mut readback = visible::Readback::new(expected);
    for (i, page) in expected.pages.iter().enumerate() {
        active(live)?;
        let image = structure::pixels(&pdf, i, page)?;
        active(live)?;
        readback.check(reader, i, page, &image, live)?;
    }
    readback.finish()?;
    active(live)?;
    Ok(Coverage {
        pages,
        regions,
        kept: expected.retained.len(),
        checks: &[
            "structure",
            "history",
            "fields",
            "annotations",
            "layers",
            "metadata",
            "attachments",
            "extraction",
            "pixels",
            "rendering",
            "ocr",
        ],
    })
}
