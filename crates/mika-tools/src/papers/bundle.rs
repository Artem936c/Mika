//! Exactly four new, reviewed files. Native code owns the selection, bytes,
//! and optional reference files. IPC receives no paths, hashes or write API.
use super::*;
use crate::{
    presentation::{self, Deck},
    report_content::{Region, Sales},
    report_pdf,
    word_document::{self, Outline},
};
use mika_core::document_bundle::{Claims, Format};
use std::sync::atomic::{AtomicU64, Ordering};
mod publish;
mod reconcile;
pub use reconcile::{verify_output, History};
mod scratch;
#[cfg(test)]
mod tests;
mod validate;
pub use publish::BundleSaved;
type Four = [Vec<u8>; 4];

#[derive(Serialize)]
pub struct Document {
    pub name: &'static str,
    pub kind: Format,
    pub bytes: usize,
}

#[derive(Serialize)]
pub struct BundleView {
    pub ticket: u64,
    pub folder: String,
    pub documents: Vec<Document>,
    pub kopecks: i64,
    pub delta: i64,
    pub outline: Outline,
    pub deck: Deck,
    pub templates: Vec<String>,
}

pub(super) struct Staged {
    ticket: u64,
    report: Report,
    templates: Option<Sources>,
    sales: Sales,
    content: Four,
    claims: Option<Claims>,
    saved: Option<publish::Published>,
}
impl Drop for Staged {
    fn drop(&mut self) {
        self.revoke()
    }
}

impl Staged {
    pub(super) fn revoke(&self) {
        if let Some(t) = &self.templates {
            t.scope().revoke()
        }
    }
    fn folder(&self) -> String {
        format!("Продажи {}", self.report.period().iso())
    }
    fn verify_inputs(&self, sources: &Sources) -> Result<()> {
        self.report.validate(sources)?;
        if let Some(extra) = &self.templates {
            for i in 0..extra.scope().picks().len() {
                extra
                    .bytes(i, 12_000_000)
                    .map_err(|_| Error::SelectionChanged)?;
            }
        }
        if !sources.scope().active() {
            return Err(Error::Stopped);
        }
        Ok(())
    }
    fn inspect(&mut self, sources: &Sources) -> Result<BundleView> {
        self.claims = None;
        self.verify_inputs(sources)?;
        let outline = Outline::sales(&self.sales)?;
        let deck = presentation::read_slides(&self.content[2], &self.sales)?;
        if deck.correction.is_none() {
            let (claims, read) = self.read(sources, &self.content)?;
            self.check(sources, &claims, &read)?;
            self.claims = Some(claims)
        }
        let templates = self
            .templates
            .as_ref()
            .map(Sources::coverage)
            .transpose()?
            .unwrap_or_default()
            .into_iter()
            .map(|v| v.name)
            .collect();
        let documents = Format::ALL
            .into_iter()
            .zip(&self.content)
            .map(|(kind, b)| Document {
                name: kind.name(),
                kind,
                bytes: b.len(),
            })
            .collect();
        self.verify_inputs(sources)?;
        static NEXT: AtomicU64 = AtomicU64::new(1);
        self.ticket = NEXT.fetch_add(1, Ordering::Relaxed);
        Ok(BundleView {
            ticket: self.ticket,
            folder: self.folder(),
            documents,
            kopecks: self.sales.total,
            delta: self.sales.delta,
            outline,
            deck,
            templates,
        })
    }
}

impl Desk {
    fn bundle_facts(&self) -> Result<(Sales, Report)> {
        let report = self.report()?;
        let (year, month) = report.period().parts();
        let region = |r: &SourceRow| Region {
            name: r.region.clone(),
            date: r.date.clone(),
            kopecks: r.kopecks,
            file: r.file,
        };
        let sales = Sales {
            year,
            month,
            lines: report.rows().iter().map(region).collect(),
            exclusions: self.replaced.iter().map(region).collect(),
            total: report.totals().kopecks,
            delta: report.totals().delta,
        };
        sales.validate()?;
        Ok((sales, report))
    }
    pub fn stage_bundle(&mut self, templates: Vec<PathBuf>) -> Result<BundleView> {
        self.forget_copy();
        let (sales, report) = self.bundle_facts()?;
        if templates.len() > 2 {
            return Err(Error::Selection);
        }
        let templates = if templates.is_empty() {
            None
        } else {
            let picks = templates.into_iter().map(DocumentPick::file).collect();
            Some(select(&self.order, picks, self.stop.clone())?)
        };
        let (mut word, mut slides) = (None, None);
        if let Some(t) = &templates {
            for i in 0..t.scope().picks().len() {
                let path = t.path(i)?;
                match path
                    .extension()
                    .and_then(|v| v.to_str())
                    .unwrap_or_default()
                    .to_ascii_lowercase()
                    .as_str()
                {
                    "docx" if word.is_none() => word = Some(t.bytes(i, 12_000_000)?),
                    "pptx" if slides.is_none() => slides = Some(t.bytes(i, 6_000_000)?),
                    _ => return Err(Error::Selection),
                }
            }
        }
        let book = report.xlsx(&self.sources)?;
        let outline = Outline::sales(&sales)?;
        let doc = word_document::compose_word(&outline, word.as_deref())?;
        if !self.live() {
            return Err(Error::Stopped);
        }
        let deck = match slides {
            Some(bytes) => {
                presentation::read_slides(&bytes, &sales)?;
                bytes
            }
            None => presentation::build_slides(&sales, &[sales.summary()?, sales.note()])?,
        };
        let pdf = report_pdf::export_word(&doc, &outline)?;
        let mut draft = Staged {
            ticket: 0,
            report,
            templates,
            sales,
            content: [book, doc, deck, pdf],
            claims: None,
            saved: None,
        };
        let view = draft.inspect(&self.sources)?;
        self.staged = Some(draft);
        Ok(view)
    }
    pub fn correct_bundle(&mut self, ticket: u64) -> Result<BundleView> {
        let draft = self
            .staged
            .as_mut()
            .filter(|v| v.ticket == ticket && v.saved.is_none())
            .ok_or(Error::Stale)?;
        draft.verify_inputs(&self.sources)?;
        let correction = presentation::read_slides(&draft.content[2], &draft.sales)?
            .correction
            .ok_or(Error::Cover)?;
        draft.content[2] = presentation::fix_cover(&draft.content[2], &draft.sales, &correction)?;
        draft.inspect(&self.sources)
    }
    pub fn bundle_ready(&self, ticket: u64) -> Result<()> {
        let draft = self
            .staged
            .as_ref()
            .filter(|v| v.ticket == ticket)
            .ok_or(Error::Stale)?;
        if draft.claims.is_none() {
            return Err(Error::Cover);
        }
        draft.verify_inputs(&self.sources)
    }
}
