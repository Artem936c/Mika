//! Editable, two-slide monthly report. Accept a correction only if the single
//! cover value is the sole discrepancy. Notes belong to the author.
use crate::{
    document_probe::office::{
        archive::Archive,
        xml::{parse, Node},
    },
    office_package::{self, Parts},
    report_content::{cash, fits, ComposeError as E, Result, Sales},
};
use serde::Serialize;
mod chart;
mod package;
mod render;
#[cfg(test)]
mod tests;

const FIRST: &str = "ppt/slides/slide1.xml";
const SECOND: &str = "ppt/slides/slide2.xml";
const NOTE1: &str = "ppt/notesSlides/notesSlide1.xml";
const NOTE2: &str = "ppt/notesSlides/notesSlide2.xml";
const THEME: &str = "ppt/theme/theme1.xml";
const CHART: &str = "ppt/charts/chart1.xml";
const VALUES: &str = "ppt/embeddings/values.xlsx";
const BAD: E = E::SlideVerification;
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct CoverFix {
    pub from: String,
    pub to: String,
}
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Deck {
    pub theme: String,
    pub cover: String,
    pub comparison: String,
    pub rows: Vec<Vec<String>>,
    pub notes: [String; 2],
    pub correction: Option<CoverFix>,
}
fn unpack(bytes: &[u8]) -> Result<Parts> {
    if bytes.len() > 6_000_000 {
        return Err(BAD);
    }
    let mut zip = Archive::open(bytes).map_err(|_| BAD)?;
    let keys = zip.paths().map(str::to_owned).collect::<Vec<_>>();
    if keys.len() > 48 {
        return Err(BAD);
    }
    let mut parts = Parts::new();
    let mut budget = 8_000_000usize;
    for key in keys {
        let data = zip.member(&key).map_err(|_| BAD)?;
        budget = budget.checked_sub(data.len()).ok_or(BAD)?;
        if key != VALUES {
            parse(&data).map_err(|_| BAD)?;
        }
        parts.insert(key, data);
    }
    Ok(parts)
}
fn text(shape: &Node) -> String {
    shape
        .all("t")
        .into_iter()
        .map(|n| n.text.as_str())
        .collect()
}
fn object(root: &Node, tag: &str) -> Result<String> {
    let mut found = root.all("sp").into_iter().filter(|shape| {
        shape
            .child("nvSpPr")
            .and_then(|v| v.child("cNvPr"))
            .and_then(|v| v.attr("name"))
            == Some(tag)
    });
    let found_text = text(found.next().ok_or(BAD)?);
    if found.next().is_some() {
        return Err(BAD);
    }
    Ok(found_text)
}
/// Any other change to the master, chart, workbook, dimensions, order, object
/// IDs or table requires another review instead of an automatic rewrite.
pub fn read_slides(bytes: &[u8], v: &Sales) -> Result<Deck> {
    v.validate()?;
    let parts = unpack(bytes)?;
    let root = |name: &str| parse(parts.get(name).ok_or(BAD)?).map_err(|_| BAD);
    let (first, second) = (root(FIRST)?, root(SECOND)?);
    let theme = root(THEME)?.attr("name").ok_or(BAD)?.to_owned();
    let notes = [
        object(&root(NOTE1)?, "Notes")?,
        object(&root(NOTE2)?, "Notes")?,
    ];
    let cover = object(&first, "RevenueTotal")?;
    let comparison = object(&first, "Comparison")?;
    let number = cover.strip_suffix(" ₽").ok_or(BAD)?;
    if !fits(&cover, 18)
        || !number.chars().any(|ch| ch.is_ascii_digit())
        || !number
            .chars()
            .all(|ch| ch.is_ascii_digit() || matches!(ch, ' ' | ',' | '−'))
    {
        return Err(BAD);
    }
    let rows = second
        .all("tr")
        .into_iter()
        .map(|row| row.all("tc").into_iter().map(text).collect())
        .collect::<Vec<Vec<String>>>();
    if first.all("chart").len() != 1
        || rows != v.rows()
        || comparison != v.summary()?
        || theme != "Mika"
        || parts != package::create(v, &notes, &cover)?
    {
        return Err(BAD);
    }
    let expected = cash(v.total);
    let correction = (expected != cover).then(|| CoverFix {
        from: cover.clone(),
        to: expected,
    });
    Ok(Deck {
        theme,
        notes,
        cover,
        comparison,
        rows,
        correction,
    })
}
pub fn verify_slides(bytes: &[u8], v: &Sales) -> Result<Deck> {
    let read = read_slides(bytes, v)?;
    if read.correction.is_some() {
        return Err(BAD);
    }
    Ok(read)
}
pub fn build_slides(v: &Sales, notes: &[String; 2]) -> Result<Vec<u8>> {
    let parts = package::create(v, notes, &cash(v.total))?;
    let bytes = office_package::write(&parts).ok_or(BAD)?;
    verify_slides(&bytes, v)?;
    Ok(bytes)
}
pub fn fix_cover(bytes: &[u8], v: &Sales, approval: &CoverFix) -> Result<Vec<u8>> {
    let deck = read_slides(bytes, v)?;
    if deck.correction.as_ref() != Some(approval) {
        return Err(BAD);
    }
    let mut parts = unpack(bytes)?;
    let sheet = std::str::from_utf8(parts.get(FIRST).ok_or(BAD)?).map_err(|_| BAD)?;
    let slot = sheet.find(r#"name="RevenueTotal""#).ok_or(BAD)?;
    let offset = sheet[slot..].find("<a:t>").ok_or(BAD)? + slot + 5;
    let target = offset..offset + approval.from.len();
    if sheet.get(target.clone()) != Some(&approval.from) {
        return Err(BAD);
    }
    parts
        .get_mut(FIRST)
        .ok_or(BAD)?
        .splice(target, approval.to.bytes());
    let fixed = office_package::write(&parts).ok_or(BAD)?;
    if verify_slides(&fixed, v)?.notes != deck.notes {
        return Err(BAD);
    }
    Ok(fixed)
}
