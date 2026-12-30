//! Inspect an immutable source, show the proposed areas, then paint those
//! pixels in a new plane. A candidate alone never authorizes publication.
use crate::{
    page_layout::{self, pdf::Pdf, Language, Raster, Reader, Rect},
    papers::Error,
    pdf_pages::{check_for_removal, Sheet},
    pdf_verify::{key, Expectations},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

mod locate;
mod writer;
pub(crate) use locate::inspect;
#[cfg(test)]
mod controls;
#[cfg(test)]
pub(crate) mod tests;

#[derive(Clone, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Text,
    Image,
    Field,
}
#[derive(Clone, Serialize)]
pub struct Hint {
    pub page: u32,
    pub kind: Kind,
    pub field: Option<String>,
    pub value: String,
    pub retain: bool,
}
#[derive(Clone, Serialize)]
pub struct Summary {
    pub review: u64,
    pub pages: usize,
    pub hints: Vec<Hint>,
}

struct Token {
    key: String,
    area: Rect,
}
struct SourcePage {
    points: (f64, f64),
    width: u32,
    height: u32,
    turn: u16,
    language: Language,
    original: [u8; 32],
    text: String,
    image: bool,
    words: Vec<Token>,
    fields: Vec<Token>,
}
pub(crate) struct Inspection {
    pub summary: Summary,
    pages: Vec<SourcePage>,
}

#[derive(Clone, Serialize)]
pub struct Locations {
    pub width: u32,
    pub height: u32,
    pub text: bool,
    pub image: bool,
    pub field: bool,
    pub uncertain: bool,
    pub areas: Vec<Rect>,
    #[serde(skip)]
    probes: Vec<Rect>,
}
#[derive(Clone, Serialize)]
pub struct Plan {
    pub id: u64,
    pub pages: Vec<Locations>,
    pub missing: Vec<usize>,
    #[serde(skip)]
    review: u64,
    #[serde(skip)]
    targets: usize,
    #[serde(skip)]
    checks: Expectations,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Extra {
    pub page: u32,
    pub target: usize,
    pub area: [u16; 4],
}

pub(crate) struct Candidate {
    pub bytes: Vec<u8>,
    pub expectations: Expectations,
}

fn active(live: &dyn Fn() -> bool) -> Result<(), Error> {
    live().then_some(()).ok_or(Error::Stopped)
}

impl Inspection {
    pub(crate) fn frame(&self, index: usize, reader: &dyn Reader) -> Result<Raster, Error> {
        let page = self.pages.get(index).ok_or(Error::PdfPage)?;
        if reader.count() as usize != self.pages.len() {
            return Err(Error::Changed);
        }
        let image = reader.render(index).map_err(|_| Error::Unreadable)?;
        if (image.w, image.h) != (page.width, page.height)
            || <[u8; 32]>::from(Sha256::digest(&image.rgb)) != page.original
        {
            return Err(Error::Changed);
        }
        Ok(image)
    }
}
pub(crate) fn redact_copy(
    review: &Inspection,
    plan: &Plan,
    extra: &[Extra],
    reader: &dyn Reader,
    live: &dyn Fn() -> bool,
) -> Result<Candidate, Error> {
    active(live)?;
    if review.summary.review != plan.review || plan.pages.len() != review.pages.len() {
        return Err(Error::Stale);
    }
    if extra.len() > 128 {
        return Err(Error::RedactLimit);
    }
    let mut locations = plan.pages.clone();
    let mut remaining = plan.missing.clone();
    for mark in extra {
        let page = locations
            .get_mut(mark.page.wrapping_sub(1) as usize)
            .ok_or(Error::RedactSelection)?;
        if mark.target >= plan.targets {
            return Err(Error::RedactSelection);
        }
        remaining.retain(|n| *n != mark.target);
        let area = locate::area(mark.area, page.width, page.height)?;
        page.areas.push(area);
    }
    if !remaining.is_empty() || locations.iter().all(|p| p.areas.is_empty()) {
        return Err(Error::RedactSelection);
    }
    let mut expectations = plan.checks.clone();
    let mut output = writer::Writer::new();
    let mut needs_proof = plan.missing.clone();
    for (index, (page, chosen)) in review.pages.iter().zip(locations).enumerate() {
        active(live)?;
        let frame = review.frame(index, reader)?;
        for mark in extra.iter().filter(|m| m.page as usize == index + 1) {
            if !needs_proof.contains(&mark.target) {
                continue;
            }
            active(live)?;
            let region = locate::area(mark.area, page.width, page.height)?;
            let probe = frame
                .crop(region)
                .align(page.turn, 0.)
                .map_err(|_| Error::RedactOcr)?;
            let words = reader
                .recognize(&probe, page.language)
                .map_err(|_| Error::RedactOcr)?
                .words;
            if words.len() > page_layout::MAX_WORDS || words.iter().any(|w| w.text.len() > 1024) {
                return Err(Error::RedactLimit);
            }
            let observed = words.iter().map(|w| key(&w.text, true)).collect::<String>();
            if expectations.confirms(mark.target, &observed) {
                needs_proof.retain(|t| *t != mark.target);
            }
        }
        expectations.capture(
            &frame,
            page.points,
            &chosen.areas,
            &chosen.probes,
            page.language,
            page.turn,
        )?;
        active(live)?;
        output.add(frame, page.points, &chosen.areas)?;
    }
    active(live)?;
    if !needs_proof.is_empty() {
        return Err(Error::RedactSelection);
    }
    Ok(Candidate {
        bytes: output.finish()?,
        expectations,
    })
}
