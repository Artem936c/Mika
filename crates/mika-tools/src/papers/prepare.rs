//! Only a completed preview can authorize its exact bytes for one save.
use super::*;
use crate::{
    csv_document::{preview_import, sniff, CsvError, Dialect, Guess, Schema, TypedPreview},
    text_document::{detect, preview_text, Charset, Detection, Document, TextError},
};
use std::sync::atomic::{AtomicU64, Ordering};
const MAX: u64 = 1_500_000;

impl From<TextError> for Error {
    fn from(e: TextError) -> Self {
        Self::Text(e)
    }
}
impl From<CsvError> for Error {
    fn from(e: CsvError) -> Self {
        Self::Csv(e)
    }
}

#[derive(Serialize)]
pub struct Table {
    pub ticket: Option<u64>,
    pub sheet: TypedPreview,
}
#[derive(Serialize)]
pub struct Revision {
    pub ticket: u64,
    pub before: String,
    pub after: String,
}

pub(super) struct Prepared {
    id: u64,
    files: Vec<usize>,
    extension: String,
    bytes: Vec<u8>,
    protection: Option<redact::Protection>,
}
impl Desk {
    fn input(&self, file: usize) -> Result<(Vec<u8>, String)> {
        let path = self.sources.path(file)?;
        let ext = path
            .extension()
            .and_then(|v| v.to_str())
            .ok_or(Error::Selection)?
            .to_ascii_lowercase();
        if !matches!(ext.as_str(), "txt" | "md" | "markdown" | "csv") {
            return Err(Error::Selection);
        }
        Ok((self.sources.bytes(file, MAX)?, ext))
    }
    fn csv(&self, file: usize) -> Result<Vec<u8>> {
        let (data, ext) = self.input(file)?;
        if ext != "csv" {
            return Err(Error::Selection);
        }
        Ok(data)
    }
    pub fn csv_guess(&mut self, file: usize) -> Result<Guess> {
        self.pending = None;
        Ok(sniff(&self.csv(file)?)?)
    }
    pub fn csv_sample(&mut self, file: usize, dialect: Dialect) -> Result<Table> {
        self.pending = None;
        let mut sheet = preview_import(&self.csv(file)?, dialect, Schema::default())?;
        sheet.rows.truncate(3);
        Ok(Table {
            ticket: None,
            sheet,
        })
    }
    pub fn csv_review(&mut self, file: usize, dialect: Dialect, schema: Schema) -> Result<Table> {
        self.pending = None;
        let raw = self.csv(file)?;
        let sheet = preview_import(&raw, dialect, schema)?;
        let ticket = if sheet.ready() {
            Some(self.prepare(file, "xlsx", sheet.xlsx()?)?)
        } else {
            None
        };
        Ok(Table { ticket, sheet })
    }
    pub fn text_guess(&mut self, file: usize) -> Result<Detection> {
        self.pending = None;
        let (bytes, ext) = self.input(file)?;
        if ext == "csv" {
            return Err(Error::Selection);
        }
        Ok(detect(&bytes)?)
    }
    pub fn text_view(&mut self, file: usize, charset: Charset) -> Result<Document> {
        self.pending = None;
        let (bytes, ext) = self.input(file)?;
        if ext == "csv" {
            return Err(Error::Selection);
        }
        Ok(preview_text(&bytes, charset, ext != "txt")?)
    }
    pub fn text_change(
        &mut self,
        file: usize,
        charset: Charset,
        start: usize,
        replacement: &str,
    ) -> Result<Revision> {
        let doc = self.text_view(file, charset)?;
        let before = doc.content(start)?;
        let patched = doc.patch(start, replacement)?;
        let after = preview_text(&patched, charset, doc.markdown)?.content(start)?;
        let (_, ext) = self.input(file)?;
        let ticket = self.prepare(file, &ext, patched)?;
        Ok(Revision {
            before,
            after,
            ticket,
        })
    }
    pub fn forget_copy(&mut self) {
        self.staged = None;
        self.comparison = None;
        self.redaction = None;
        self.scan = None;
        self.pending = None
    }
    pub(super) fn prepare(&mut self, file: usize, extension: &str, bytes: Vec<u8>) -> Result<u64> {
        self.prepare_inputs(vec![file], extension, bytes)
    }
    pub(super) fn prepare_inputs(
        &mut self,
        files: Vec<usize>,
        extension: &str,
        bytes: Vec<u8>,
    ) -> Result<u64> {
        if !self.live() {
            return Err(Error::Stopped);
        }
        if files.is_empty() || files.len() > 12 {
            return Err(Error::Selection);
        }
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        self.comparison = None;
        self.redaction = None;
        self.pending = Some(Prepared {
            id,
            files,
            extension: extension.into(),
            bytes,
            protection: None,
        });
        Ok(id)
    }
    pub(super) fn protected_copy(
        &mut self,
        files: Vec<usize>,
        extension: &str,
        bytes: Vec<u8>,
        policy: redact::Protection,
    ) -> Result<u64> {
        let ticket = self.prepare_inputs(files, extension, bytes)?;
        self.pending.as_mut().ok_or(Error::Missing)?.protection = Some(policy);
        Ok(ticket)
    }
    fn copy(&self, ticket: u64) -> Result<&Prepared> {
        if !self.live() {
            return Err(Error::Stopped);
        }
        self.pending
            .as_ref()
            .filter(|copy| copy.id == ticket)
            .ok_or(Error::Missing)
    }
    pub fn copy_extension(&self, ticket: u64) -> Result<&str> {
        Ok(&self.copy(ticket)?.extension)
    }
    pub(super) fn recheck_copy(&self, ticket: u64) -> Result<()> {
        use mika_core::document_scope::Format;
        let copy = self.copy(ticket)?;
        for &file in &copy.files {
            let bound = match Format::of(self.sources.path(file)?) {
                source @ (Format::Pdf | Format::Image) => {
                    source.max_bytes().ok_or(Error::Selection)?
                }
                Format::NeedsImport => crate::document_import::MAX_INPUT,
                _ if copy.extension == "docx" => 12_000_000,
                _ => MAX,
            };
            self.sources.bytes(file, bound)?;
        }
        if !self.live() {
            return Err(Error::Stopped);
        }
        Ok(())
    }
    pub(super) fn prepared_pdf(&self, ticket: u64) -> Result<(Vec<u8>, Vec<usize>)> {
        self.recheck_copy(ticket)?;
        let copy = self.copy(ticket)?;
        if copy.extension != "pdf" {
            return Err(Error::Selection);
        }
        Ok((copy.bytes.clone(), copy.files.clone()))
    }
    pub fn save_prepared(&mut self, ticket: u64, path: &Path) -> Result<Saved> {
        self.recheck_copy(ticket)?;
        let copy = self.copy(ticket)?;
        if let Some(policy) = &copy.protection {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or(Error::Destination)?;
            if !policy.names.allows_name(name) {
                return Err(Error::RedactName);
            }
        }
        let saved = save::fresh(path, &copy.extension, &copy.bytes, |_| {
            self.recheck_copy(ticket)
        })?;
        if let Some(copy) = self.pending.take() {
            if let Some(protection) = copy.protection.filter(|_| copy.extension == "pdf") {
                self.redaction = Some(redact::State::Saved {
                    ticket,
                    files: copy.files,
                    protection,
                })
            }
        }
        Ok(saved)
    }
}
