//! Read-only subset of https://git-scm.com/docs/gitformat-index.
//! Reject split/sparse indexes and conflicts we cannot compare faithfully.
use super::*;

fn number(bytes: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize)
}
fn short(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn remove_count(bytes: &[u8], cursor: &mut usize) -> Option<usize> {
    let mut count = 0usize;
    for _ in 0..5 {
        let byte = *bytes.get(*cursor)?;
        *cursor += 1;
        count = count.checked_mul(128)?.checked_add((byte & 127) as usize)?;
        if byte & 128 == 0 {
            return Some(count);
        }
        count = count.checked_add(1)?;
    }
    None
}

pub(super) fn parse(data: &[u8], width: usize) -> Option<Entries> {
    if data.get(..4)? != b"DIRC" || !matches!(width, 20 | 32) {
        return None;
    }
    let (body, checksum) = data.split_at_checked(data.len().checked_sub(width)?)?;
    if object_digest(body, width) != checksum {
        return None;
    }
    let version = number(body, 4)?;
    if !(2..=4).contains(&version) {
        return None;
    }
    let count = number(body, 8)?;
    if count > MAX_ENTRIES {
        return None;
    }
    let mut files = Entries::new();
    let mut pos = 12;
    let mut previous = Vec::new();
    let mut paths = 0usize;
    for _ in 0..count {
        let start = pos;
        let mode = number(body, start + 24)?;
        let oid = body.get(start + 40..start + 40 + width)?;
        let flags = short(body, start + 40 + width)?;
        if flags & 0x3000 != 0 {
            return None;
        }
        pos += 42 + width;
        if flags & 0x4000 != 0 {
            if version == 2 || short(body, pos)? != 0 {
                return None;
            }
            pos += 2;
        }
        if version == 4 {
            let drop = remove_count(body, &mut pos)?;
            previous.truncate(previous.len().checked_sub(drop)?);
        } else {
            previous.clear();
        }
        let len = body.get(pos..)?.iter().position(|b| *b == 0)?;
        if previous.len() + len > 4096 {
            return None;
        }
        previous.extend_from_slice(body.get(pos..pos + len)?);
        paths += previous.len();
        if paths > 8 * 1024 * 1024 || (flags as usize & 0xfff) != previous.len().min(0xfff) {
            return None;
        }
        pos += len + 1;
        if version < 4 {
            let next = start + (pos - start).next_multiple_of(8);
            if body.get(pos..next)?.iter().any(|b| *b != 0) {
                return None;
            }
            pos = next;
        }
        let name = std::str::from_utf8(&previous).ok()?;
        if !valid_name(name) {
            return None;
        }
        if mode & 0o170000 == 0o100000 {
            if files.insert(name.to_owned(), hex(oid)).is_some() {
                return None;
            }
        } else if !matches!(mode, 0o120000 | 0o160000) {
            return None;
        }
    }
    // Uppercase extensions are optional. Never interpret an unknown
    // required extension as a simple, complete index.
    while pos < body.len() {
        if !body[pos].is_ascii_uppercase() {
            return None;
        }
        pos = pos.checked_add(8)?.checked_add(number(body, pos + 4)?)?;
    }
    (pos == body.len()).then_some(files)
}
