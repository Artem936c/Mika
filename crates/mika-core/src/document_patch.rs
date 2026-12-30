//! A local change refers to one editor instance, document, and text object.
//! A matching title, window handle or substring alone never authorizes a write.
//! Text and native identities are deliberately absent from serialization.
use crate::work_order::WindowId;
use serde::Serialize;
mod alignment;
#[cfg(test)]
mod tests;

pub const MAX_TEXT: usize = 128_000;
pub const MAX_CHANGE: usize = 8_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Yes,
    No,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Conflict {
    DifferentTarget,
    InvalidRange,
    TooLarge,
    Overlap,
    Ambiguous,
}

/// Half-open UTF-16 offsets, as used by the native document controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}
fn offset(text: &str, pos: usize) -> Option<usize> {
    if pos > text.len() {
        return None;
    }
    let mut n = 0;
    for (byte, ch) in text.char_indices() {
        if pos == n {
            if ch == '\n' && text[..byte].ends_with('\r') {
                return None;
            }
            return Some(byte);
        }
        n += ch.len_utf16();
        if n > pos {
            return None;
        }
    }
    (n == pos).then_some(text.len())
}
impl Span {
    fn bytes(&self, text: &str) -> Option<std::ops::Range<usize>> {
        if self.start >= self.end {
            return None;
        }
        Some(offset(text, self.start)?..offset(text, self.end)?)
    }
    pub fn slice<'a>(&self, text: &'a str) -> Option<&'a str> {
        text.get(self.bytes(text)?)
    }
}

/// The adapter retains the corresponding native objects. Identity cookies
/// are scoped to their lifetime. No disk path doubles as an editor version.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
pub struct Version {
    pub window: WindowId,
    pub document: u64,
    pub element: u64,
    pub text: String,
    pub selection: Option<Span>,
    pub modified: State,
    pub autosave: State,
}
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
pub struct Change {
    pub range: Span,
    pub before: String,
    pub after: String,
}
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
pub struct Patch {
    reviewed: Version,
    pub change: Change,
    pub expected: String,
    pub rebased: bool,
}
pub type PatchOrConflict = Result<Patch, Conflict>;

fn bounded(text: &str, limit: usize) -> Result<(), Conflict> {
    if text.len() > limit * 4 || text.encode_utf16().count() > limit {
        return Err(Conflict::TooLarge);
    }
    if text.contains('\0') {
        return Err(Conflict::InvalidRange);
    }
    Ok(())
}
impl Version {
    pub fn same_target(&self, other: &Self) -> bool {
        self.window.handle != 0
            && self.window.pid != 0
            && self.window.started != 0
            && self.document != 0
            && self.element != 0
            && self.window == other.window
            && self.document == other.document
            && self.element == other.element
    }
    pub fn propose(&self, after: &str) -> Result<Change, Conflict> {
        bounded(&self.text, MAX_TEXT)?;
        let range = self.selection.ok_or(Conflict::InvalidRange)?;
        let before = range.slice(&self.text).ok_or(Conflict::InvalidRange)?;
        validate(before, after)?;
        Ok(Change {
            range,
            before: before.to_owned(),
            after: after.to_owned(),
        })
    }
}
fn validate(before: &str, after: &str) -> Result<(), Conflict> {
    bounded(before, MAX_CHANGE)?;
    bounded(after, MAX_CHANGE)?;
    if before.trim().is_empty() || after.trim().is_empty() || before == after {
        return Err(Conflict::InvalidRange);
    }
    Ok(())
}
impl Patch {
    /// Recheck selection, text, dirty state and autosave right before writing.
    pub fn applies_to(&self, now: &Version) -> bool {
        self.reviewed == *now
    }
    /// A successful editor call is not evidence. The entire permitted text
    /// object must be reread, including the unmodified surroundings.
    pub fn verifies(&self, now: &Version) -> bool {
        self.reviewed.same_target(now) && self.expected == now.text
    }
    pub fn inverse(&self) -> Change {
        let start = self.change.range.start;
        Change {
            range: Span {
                start,
                end: start + self.change.after.encode_utf16().count(),
            },
            before: self.change.after.clone(),
            after: self.change.before.clone(),
        }
    }
}

/// Rebuild a proposal against the latest *open* text. A disjoint rebase
/// creates another review, never an automatic continuation of an old write.
pub fn preview_patch(base: &Version, intended: &Change, current: &Version) -> PatchOrConflict {
    if !base.same_target(current) {
        return Err(Conflict::DifferentTarget);
    }
    bounded(&base.text, MAX_TEXT)?;
    bounded(&current.text, MAX_TEXT)?;
    validate(&intended.before, &intended.after)?;
    let old = intended
        .range
        .bytes(&base.text)
        .ok_or(Conflict::InvalidRange)?;
    if base.text[old.clone()] != intended.before {
        return Err(Conflict::InvalidRange);
    }
    let rebased = base.text != current.text;
    let range = if rebased {
        let prefix = base.text[..old.start].chars().count();
        let count = intended.before.chars().count();
        let start = alignment::map(&base.text, &current.text, prefix..prefix + count)?;
        let start = current.text.chars().take(start).map(char::len_utf16).sum();
        Span {
            start,
            end: start + intended.before.encode_utf16().count(),
        }
    } else {
        intended.range
    };
    let bytes = range.bytes(&current.text).ok_or(Conflict::InvalidRange)?;
    if current.text[bytes.clone()] != intended.before {
        return Err(Conflict::Overlap);
    }
    let mut expected = current.text.clone();
    expected.replace_range(bytes, &intended.after);
    bounded(&expected, MAX_TEXT)?;
    let patch = Patch {
        reviewed: current.clone(),
        change: Change {
            range,
            ..intended.clone()
        },
        expected,
        rebased,
    };
    // A replacement must leave an addressable range for a targeted undo.
    if patch.inverse().range.slice(&patch.expected) != Some(intended.after.as_str()) {
        return Err(Conflict::InvalidRange);
    }
    Ok(patch)
}
