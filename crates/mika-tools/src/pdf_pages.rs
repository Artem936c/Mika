//! Assemble a new page tree from an explicit sequence of selected pages.
//! AcroForm values and flat page overlays are separate operations.
use crate::{
    page_layout::pdf::Pdf,
    papers::Error,
    pdf_forms::{self, Field},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

mod build;
mod check;
mod passive;
pub(crate) use passive::check_for_removal;
mod sheet;
pub(crate) use sheet::{Bounds, Sheet};

pub(crate) type Result<T> = std::result::Result<T, Error>;
const MAX_PAGES: usize = 60;
const MAX_FIELDS: usize = 256;
pub(crate) const MAX_BYTES: usize = 50 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Pick {
    pub file: usize,
    pub page: u32,
    pub turn: u16,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub file: usize,
    pub field: usize,
    pub value: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Overlay {
    pub file: usize,
    pub page: u32,
    pub area: [u16; 4],
    pub size: u16,
    pub value: String,
}

#[derive(Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub pages: Vec<Pick>,
    pub entries: Vec<Entry>,
    pub overlays: Vec<Overlay>,
}

#[derive(Clone, Serialize, PartialEq)]
pub struct Mapping {
    pub file: usize,
    pub page: u32,
    pub output: u32,
    pub turn: u16,
    pub width: f64,
    pub height: f64,
}

pub(crate) struct Source {
    pub file: usize,
    pub pdf: Pdf,
    pub sheets: Vec<Sheet>,
    pub fields: Vec<Field>,
}

pub(crate) struct Candidate {
    pub bytes: Vec<u8>,
    pub pages: Vec<Mapping>,
    pub fields: Vec<Field>,
}

impl Source {
    pub(crate) fn open(file: usize, bytes: &[u8]) -> Result<Self> {
        Self::from_pdf(file, Pdf::open(bytes)?)
    }
    pub(crate) fn from_pdf(file: usize, pdf: Pdf) -> Result<Self> {
        passive::check(&pdf)?;
        if pdf.ids.len() > MAX_PAGES {
            return Err(Error::PdfLimit);
        }
        let sheets = pdf
            .ids
            .iter()
            .map(|id| Sheet::read(&pdf.doc, *id))
            .collect::<Result<Vec<_>>>()?;
        let fields = pdf_forms::read(&pdf, &sheets, MAX_FIELDS)?;
        Ok(Self {
            file,
            pdf,
            sheets,
            fields,
        })
    }
}

struct Page<'a> {
    source: &'a Source,
    index: usize,
    sheet: Sheet,
    overlays: Vec<&'a Overlay>,
}
impl Page<'_> {
    fn mapping(&self, index: usize) -> Mapping {
        let (width, height) = self.sheet.size();
        Mapping {
            file: self.source.file,
            page: self.index as u32 + 1,
            output: index as u32 + 1,
            turn: self.sheet.turn,
            width,
            height,
        }
    }
}

struct Job<'a> {
    pages: Vec<Page<'a>>,
    fields: Vec<Field>,
}
impl<'a> Job<'a> {
    fn prepare(plan: &'a Plan, sources: &'a [Source]) -> Result<Self> {
        if plan.pages.is_empty()
            || plan.pages.len() > MAX_PAGES
            || plan.entries.len() > MAX_FIELDS
            || plan.overlays.len() > 64
        {
            return Err(Error::PdfLimit);
        }
        let mut pages = Vec::with_capacity(plan.pages.len());
        let mut positions = BTreeMap::new();
        for pick in &plan.pages {
            let source = sources
                .iter()
                .find(|s| s.file == pick.file)
                .ok_or(Error::Selection)?;
            let index = pick.page.checked_sub(1).ok_or(Error::PdfPage)? as usize;
            let sheet = source
                .sheets
                .get(index)
                .ok_or(Error::PdfPage)?
                .turned(pick.turn)?;
            if positions
                .insert((pick.file, pick.page), pages.len())
                .is_some()
            {
                return Err(Error::PdfPage);
            }
            pages.push(Page {
                source,
                index,
                sheet,
                overlays: vec![],
            });
        }
        let mut values = BTreeMap::new();
        for entry in &plan.entries {
            if values
                .insert((entry.file, entry.field), &entry.value)
                .is_some()
            {
                return Err(Error::PdfValue);
            }
        }
        let mut fields = vec![];
        let mut inventory = pdf_forms::Inventory::default();
        for source in sources {
            for (index, original) in source.fields.iter().enumerate() {
                if !original
                    .widgets
                    .iter()
                    .any(|w| positions.contains_key(&(source.file, w.page)))
                {
                    continue;
                }
                let mut field = original.clone();
                if fields.len() >= MAX_FIELDS {
                    return Err(Error::PdfLimit);
                }
                if let Some(value) = values.remove(&(source.file, index)) {
                    field.set(value)?;
                }
                field.validate()?;
                inventory.include(&field)?;
                for widget in &mut field.widgets {
                    let output = *positions
                        .get(&(source.file, widget.page))
                        .ok_or(Error::PdfForm)?;
                    widget.page = output as u32 + 1;
                    widget.area = pages[output].sheet.view(widget.rect);
                }
                fields.push(field);
            }
        }
        if !values.is_empty() {
            return Err(Error::PdfValue);
        }
        for overlay in &plan.overlays {
            let index = *positions
                .get(&(overlay.file, overlay.page))
                .ok_or(Error::PdfPage)?;
            let page = &mut pages[index];
            if fields
                .iter()
                .any(|f| f.widgets.iter().any(|w| w.page as usize == index + 1))
            {
                return Err(Error::PdfForm);
            }
            page.sheet.position(overlay.area)?;
            if page.overlays.iter().any(|o| overlap(o.area, overlay.area)) {
                return Err(Error::PdfOverflow);
            }
            if !(6..=48).contains(&overlay.size)
                || overlay.value.trim().is_empty()
                || !pdf_forms::plain(&overlay.value, 512)
            {
                return Err(Error::PdfValue);
            }
            page.overlays.push(overlay)
        }
        Ok(Self { pages, fields })
    }
}

fn overlap([x, y, w, h]: [u16; 4], [u, v, a, b]: [u16; 4]) -> bool {
    x < u + a && u < x + w && y < v + b && v < y + h
}

pub(crate) fn assemble_pdf(plan: &Plan, sources: &[Source]) -> Result<Candidate> {
    let job = Job::prepare(plan, sources)?;
    let mut built = build::build(&job)?;
    let bytes = encode_pdf(&mut built.doc)?;
    check::verify(&job, &built, &bytes)?;
    let pages = job
        .pages
        .iter()
        .enumerate()
        .map(|(i, page)| page.mapping(i))
        .collect();
    Ok(Candidate {
        bytes,
        pages,
        fields: job.fields,
    })
}

pub(crate) fn encode_pdf(doc: &mut lopdf::Document) -> Result<Vec<u8>> {
    struct Limited(Vec<u8>);
    impl std::io::Write for Limited {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            if self.0.len() + buf.len() > MAX_BYTES {
                return Err(std::io::Error::other("PDF limit"));
            }
            self.0.extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut output = Limited(vec![]);
    doc.reference_table.cross_reference_type = lopdf::xref::XrefType::CrossReferenceTable;
    doc.save_to(&mut output).map_err(|_| Error::PdfLimit)?;
    Ok(output.0)
}

#[cfg(test)]
pub(crate) mod tests;
