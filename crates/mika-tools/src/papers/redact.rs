//! Redaction lives only in this document scope. A handoff spends its
//! original preparation ticket. A failed verifier has no output path.
use super::*;
use crate::{
    page_layout::{self, pdf::Pdf, Fragment, Reader},
    pdf_pages::check_for_removal,
    pdf_redact::{self, Extra, Inspection, Plan, Summary},
    pdf_verify::{verify_redaction, Coverage, NameGuard},
};
use serde::Deserialize;
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Source {
    File { file: usize },
    Draft { ticket: u64 },
}
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum RedactRequest {
    Read {
        source: Source,
    },
    Find {
        review: u64,
        remove: Vec<String>,
        keep: Vec<String>,
    },
    Page {
        review: u64,
        page: u32,
        plan: Option<u64>,
    },
    Verify {
        plan: u64,
        extra: Vec<Extra>,
    },
    Report {
        ticket: u64,
    },
}
#[derive(Serialize)]
#[serde(untagged)]
pub enum RedactView {
    Summary(Summary),
    Proposal(Plan),
    Image(Fragment),
    Checked { ticket: u64, coverage: Coverage },
    Report(u64),
}

#[derive(Clone)]
pub(super) struct Protection {
    pub names: NameGuard,
    pub coverage: Coverage,
}
pub(super) enum State {
    Checking(Box<Review>),
    Saved {
        ticket: u64,
        files: Vec<usize>,
        protection: Protection,
    },
}
pub(super) struct Review {
    files: Vec<usize>,
    draft: Option<Vec<u8>>,
    inspection: Arc<Inspection>,
    plan: Option<Plan>,
    viewed: Vec<bool>,
}
impl Review {
    fn data(&self, desk: &Desk) -> Result<Vec<u8>> {
        if let Some(draft) = &self.draft {
            desk.check_versions(&self.files)?;
            Ok(draft.clone())
        } else {
            desk.pdf_input(self.files[0])
        }
    }
}

pub(super) trait Engine {
    fn read<T: Send + 'static>(
        &self,
        bytes: Vec<u8>,
        job: impl FnOnce(&dyn Reader, &Pdf) -> Result<T> + Send + 'static,
    ) -> Result<T>;
}
struct Native;
impl Engine for Native {
    fn read<T: Send + 'static>(
        &self,
        bytes: Vec<u8>,
        job: impl FnOnce(&dyn Reader, &Pdf) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        page_layout::with_reader(bytes, true, move |reader, pdf| {
            job(reader, pdf.ok_or(Error::Unreadable)?)
        })
    }
}

impl Desk {
    fn check_versions(&self, files: &[usize]) -> Result<()> {
        for &file in files {
            self.scan_input(file)?;
        }
        if !self.live() {
            return Err(Error::Stopped);
        }
        Ok(())
    }
    fn redaction_review(&self) -> Result<&Review> {
        match &self.redaction {
            Some(State::Checking(review)) => Ok(review),
            _ => Err(Error::Stale),
        }
    }
    fn begin_removal(&mut self, source: Source, engine: &impl Engine) -> Result<RedactView> {
        let draft = matches!(source, Source::Draft { .. });
        let input = match source {
            Source::File { file } => self.pdf_input(file).map(|data| (data, vec![file])),
            Source::Draft { ticket } => self.prepared_pdf(ticket),
        };
        self.forget_copy();
        let (bytes, files) = input?;
        check_for_removal(&Pdf::open(&bytes)?)?;
        let draft = draft.then(|| bytes.clone());
        let scope = self.sources.scope().clone();
        let data = engine.read(bytes, move |reader, pdf| {
            pdf_redact::inspect(pdf, reader, &|| scope.active())
        })?;
        self.check_versions(&files)?;
        let summary = data.summary.clone();
        self.redaction = Some(State::Checking(Box::new(Review {
            files,
            draft,
            inspection: Arc::new(data),
            plan: None,
            viewed: vec![false; summary.pages],
        })));
        Ok(RedactView::Summary(summary))
    }
    fn review_page(
        &mut self,
        review: u64,
        page: u32,
        plan: Option<u64>,
        engine: &impl Engine,
    ) -> Result<RedactView> {
        let state = self.redaction_review()?;
        if state.inspection.summary.review != review || state.plan.as_ref().map(|p| p.id) != plan {
            return Err(Error::Stale);
        }
        let index = page.checked_sub(1).ok_or(Error::PdfPage)? as usize;
        let inspection = state.inspection.clone();
        let frame = engine.read(state.data(self)?, move |reader, _| {
            inspection
                .frame(index, reader)?
                .fragment(None)
                .map_err(|_| Error::Unreadable)
        })?;
        self.check_versions(&state.files)?;
        if let Some(State::Checking(state)) = &mut self.redaction {
            state.viewed[index] = true;
        }
        Ok(RedactView::Image(frame))
    }
    fn verify_removal(
        &mut self,
        id: u64,
        extra: Vec<Extra>,
        engine: &impl Engine,
    ) -> Result<RedactView> {
        let state = self.redaction_review()?;
        let plan = state
            .plan
            .as_ref()
            .filter(|p| p.id == id)
            .ok_or(Error::Stale)?
            .clone();
        if !state.viewed.iter().all(|b| *b) {
            return Err(Error::CheckFirst);
        }
        let scope = self.sources.scope().clone();
        let inspection = state.inspection.clone();
        let candidate = engine.read(state.data(self)?, move |reader, _| {
            pdf_redact::redact_copy(&inspection, &plan, &extra, reader, &|| scope.active())
        })?;
        self.check_versions(&state.files)?;
        let files = state.files.clone();
        let scope = self.sources.scope().clone();
        let names = candidate.expectations.name_guard();
        // A new reader receives only the rebuilt bytes. No source images or
        // text fragments can be substituted for inspecting the delivered PDF.
        let (bytes, coverage) = engine.read(candidate.bytes.clone(), move |proof, _| {
            let report =
                verify_redaction(&candidate.bytes, &candidate.expectations, proof, &|| {
                    scope.active()
                })?;
            Ok((candidate.bytes, report))
        })?;
        self.check_versions(&files)?;
        let policy = Protection {
            names,
            coverage: coverage.clone(),
        };
        let ticket = self.protected_copy(files, "pdf", bytes, policy)?;
        Ok(RedactView::Checked { ticket, coverage })
    }
    pub fn redact(&mut self, request: RedactRequest) -> Result<RedactView> {
        self.redact_with(request, &Native)
    }
    pub(super) fn redact_with(
        &mut self,
        request: RedactRequest,
        engine: &impl Engine,
    ) -> Result<RedactView> {
        if !self.live() {
            return Err(Error::Stopped);
        }
        match request {
            RedactRequest::Read { source } => self.begin_removal(source, engine),
            RedactRequest::Page { review, page, plan } => {
                self.review_page(review, page, plan, engine)
            }
            RedactRequest::Find {
                review,
                remove,
                keep,
            } => {
                let state = self.redaction_review()?;
                self.check_versions(&state.files)?;
                let Some(State::Checking(state)) = &mut self.redaction else {
                    return Err(Error::Stale);
                };
                if state.inspection.summary.review != review {
                    return Err(Error::Stale);
                }
                state.plan = None;
                state.viewed.fill(false);
                let plan = state.inspection.find(&remove, &keep)?;
                state.plan = Some(plan.clone());
                Ok(RedactView::Proposal(plan))
            }
            RedactRequest::Verify { plan, extra } => self.verify_removal(plan, extra, engine),
            RedactRequest::Report { ticket } => {
                let Some(State::Saved {
                    ticket: issued,
                    files,
                    protection,
                }) = &self.redaction
                else {
                    return Err(Error::Missing);
                };
                if *issued != ticket {
                    return Err(Error::Missing);
                }
                self.check_versions(files)?;
                let bytes =
                    serde_json::to_vec_pretty(&protection.coverage).map_err(|_| Error::Write)?;
                let ticket =
                    self.protected_copy(files.clone(), "json", bytes, protection.clone())?;
                Ok(RedactView::Report(ticket))
            }
        }
    }
}
