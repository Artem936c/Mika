use super::*;
use crate::page_layout::{self, pdf::Pdf, Language, PageCoverage, Reader, ScanFragment};
use mika_core::document_scope::Format;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum ScanRequest {
    Read {
        file: usize,
    },
    Fragment {
        review: u64,
        page: u32,
        at: Option<[usize; 2]>,
    },
    Retry {
        review: u64,
        page: u32,
        language: Option<Language>,
        turn: u16,
    },
    Accept {
        review: u64,
        proof: u64,
        value: String,
    },
    Export {
        review: u64,
        table: bool,
    },
}
#[derive(Serialize)]
#[serde(untagged)]
pub enum ScanView {
    Pages(PageCoverage),
    Fragment(ScanFragment),
    Copy(u64),
}

fn scan_error(reason: Skip) -> Error {
    match reason {
        Skip::Protected => Error::PdfProtected,
        Skip::ByteLimit | Skip::UnitLimit => Error::ScanLimit,
        _ => reason.into(),
    }
}

impl Desk {
    pub(super) fn scan_input(&self, file: usize) -> Result<(Vec<u8>, bool)> {
        let kind = Format::of(self.sources.path(file)?);
        if !matches!(kind, Format::Pdf | Format::Image) {
            return Err(Error::Selection);
        }
        let bytes = self
            .sources
            .bytes(file, kind.max_bytes().ok_or(Error::Selection)?)
            .map_err(scan_error)?;
        Ok((bytes, kind == Format::Pdf))
    }
    pub(super) fn active_scan(&self, review: u64) -> Result<&PageCoverage> {
        self.scan
            .as_ref()
            .filter(|p| p.review == review)
            .ok_or(Error::Stale)
    }
    fn revisit<T: Send + 'static>(
        &mut self,
        review: u64,
        job: impl FnOnce(&mut PageCoverage, &dyn Reader, Option<&Pdf>, &DocumentScope) -> Result<T>
            + Send
            + 'static,
    ) -> Result<T> {
        let mut scan = self.active_scan(review)?.clone();
        let (bytes, is_pdf) = self.scan_input(scan.file)?;
        let scope = self.sources.scope().clone();
        let (scan, result) = page_layout::with_reader(bytes, is_pdf, move |reader, pdf| {
            if !scope.active() {
                return Err(Error::Stopped);
            }
            if reader.count() != scan.total {
                return Err(Error::Changed);
            }
            let result = job(&mut scan, reader, pdf, &scope)?;
            Ok((scan, result))
        })?;
        self.scan_input(scan.file)?;
        self.scan = Some(scan);
        Ok(result)
    }
    pub fn scan(&mut self, request: ScanRequest) -> Result<ScanView> {
        if !self.live() {
            return Err(Error::Stopped);
        }
        self.pending = None;
        self.redaction = None;
        match request {
            ScanRequest::Read { file } => {
                self.scan = None;
                let scan = self.sources.scan(file).map_err(scan_error)?;
                self.scan = Some(scan);
            }
            ScanRequest::Fragment { review, page, at } => {
                let image = self.revisit(review, move |scan, reader, _, _| {
                    scan.fragment(reader, page, at)
                })?;
                return Ok(ScanView::Fragment(image));
            }
            ScanRequest::Retry {
                review,
                page,
                turn,
                language,
            } => {
                if !matches!(turn, 0 | 90 | 180 | 270) {
                    return Err(Error::ScanValue);
                }
                self.revisit(review, move |scan, reader, pdf, scope| {
                    scan.page(page)?;
                    let next = page_layout::inspect(
                        reader,
                        pdf,
                        page as usize - 1,
                        language,
                        Some(turn),
                        &|| scope.active(),
                    )?;
                    scan.replace(next).map_err(|e| {
                        if e == Error::Many {
                            Error::ScanLimit
                        } else {
                            e
                        }
                    })
                })?;
            }
            ScanRequest::Accept {
                review,
                proof,
                value,
            } => {
                let file = self.active_scan(review)?.file;
                self.scan_input(file)?;
                self.scan
                    .as_mut()
                    .ok_or(Error::Stale)?
                    .accept(proof, &value)
                    .map_err(|e| {
                        if e == Error::Invalid {
                            Error::ScanValue
                        } else {
                            e
                        }
                    })?;
            }
            ScanRequest::Export { review, table } => {
                let scan = self.active_scan(review)?;
                self.scan_input(scan.file)?;
                let bytes = scan.export(table).map_err(|_| Error::ScanIncomplete)?;
                return Ok(ScanView::Copy(self.prepare(
                    scan.file,
                    if table { "csv" } else { "txt" },
                    bytes,
                )?));
            }
        }
        if !self.live() {
            return Err(Error::Stopped);
        }
        Ok(ScanView::Pages(self.scan.clone().ok_or(Error::Stale)?))
    }
}
