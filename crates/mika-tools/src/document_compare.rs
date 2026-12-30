//! Local comparison of two explicitly picked versions. Each reviewed change
//! addresses a single line or paragraph. No foreign XML is copied verbatim.
use crate::{
    office_package::{self, Parts},
    word_document as word,
};
use serde::Serialize;
use std::{collections::BTreeSet, ops::Range};
mod edition;
mod facts;
mod style;
pub use style::Format;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Error {
    #[serde(rename = "compare_order")]
    Order,
    #[serde(rename = "compare_limit")]
    Limit,
    #[serde(rename = "compare_choice")]
    Choice,
    #[serde(rename = "compare_check")]
    Check,
    #[serde(rename = "compare_unsupported")]
    Unsupported,
}
type Result<T> = std::result::Result<T, Error>;
const MAX_ITEMS: usize = 128;
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Text,
    Word,
}
impl Kind {
    pub(crate) fn extension(self) -> &'static str {
        match self {
            Self::Text => "txt",
            Self::Word => "docx",
        }
    }
    pub(crate) fn limit(self) -> u64 {
        match self {
            Self::Text => 1_500_000,
            Self::Word => 12_000_000,
        }
    }
}

struct Row {
    index: usize,
    text: String,
    range: Range<usize>,
    style: Option<(Format, Range<usize>)>,
}
struct Edition {
    kind: Kind,
    other: Parts,
    body: Vec<u8>,
    rows: Vec<Row>,
}

#[derive(Clone, Serialize)]
pub struct Values {
    pub before: Vec<String>,
    pub after: Vec<String>,
}
#[derive(Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Detail {
    Text {
        before: String,
        after: String,
        numbers: Option<Values>,
        dates: Option<Values>,
    },
    Style {
        words: String,
        before: Format,
        after: Format,
    },
}
#[derive(Clone, Serialize)]
pub struct Difference {
    /// Position in the original document, including skipped paragraphs.
    pub index: usize,
    /// The closest preceding comparable line disambiguates repeated wording.
    pub previous: String,
    #[serde(flatten)]
    pub detail: Detail,
}
#[derive(Clone, Serialize)]
pub struct Review {
    pub compared: usize,
    /// Changes outside the supported ranges stay as in the first version.
    pub retained: bool,
    pub items: Vec<Difference>,
}
pub(crate) struct Pair {
    mine: Edition,
    review: Review,
}

impl Pair {
    pub(crate) fn read(a: &[u8], b: &[u8], kind: Kind) -> Result<Self> {
        let mine = Edition::read(a, kind)?;
        let donor = Edition::read(b, kind)?;
        if mine.rows.len() != donor.rows.len() {
            return Err(Error::Order);
        }
        let mut previous = String::new();
        let mut items = Vec::new();
        let (mut removed, mut added) = (BTreeSet::new(), BTreeSet::new());
        let mut budget = 128_000usize;
        for (left, right) in mine.rows.iter().zip(&donor.rows) {
            if left.index != right.index {
                return Err(Error::Order);
            }
            let mut add = |detail| -> Result<()> {
                if items.len() >= MAX_ITEMS {
                    return Err(Error::Limit);
                }
                budget = budget
                    .checked_sub(left.text.chars().count() + right.text.chars().count())
                    .ok_or(Error::Limit)?;
                items.push(Difference {
                    index: left.index,
                    previous: previous.clone(),
                    detail,
                });
                Ok(())
            };
            if left.text != right.text {
                // A preserved sentence appearing at another changed position
                // may have moved. A replacement by index is then unsafe.
                removed.insert(left.text.trim());
                added.insert(right.text.trim());
                if removed.contains(right.text.trim()) || added.contains(left.text.trim()) {
                    return Err(Error::Order);
                }
                add(facts::compare(&left.text, &right.text)?)?;
            }
            if let (Some((before, _)), Some((after, _))) = (&left.style, &right.style) {
                if before != after {
                    add(Detail::Style {
                        words: left.text.clone(),
                        before: before.clone(),
                        after: after.clone(),
                    })?;
                }
            }
            previous = left.text.chars().take(100).collect();
        }
        let review = Review {
            compared: mine.rows.len(),
            retained: mine.other != donor.other || mine.surroundings() != donor.surroundings(),
            items,
        };
        Ok(Self { mine, review })
    }

    pub(crate) fn review(&self) -> &Review {
        &self.review
    }
    pub(crate) fn copy(&self, take: &[usize]) -> Result<Vec<u8>> {
        let items = &self.review.items;
        if take.is_empty() || take.len() > items.len() {
            return Err(Error::Choice);
        }
        let choices: BTreeSet<_> = take.iter().copied().collect();
        if choices.len() != take.len() {
            return Err(Error::Choice);
        }
        let mut changes = Vec::new();
        let original = &self.mine.rows;
        let mut expected: Vec<_> = original
            .iter()
            .map(|r| (r.index, r.text.as_str(), r.style.as_ref().map(|s| &s.0)))
            .collect();
        for id in choices {
            let item = items.get(id).ok_or(Error::Choice)?;
            let pos = original
                .binary_search_by_key(&item.index, |r| r.index)
                .map_err(|_| Error::Check)?;
            let row = &original[pos];
            match &item.detail {
                Detail::Text { after, .. } => {
                    expected[pos].1 = after;
                    let text = if self.mine.kind == Kind::Word {
                        office_package::escape(after)
                    } else {
                        after.clone()
                    };
                    changes.push((row.range.clone(), text));
                }
                Detail::Style { after, .. } => {
                    let (_, range) = row.style.as_ref().ok_or(Error::Check)?;
                    expected[pos].2 = Some(after);
                    changes.push((range.clone(), after.xml()));
                }
            }
        }
        let output = self.mine.apply(changes)?;
        let fresh = Edition::read(&output, self.mine.kind)?;
        if expected.len() != fresh.rows.len()
            || fresh.other != self.mine.other
            || fresh.surroundings() != self.mine.surroundings()
            || fresh
                .rows
                .iter()
                .zip(expected)
                .any(|(r, (index, text, format))| {
                    r.index != index || r.text != text || r.style.as_ref().map(|s| &s.0) != format
                })
        {
            return Err(Error::Check);
        }
        Ok(output)
    }
}
