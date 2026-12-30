//! PDF operations accept only document slots, page numbers and typed edits.
//! Materialize and reopen an entire result before issuing its one-save ticket.
use super::*;
use crate::{
    page_layout::{self, Approved, Fragment},
    pdf_forms::Field,
    pdf_pages::{assemble_pdf, Candidate, Mapping, Overlay, Plan, Source, MAX_BYTES},
};
use mika_core::document_scope::Format;
use serde::Deserialize;
use std::collections::BTreeSet;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub overlay: bool,
    pub index: usize,
    pub cell: usize,
}
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum PdfRequest {
    Read {
        file: usize,
        review: Option<u64>,
    },
    Original {
        file: usize,
        page: u32,
        turn: u16,
    },
    Preview {
        plan: Plan,
        links: Vec<Link>,
        review: Option<u64>,
    },
    Page {
        ticket: u64,
        page: u32,
    },
    Edit,
}
#[derive(Serialize)]
#[serde(untagged)]
pub enum PdfView {
    Book {
        file: usize,
        pages: Vec<Mapping>,
        fields: Vec<Field>,
        pictures: Vec<Fragment>,
        cells: Vec<Approved>,
    },
    Review {
        ticket: u64,
        pages: Vec<Mapping>,
        fields: Vec<Field>,
        pictures: Vec<Fragment>,
        linked: Vec<Approved>,
        overlays: Vec<Overlay>,
    },
    Image(Fragment),
    Cleared(bool),
}

#[derive(Clone, Copy)]
pub(super) enum Render {
    All,
    Single { page: u32, turn: u16 },
}

fn pictures(data: Vec<u8>, mode: Render, scope: DocumentScope) -> Result<Vec<Fragment>> {
    page_layout::with_reader(data, true, move |reader, pdf| {
        let pdf = pdf.ok_or(Error::PdfPage)?;
        if reader.count() as usize != pdf.ids.len() || reader.count() > 60 {
            return Err(Error::PdfCheck);
        }
        let mut images = vec![];
        let (range, turn, side) = match mode {
            Render::All => (1..=reader.count(), 0, 156),
            Render::Single { page, turn } => (page..=page, turn, 1080),
        };
        for page in range {
            if !scope.active() {
                return Err(Error::Stopped);
            }
            if !(1..=reader.count()).contains(&page) || !matches!(turn, 0 | 90 | 180 | 270) {
                return Err(Error::PdfPage);
            }
            let index = page as usize - 1;
            let frame = reader.render(index).map_err(|_| Error::PdfCheck)?;
            let (w, h) = crate::pdf_pages::Sheet::read(&pdf.doc, pdf.ids[index])?.size();
            let scale = f64::from(frame.w.max(frame.h)) / w.max(h);
            if (f64::from(frame.w) - w * scale).abs() > 2.
                || (f64::from(frame.h) - h * scale).abs() > 2.
            {
                return Err(Error::PdfCheck);
            }
            let image = frame.fit(side);
            let image = if turn == 0 {
                image
            } else {
                image.align(turn, 0.).map_err(|_| Error::PdfPage)?
            };
            images.push(Fragment {
                width: image.w,
                height: image.h,
                mark: None,
                png: image.png().map_err(|_| Error::PdfCheck)?,
            });
        }
        if !scope.active() {
            return Err(Error::Stopped);
        }
        Ok(images)
    })
}

impl Desk {
    pub(super) fn pdf_input(&self, file: usize) -> Result<Vec<u8>> {
        if Format::of(self.sources.path(file)?) != Format::Pdf {
            return Err(Error::Selection);
        }
        self.sources
            .bytes(file, MAX_BYTES as u64)
            .map_err(|e| match e {
                Skip::Protected => Error::PdfProtected,
                Skip::ByteLimit | Skip::UnitLimit => Error::PdfLimit,
                _ => e.into(),
            })
    }

    fn confirmed(&self, review: Option<u64>) -> Result<Vec<Approved>> {
        let Some(review) = review else {
            return Ok(vec![]);
        };
        let scan = self.active_scan(review)?;
        self.scan_input(scan.file)?;
        scan.approved()
    }

    fn link_fields(
        &self,
        plan: &Plan,
        review: Option<u64>,
        links: &[Link],
    ) -> Result<Vec<Approved>> {
        if links.len() > 320 {
            return Err(Error::PdfLimit);
        }
        if links.is_empty() {
            return Ok(vec![]);
        }
        let cells = self.confirmed(review)?;
        let mut used = BTreeSet::new();
        let mut matched = vec![];
        for link in links {
            let cell = cells.get(link.cell).ok_or(Error::PdfValue)?;
            let value = if link.overlay {
                plan.overlays.get(link.index).map(|o| &o.value)
            } else {
                plan.entries.get(link.index).map(|e| &e.value)
            }
            .ok_or(Error::PdfValue)?;
            if !used.insert((link.overlay, link.index))
                || (&cell.value != value && cell.compact.as_ref() != Some(value))
            {
                return Err(Error::PdfValue);
            }
            matched.push(cell.clone())
        }
        Ok(matched)
    }

    fn pdf_draft(&self, plan: &Plan, files: &BTreeSet<usize>) -> Result<Candidate> {
        if files.is_empty() || files.len() > 12 || plan.pages.len() > 60 {
            return Err(Error::PdfLimit);
        }
        let mut sources = vec![];
        let mut budget = MAX_BYTES;
        for &file in files {
            if !self.live() {
                return Err(Error::Stopped);
            }
            let data = self.pdf_input(file)?;
            budget = budget.checked_sub(data.len()).ok_or(Error::PdfLimit)?;
            sources.push(Source::open(file, &data)?);
        }
        assemble_pdf(plan, &sources)
    }

    pub fn pdf(&mut self, request: PdfRequest) -> Result<PdfView> {
        self.pdf_with(request, pictures)
    }
    pub(super) fn pdf_with(
        &mut self,
        request: PdfRequest,
        render: impl FnOnce(Vec<u8>, Render, DocumentScope) -> Result<Vec<Fragment>>,
    ) -> Result<PdfView> {
        if !self.live() {
            return Err(Error::Stopped);
        }
        if !matches!(request, PdfRequest::Page { .. }) {
            self.redaction = None;
            self.pending = None
        }
        let scope = self.sources.scope().clone();
        let view = match request {
            PdfRequest::Read { file, review } => {
                let data = self.pdf_input(file)?;
                let Source { fields, sheets, .. } = Source::open(file, &data)?;
                let pictures = render(data, Render::All, scope)?;
                if pictures.len() != sheets.len() {
                    return Err(Error::PdfCheck);
                }
                let pages = sheets
                    .iter()
                    .enumerate()
                    .map(|(i, s)| {
                        let (width, height) = s.size();
                        Mapping {
                            file,
                            page: i as u32 + 1,
                            output: i as u32 + 1,
                            turn: s.turn,
                            width,
                            height,
                        }
                    })
                    .collect();
                self.pdf_input(file)?;
                PdfView::Book {
                    file,
                    pages,
                    fields,
                    pictures,
                    cells: self.confirmed(review)?,
                }
            }
            PdfRequest::Original { file, page, turn } => {
                let data = self.pdf_input(file)?;
                let source = Source::open(file, &data)?;
                source
                    .sheets
                    .get(page.wrapping_sub(1) as usize)
                    .ok_or(Error::PdfPage)?
                    .turned(turn)?;
                drop(source);
                let mut images = render(data, Render::Single { page, turn }, scope)?;
                self.pdf_input(file)?;
                PdfView::Image(images.pop().ok_or(Error::PdfCheck)?)
            }
            PdfRequest::Preview {
                plan,
                links,
                review,
            } => {
                let mut files = plan.pages.iter().map(|p| p.file).collect::<BTreeSet<_>>();
                let linked = self.link_fields(&plan, review, &links)?;
                let Candidate {
                    bytes,
                    fields,
                    pages,
                } = self.pdf_draft(&plan, &files)?;
                if !self.live() {
                    return Err(Error::Stopped);
                }
                let pictures = render(bytes.clone(), Render::All, scope)?;
                if pictures.len() != pages.len() {
                    return Err(Error::PdfCheck);
                }
                for cell in &linked {
                    files.insert(cell.file);
                }
                for &file in &files {
                    self.scan_input(file)?;
                }
                let ticket = self.prepare_inputs(files.into_iter().collect(), "pdf", bytes)?;
                PdfView::Review {
                    ticket,
                    pages,
                    fields,
                    pictures,
                    linked,
                    overlays: plan.overlays,
                }
            }
            PdfRequest::Page { ticket, page } => {
                let (bytes, _) = self.prepared_pdf(ticket)?;
                let mut frames = render(bytes, Render::Single { page, turn: 0 }, scope)?;
                self.recheck_copy(ticket)?;
                PdfView::Image(frames.pop().ok_or(Error::PdfCheck)?)
            }
            PdfRequest::Edit => PdfView::Cleared(true),
        };
        if !self.live() {
            return Err(Error::Stopped);
        }
        Ok(view)
    }
}
