//! One native document session. Only the pickers supply paths. Every button
//! refers to the current selection by slot, never by a name from the webview.
use crate::{
    document_anchor::{Matches, Passage, Sources},
    document_probe::{Limits, ReadCoverage, Skip},
    workbook::{assess, Inspection, Mismatch, Period, Report, SourceRow},
};
use mika_core::{
    document_scope::{DocumentPick, DocumentScope},
    work_order::OrderContext,
};
use serde::Serialize;
use std::path::{Path, PathBuf};
use tokio_util::sync::CancellationToken;
mod bundle;
mod compare;
pub use bundle::{verify_output, BundleSaved, BundleView, History};
pub use compare::{ComparedCopy, Comparison};
mod legacy;
pub use legacy::ImportPreview;
mod monthly;
mod pdf;
pub use pdf::{PdfRequest, PdfView};
mod prepare;
mod redact;
pub use redact::{RedactRequest, RedactView};
pub(crate) mod save;
mod scan;
pub use scan::{ScanRequest, ScanView};
mod word;
pub use prepare::{Revision, Table};
pub use save::Saved;
pub use word::{Choice, WordPreview};
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Error {
    Stopped,
    Busy,
    Cancelled,
    Selection,
    Many,
    Changed,
    Unreadable,
    Missing,
    Destination,
    BundleConflict,
    CheckFirst,
    Receipt,
    Incomplete,
    Cover,
    SelectionChanged,
    OutputChanged,
    OpenFailed,
    PdfProtected,
    PdfPage,
    PdfOverflow,
    PdfRequired,
    PdfForm,
    PdfValue,
    PdfCheck,
    PdfCollision,
    PdfSignature,
    PdfBookmark,
    PdfActive,
    PdfLimit,
    RedactBlocked,
    RedactOcr,
    RedactResidual,
    RedactKept,
    RedactSelection,
    RedactLimit,
    RedactName,
    ScanIncomplete,
    ScanLimit,
    ScanValue,
    Write,
    Invalid,
    WrongRegion,
    NoMatch,
    Stale,
    #[serde(untagged)]
    Book(Mismatch),
    #[serde(untagged)]
    Csv(crate::csv_document::CsvError),
    #[serde(untagged)]
    Text(crate::text_document::TextError),
    #[serde(untagged)]
    Compose(crate::report_content::ComposeError),
    #[serde(untagged)]
    Import(crate::document_import::Error),
    #[serde(untagged)]
    Compare(crate::document_compare::Error),
}
impl From<Skip> for Error {
    fn from(reason: Skip) -> Self {
        match reason {
            Skip::Revoked => Self::Stopped,
            Skip::Changed => Self::Changed,
            Skip::NoText => Self::NoMatch,
            Skip::NotSelected => Self::Selection,
            Skip::UnitLimit => Self::Many,
            _ => Self::Unreadable,
        }
    }
}
impl From<Mismatch> for Error {
    fn from(reason: Mismatch) -> Self {
        match reason {
            Mismatch::Revision => Self::Changed,
            _ => Self::Book(reason),
        }
    }
}
type Result<T> = std::result::Result<T, Error>;

#[derive(Serialize)]
pub struct View {
    pub id: u64,
    pub files: Vec<ReadCoverage>,
    pub review: Option<Inspection>,
    pub replaced: Vec<SourceRow>,
}
pub struct Desk {
    order: OrderContext,
    stop: CancellationToken,
    sources: Sources,
    review: Option<Inspection>,
    replaced: Vec<SourceRow>,
    sheet: Option<Saved>,
    pending: Option<prepare::Prepared>,
    comparison: Option<compare::Binding>,
    redaction: Option<redact::State>,
    scan: Option<crate::page_layout::PageCoverage>,
    staged: Option<bundle::Staged>,
}
impl Desk {
    pub fn open(order: OrderContext, files: Vec<PathBuf>) -> Result<Self> {
        Self::start(order, files, CancellationToken::new())
    }
    pub fn start(
        order: OrderContext,
        files: Vec<PathBuf>,
        stop: CancellationToken,
    ) -> Result<Self> {
        let picks = files.into_iter().map(DocumentPick::file).collect();
        let sources = select(&order, picks, stop.clone())?;
        Ok(Self {
            order,
            stop,
            sources,
            review: None,
            replaced: vec![],
            sheet: None,
            pending: None,
            comparison: None,
            redaction: None,
            scan: None,
            staged: None,
        })
    }
    pub fn id(&self) -> u64 {
        self.sources.scope().id()
    }
    pub fn live(&self) -> bool {
        self.sources.scope().active() && self.order.is_live()
    }
    pub fn close(&self) {
        if let Some(extra) = &self.staged {
            extra.revoke()
        }
        self.sources.scope().revoke()
    }
    pub fn state(&self) -> Result<View> {
        if !self.live() {
            return Err(Error::Stopped);
        }
        let mut files = self.sources.coverage()?;
        for (index, file) in files.iter_mut().enumerate() {
            if let Some(v) = &mut file.version {
                v.truncate(12)
            }
            if self.review.as_ref().is_some_and(|r| r.template == index) {
                file.role = Some(mika_core::document_scope::DocumentRole::Template);
            }
        }
        Ok(View {
            id: self.id(),
            files,
            review: self.review.clone(),
            replaced: self.replaced.clone(),
        })
    }
    pub fn search(&self, query: &str) -> Result<Matches> {
        Ok(self.sources.search(query)?)
    }
    pub fn excerpt(&self, file: usize, piece: usize, query: &str) -> Result<Passage> {
        Ok(self.sources.read(file, piece, query)?)
    }
    pub fn cell(&self, file: usize, address: &str) -> Result<Passage> {
        let review = self.review.as_ref().ok_or(Error::Missing)?;
        if !matches!(address, "A4" | "B4" | "C4") || file == review.template {
            return Err(Error::Selection);
        }
        let key = self.sources.exact(file, &format!("Данные!{address}"))?;
        Ok(self.sources.reveal(&key)?)
    }
    pub fn assess(&mut self, template: usize, month: &str) -> Result<Inspection> {
        self.scan = None;
        self.comparison = None;
        self.staged = None;
        self.pending = None;
        self.redaction = None;
        let period = Period::parse(month).ok_or(Error::Invalid)?;
        let previous = self.review.take();
        if previous.is_none_or(|p| p.template != template || p.period != month) {
            self.replaced.clear();
            self.sheet = None
        }
        let review = assess(&self.sources, template, period)?;
        self.review = Some(review.clone());
        Ok(review)
    }
    /// Re-read only against the original version stamps. Never silently
    /// accept a replacement just because a file kept its name.
    pub fn refresh(&mut self) -> Result<View> {
        self.comparison = None;
        self.staged = None;
        let last = self.review.as_ref().ok_or(Error::Missing)?;
        let mut next = assess(
            &self.sources,
            last.template,
            Period::parse(&last.period).ok_or(Error::Invalid)?,
        )?;
        if next.issues.iter().any(|i| i.reason == Mismatch::Revision) {
            next.issues.retain(|i| i.reason != Mismatch::Missing);
        }
        self.review = Some(next);
        self.state()
    }
    pub fn replace(&mut self, file: usize, path: PathBuf) -> Result<View> {
        if !self.live() {
            return Err(Error::Stopped);
        }
        let initial = self.review.as_ref().ok_or(Error::Missing)?;
        if !initial.rows.iter().any(|v| v.file == file)
            && !initial.issues.iter().any(|v| v.file == file)
        {
            return Err(Error::Selection);
        }
        let before = self.sources.coverage()?;
        let mut picks = self.sources.scope().picks().to_vec();
        *picks.get_mut(file).ok_or(Error::Selection)? = DocumentPick::file(path);
        let trial = select(&self.order, picks, self.stop.clone())?;
        let after = trial.coverage()?;
        for (i, (a, b)) in before.iter().zip(&after).enumerate() {
            if i != file && a.version != b.version {
                return Err(Error::Changed);
            }
        }
        let period = Period::parse(&initial.period).ok_or(Error::Invalid)?;
        let next = assess(&trial, initial.template, period)?;
        if let Some(old) = initial.rows.iter().find(|r| r.file == file) {
            let candidate = next
                .rows
                .iter()
                .find(|r| r.file == file)
                .ok_or(Error::Unreadable)?;
            if candidate.region != old.region {
                return Err(Error::WrongRegion);
            }
        }
        if let Some(i) = next.issues.iter().find(|v| v.file == file) {
            return Err(i.reason.into());
        }
        if !self.live() || !trial.scope().active() {
            return Err(Error::Stopped);
        }
        if initial
            .issues
            .iter()
            .any(|i| i.file == file && i.reason == Mismatch::Period)
        {
            if let Some(v) = initial.rows.iter().find(|r| r.file == file) {
                self.replaced.push(v.clone())
            }
        }
        self.close();
        self.comparison = None;
        self.staged = None;
        self.pending = None;
        self.redaction = None;
        self.sources = trial;
        self.scan = None;
        self.review = Some(next);
        self.sheet = None;
        self.state()
    }
    fn report(&self) -> Result<Report> {
        if !self.live() {
            return Err(Error::Stopped);
        }
        let r = self
            .review
            .as_ref()
            .filter(|r| r.totals.is_some() && r.issues.is_empty())
            .ok_or(Error::Missing)?;
        Ok(Report::build(
            &self.sources,
            r.template,
            Period::parse(&r.period).ok_or(Error::Invalid)?,
        )?)
    }
    pub fn save_sheet(&mut self, path: &Path) -> Result<Saved> {
        if self.sheet.is_some() {
            return Err(Error::Stale);
        }
        let report = self.report()?;
        let bytes = report.xlsx(&self.sources)?;
        let saved = save::fresh(path, "xlsx", &bytes, |contents| {
            report.verify_xlsx(&self.sources, contents)?;
            if !self.live() {
                return Err(Error::Stopped);
            }
            Ok(())
        })?;
        self.sheet = Some(saved.clone());
        Ok(saved)
    }
}
impl Drop for Desk {
    fn drop(&mut self) {
        self.close()
    }
}
fn select(
    order: &OrderContext,
    picks: Vec<DocumentPick>,
    stop: CancellationToken,
) -> Result<Sources> {
    if stop.is_cancelled() || !order.is_live() {
        return Err(Error::Stopped);
    }
    if picks.is_empty() {
        return Err(Error::Cancelled);
    }
    if picks.len() > 12 {
        return Err(Error::Many);
    }
    let scope = DocumentScope::select(order.clone(), picks)
        .ok_or(Error::Stopped)?
        .while_selected(move || !stop.is_cancelled());
    let mut sources = Sources::open(
        scope,
        Limits {
            units: 25_000,
            characters: 500_000,
            ..Limits::default()
        },
    )?;
    sources.stamp_imports()?;
    Ok(sources)
}
