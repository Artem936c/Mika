//! Transfer plans are computed from a frozen base, the actual owner version
//! and the requested change. Only a checked, numbered selection is writable.
use crate::{
    document_probe::digest,
    project_snapshot::{filters, Encoding, Lines, Reason},
};

mod selection;
mod session;
pub(crate) use selection::Projection;
pub use selection::{Destination, FileView, Fragment, Part, Selection};
pub(crate) use session::TransferSession;
pub use session::{Catalog, ChangePreview, ChangeReceipt, UndoInfo};
#[cfg(test)]
mod tests;
pub(crate) mod write;

pub(crate) const MAX_SOURCE: usize = 256 * 1024;

#[derive(Clone)]
pub(crate) struct Edit {
    pub path: String,
    pub before: Option<Vec<u8>>,
    pub after: Vec<u8>,
}

pub struct ApplyPlan {
    pub before: String,
    pub after: String,
    pub merged: bool,
    pub bytes: Vec<u8>,
}

struct Text {
    value: String,
    lines: Lines,
    encoding: Encoding,
}

impl Text {
    fn read(bytes: &[u8]) -> Result<Self, Reason> {
        if bytes.len() > MAX_SOURCE {
            return Err(Reason::TooLarge);
        }
        let version = filters::inspect(bytes)?;
        if version.lines == Lines::Mixed {
            return Err(Reason::Conflict);
        }
        let (_, text) = filters::decode(bytes)?;
        let value = match version.lines {
            Lines::Crlf => text.replace("\r\n", "\n"),
            Lines::Cr => text.replace('\r', "\n"),
            _ => text,
        };
        if value.lines().count() > 4096 {
            return Err(Reason::TooLarge);
        }
        Ok(Self {
            value,
            lines: version.lines,
            encoding: version.encoding,
        })
    }

    fn encode(&self, value: &str) -> Vec<u8> {
        let raw = match self.lines {
            Lines::Crlf => value.replace('\n', "\r\n"),
            Lines::Cr => value.replace('\n', "\r"),
            _ => value.to_owned(),
        };
        match self.encoding {
            Encoding::Utf8 => raw.into_bytes(),
            Encoding::Utf8Bom => [b"\xef\xbb\xbf", raw.as_bytes()].concat(),
            Encoding::Utf16Le => [
                vec![0xff, 0xfe],
                raw.encode_utf16().flat_map(u16::to_le_bytes).collect(),
            ]
            .concat(),
            Encoding::Utf16Be => [
                vec![0xfe, 0xff],
                raw.encode_utf16().flat_map(u16::to_be_bytes).collect(),
            ]
            .concat(),
        }
    }
}

// Unique exact anchors only. A repeated block, moved insertion boundary
// or touched target is never guessed from a fuzzy similarity score.
fn locate(current: &[&str], needle: &[&str]) -> Result<usize, Reason> {
    let mut found = current
        .windows(needle.len())
        .enumerate()
        .filter(|(_, text)| *text == needle);
    let (index, _) = found.next().ok_or(Reason::Conflict)?;
    if found.next().is_some() {
        return Err(Reason::Conflict);
    }
    Ok(index)
}

fn merge(original: &str, owner: &str, proposal: &str) -> Result<String, Reason> {
    if original == proposal || owner == proposal {
        return Err(Reason::Conflict);
    }
    if owner == original {
        return Ok(proposal.to_owned());
    }
    let base: Vec<_> = original.split('\n').collect();
    let mut now: Vec<_> = owner.split('\n').collect();
    let next: Vec<_> = proposal.split('\n').collect();
    if base.len() == next.len() {
        // Independent comments may lie between two changed lines. Compute
        // every position against the same unmodified owner revision.
        let mut changes = vec![];
        for (old, new) in base.iter().zip(next) {
            if *old == new {
                continue;
            }
            let index = locate(&now, &[old])?;
            if changes.last().is_some_and(|(last, _)| *last >= index) {
                return Err(Reason::Conflict);
            }
            changes.push((index, new));
        }
        for (index, line) in changes {
            now[index] = line;
        }
    } else {
        let prefix = base.iter().zip(&next).take_while(|(a, b)| a == b).count();
        let suffix = base[prefix..]
            .iter()
            .rev()
            .zip(next[prefix..].iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        let old = &base[prefix..base.len() - suffix];
        let new = &next[prefix..next.len() - suffix];
        let index = if old.is_empty() {
            if new.is_empty() || now.windows(new.len()).any(|part| part == new) {
                return Err(Reason::Conflict);
            }
            let left = prefix.saturating_sub(2);
            let right = (prefix + 2).min(base.len());
            locate(&now, &base[left..right])? + (prefix - left)
        } else {
            locate(&now, old)?
        };
        now.splice(index..index + old.len(), new.iter().copied());
    }
    Ok(now.join("\n"))
}

/// Construct a candidate in memory. The active version controls encoding and
/// line endings. Nothing in this API authorizes a write, process or Git ref.
pub fn plan_apply(base: &[u8], current: &[u8], selected: &[u8]) -> Result<ApplyPlan, Reason> {
    let original = Text::read(base)?;
    let owner = Text::read(current)?;
    let proposal = Text::read(selected)?;
    let merged = merge(&original.value, &owner.value, &proposal.value)?;
    let bytes = owner.encode(&merged);
    if bytes == current || bytes.len() > MAX_SOURCE {
        return Err(Reason::Conflict);
    }
    filters::inspect(&bytes)?;
    Ok(ApplyPlan {
        before: digest(current),
        after: digest(&bytes),
        merged: base != current,
        bytes,
    })
}
