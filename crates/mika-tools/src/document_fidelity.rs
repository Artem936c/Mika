//! Comparisons describe only independently observed properties. A missing
//! reader never gets counted as a match.
use crate::document_import::Pages;
use serde::Serialize;
mod rendered;
pub(crate) use rendered::{visuals, Rendered};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Aspect {
    Text,
    Order,
    Pages,
    Slides,
    Tables,
    Footnotes,
    Pictures,
    Objects,
    Fonts,
    Layout,
    Overflow,
    Sheets,
    Cells,
    Types,
    Dates,
    Formulas,
    Results,
    Styles,
    Readback,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Match,
    Different,
    Unverified,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Summary {
    Checked,
    Changed,
    Incomplete,
}
#[derive(Debug, Serialize)]
pub struct Check {
    pub kind: Aspect,
    pub status: State,
    pub before: Option<usize>,
    pub after: Option<usize>,
    pub at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample: Option<[String; 2]>,
}
#[derive(Debug, Serialize)]
pub struct Preview {
    pub page: usize,
    pub original: String,
    pub copy: String,
}
#[derive(Debug, Serialize)]
pub struct FidelityReport {
    pub extension: &'static str,
    pub summary: Summary,
    pub checks: Vec<Check>,
    pub preview: Option<Preview>,
    #[serde(skip)]
    pub(crate) bytes: Vec<u8>,
}
impl Check {
    pub(crate) fn unknown(kind: Aspect) -> Self {
        Self {
            kind,
            status: State::Unverified,
            before: None,
            after: None,
            at: None,
            sample: None,
        }
    }
    pub(crate) fn counts(kind: Aspect, a: Option<usize>, b: Option<usize>) -> Self {
        let status = match (a, b) {
            (Some(x), Some(y)) if x == y => State::Match,
            (Some(_), Some(_)) => State::Different,
            _ => State::Unverified,
        };
        Self {
            kind,
            status,
            before: a,
            after: b,
            at: None,
            sample: None,
        }
    }
    pub(crate) fn compared(kind: Aspect, a: usize, b: usize, match_values: bool) -> Self {
        let mut check = Self::counts(kind, Some(a), Some(b));
        if !match_values {
            check.status = State::Different
        }
        check
    }
}
impl FidelityReport {
    pub(crate) fn new(extension: &'static str, checks: Vec<Check>, bytes: Vec<u8>) -> Self {
        let summary = if checks.iter().any(|c| c.status == State::Different) {
            Summary::Changed
        } else if checks.is_empty() || checks.iter().any(|c| c.status == State::Unverified) {
            Summary::Incomplete
        } else {
            Summary::Checked
        };
        Self {
            extension,
            summary,
            checks,
            preview: None,
            bytes,
        }
    }
}

/// Compare paragraphs twice. Reordering and replacing content convey
/// different risks even when the paragraph counts are the same.
pub(crate) fn structure(a: &Pages, b: &Pages) -> Vec<Check> {
    use Aspect::*;
    let normalized = |data: &[String]| {
        data.iter()
            .map(|p| p.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect::<Vec<_>>()
    };
    let (mut before, mut after) = (normalized(&a.text), normalized(&b.text));
    let mut order = Check::compared(Order, before.len(), after.len(), before == after);
    before.sort_unstable();
    after.sort_unstable();
    let mut text = Check::compared(Text, before.len(), after.len(), before == after);
    if before.is_empty() && after.is_empty() {
        order.status = State::Unverified;
        text.status = State::Unverified;
    }
    let mut checks = vec![
        text,
        order,
        Check::counts(Tables, a.tables, b.tables),
        Check::counts(Pictures, a.pictures, b.pictures),
    ];
    if a.slides.is_some() {
        checks.push(Check::counts(Slides, a.slides, b.slides));
    } else {
        checks.push(Check::counts(Footnotes, a.footnotes, b.footnotes));
    }
    checks
}
