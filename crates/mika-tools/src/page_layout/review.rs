//! Corrections and exports are scoped to the exact reviewed rendering.
use super::*;

impl PageCoverage {
    pub(super) fn arrange(&mut self) {
        let mut last = None;
        for page in &mut self.pages {
            let width = page.displayed_width();
            if page.status != Status::Read {
                last = None;
                continue;
            }
            last = classify(&mut page.rows, last, width);
        }
        self.validate()
    }
    fn validate(&mut self) {
        self.ready = self.total == self.pages.len() as u32 && self.pages.iter().all(Page::ready);
    }
    pub(crate) fn page(&self, page: u32) -> Result<&Page, Error> {
        self.pages
            .get(page.wrapping_sub(1) as usize)
            .ok_or(Error::Selection)
    }
    pub(crate) fn confirm(
        &mut self,
        page: u32,
        [r, c]: [usize; 2],
        text: &str,
    ) -> Result<(), Error> {
        let text = text.trim();
        if text.is_empty() || text.len() > 256 || text.chars().any(char::is_control) {
            return Err(Error::Invalid);
        }
        let total = self.pages.iter().map(Page::review_size).sum::<usize>();
        let p = self
            .pages
            .get_mut(page.wrapping_sub(1) as usize)
            .ok_or(Error::Selection)?;
        let row = p.rows.get_mut(r).ok_or(Error::Selection)?;
        let cell = row.cells.get_mut(c).ok_or(Error::Selection)?;
        if total + text.len() - cell.confirmed.as_ref().map_or(0, String::len) > MAX_TEXT {
            return Err(Error::ScanLimit);
        }
        cell.confirmed = Some(text.to_string());
        let header = row.header;
        row.verify();
        if let Some(expected) = p.layer_digest {
            let shown = p
                .rows
                .iter()
                .flat_map(|r| &r.cells)
                .map(|c| c.value().unwrap_or(&c.text))
                .collect::<String>();
            let digest: [u8; 32] = Sha256::digest(normalized(&shown)).into();
            p.layer = if expected == digest {
                TextLayer::Verified
            } else {
                TextLayer::Different
            };
        }
        if header {
            self.arrange();
        } else {
            self.validate();
        }
        Ok(())
    }
    pub(crate) fn export(&self, table: bool) -> Result<Vec<u8>, Error> {
        if !self.ready {
            return Err(Error::Incomplete);
        }
        let rows = self
            .pages
            .iter()
            .flat_map(|p| &p.rows)
            .filter(|r| !r.repeated);
        if !table {
            let mut out = String::new();
            for row in rows {
                out.push_str(
                    &row.cells
                        .iter()
                        .filter_map(|c| c.value())
                        .collect::<Vec<_>>()
                        .join("\t"),
                );
                out.push_str("\r\n")
            }
            return Ok(out.into_bytes());
        }
        let mut writer = csv::WriterBuilder::new()
            .delimiter(b';')
            .from_writer(vec![]);
        for row in rows.filter(|r| r.cells.len() > 1) {
            writer
                .write_record(row.cells.iter().filter_map(|c| c.value()).map(|v| {
                    if v.trim_start()
                        .starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠'])
                    {
                        format!("'{v}")
                    } else {
                        v.to_string()
                    }
                }))
                .map_err(|_| Error::Incomplete)?;
        }
        let bytes = writer.into_inner().map_err(|_| Error::Write)?;
        if bytes.is_empty() {
            return Err(Error::Missing);
        }
        Ok(bytes)
    }
}

#[derive(Serialize)]
pub struct ScanFragment {
    pub proof: Option<u64>,
    pub image: Fragment,
    pub reread: Option<String>,
}

impl PageCoverage {
    pub(crate) fn fragment(
        &mut self,
        reader: &dyn Reader,
        page: u32,
        at: Option<[usize; 2]>,
    ) -> Result<ScanFragment, Error> {
        self.proof = None;
        let current = self.page(page)?;
        let target = at
            .map(|[r, c]| {
                current
                    .rows
                    .get(r)
                    .and_then(|row| row.cells.get(c))
                    .ok_or(Error::Selection)
            })
            .transpose()?;
        let frame = current.aligned(reader)?;
        let image = frame
            .fragment(target.map(|c| c.area))
            .map_err(|_| Error::Invalid)?;
        let reread = target.filter(|c| c.suggestion.is_some()).and_then(|cell| {
            let a = cell.area;
            let pad = (a.h / 4).clamp(3, 12);
            let (x, y) = (a.x.saturating_sub(pad), a.y.saturating_sub(pad));
            let part = frame.crop(Rect {
                x,
                y,
                w: (a.x + a.w + pad).min(frame.w) - x,
                h: (a.y + a.h + pad).min(frame.h) - y,
            });
            let retry = reader.recognize(&part, current.language?).ok()?;
            let text = retry
                .words
                .into_iter()
                .map(|w| w.text)
                .collect::<Vec<_>>()
                .join(" ");
            (!text.is_empty() && text.len() <= 256 && !text.chars().any(char::is_control))
                .then_some(text)
        });
        self.proof = at.map(|cell| (revision(), page, cell));
        Ok(ScanFragment {
            image,
            proof: self.proof.map(|(id, ..)| id),
            reread,
        })
    }
    pub(crate) fn accept(&mut self, proof: u64, text: &str) -> Result<(), Error> {
        let (_, page, at) = self
            .proof
            .take()
            .filter(|(id, ..)| *id == proof)
            .ok_or(Error::Stale)?;
        if let Err(error) = self.confirm(page, at, text) {
            self.proof = Some((proof, page, at));
            return Err(error);
        }
        self.review = revision();
        Ok(())
    }
    pub(crate) fn replace(&mut self, page: Page) -> Result<(), Error> {
        let old = self.page(page.number)?;
        if !old.fingerprint.is_empty()
            && !page.fingerprint.is_empty()
            && old.fingerprint != page.fingerprint
        {
            return Err(Error::Changed);
        }
        let unchanged = || self.pages.iter().filter(|p| p.number != page.number);
        let cells = unchanged()
            .chain([&page])
            .flat_map(|p| &p.rows)
            .map(|r| r.cells.len())
            .sum::<usize>();
        let text = unchanged()
            .chain([&page])
            .map(Page::review_size)
            .sum::<usize>();
        if cells > MAX_CELLS || text > MAX_TEXT {
            return Err(Error::Many);
        }
        let index = page.number as usize - 1;
        self.pages[index] = page;
        self.arrange();
        self.review = revision();
        self.proof = None;
        Ok(())
    }
}

/// Only a cell that the user explicitly checked against a crop may be
/// offered by the PDF editor. Keep the original transcription beside it.
#[derive(Clone, Serialize)]
pub struct Approved {
    pub file: usize,
    pub page: u32,
    pub row: usize,
    pub column: usize,
    pub value: String,
    pub compact: Option<String>,
}
fn compact_digits(value: &str) -> Option<String> {
    let text = ["₽", "руб.", "руб", "RUB"]
        .iter()
        .find_map(|unit| value.strip_suffix(unit))
        .unwrap_or(value)
        .trim();
    let mut chunks = text.split_whitespace();
    let first = chunks.next()?;
    if !first.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut out = first.to_owned();
    for part in chunks {
        if first.len() > 3 || part.len() != 3 || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        out.push_str(part)
    }
    (out != value).then_some(out)
}
impl PageCoverage {
    pub(crate) fn approved(&self) -> Result<Vec<Approved>, Error> {
        if !self.ready {
            return Err(Error::ScanIncomplete);
        }
        let mut cells = vec![];
        for p in &self.pages {
            for (row, r) in p
                .rows
                .iter()
                .enumerate()
                .filter(|(_, r)| !r.repeated && !r.header)
            {
                for (column, cell) in r.cells.iter().enumerate() {
                    if let Some(value) = &cell.confirmed {
                        if cells.len() >= 256 {
                            return Err(Error::PdfLimit);
                        }
                        cells.push(Approved {
                            file: self.file,
                            page: p.number,
                            row: row + 1,
                            column: column + 1,
                            value: value.clone(),
                            compact: compact_digits(value),
                        });
                    }
                }
            }
        }
        Ok(cells)
    }
}
