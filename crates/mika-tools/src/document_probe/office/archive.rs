//! Read bounded parts by exact package name. No extraction to disk. Only
//! regular, single-volume ZIP entries with stored or deflated data.
use super::Skip;
use std::{collections::BTreeMap, io::Read};
const XML_BUDGET: usize = 50 * 1024 * 1024;
struct Member<'a> {
    data: &'a [u8],
    size: usize,
    method: u16,
    crc: u32,
}

pub(crate) struct Archive<'a> {
    files: BTreeMap<&'a str, Member<'a>>,
    remaining: usize,
}

fn short(b: &[u8], at: usize) -> Result<u16, Skip> {
    let bytes = b.get(at..at + 2).ok_or(Skip::Unreadable)?;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
}
fn long(b: &[u8], at: usize) -> Result<u32, Skip> {
    let bytes = b.get(at..at + 4).ok_or(Skip::Unreadable)?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

impl<'a> Archive<'a> {
    pub(crate) fn open(zip: &'a [u8]) -> Result<Self, Skip> {
        if zip.starts_with(&[0xd0, 0xcf, 0x11, 0xe0]) {
            return Err(Skip::Protected);
        }
        let end = (zip.len().saturating_sub(65_557)..zip.len().saturating_sub(21))
            .rev()
            .find(|&i| {
                long(zip, i) == Ok(0x06054b50)
                    && short(zip, i + 20).is_ok_and(|n| i + 22 + n as usize == zip.len())
            })
            .ok_or(Skip::Unreadable)?;
        if long(zip, end + 4)? != 0 {
            return Err(Skip::Unsupported);
        }
        let count = short(zip, end + 10)? as usize;
        if count == 0 || count > 10_000 {
            return Err(Skip::UnitLimit);
        }
        let mut at = long(zip, end + 16)? as usize;
        let directory = at;
        if at + long(zip, end + 12)? as usize != end {
            return Err(Skip::Unreadable);
        }
        let mut files = BTreeMap::new();
        for _ in 0..count {
            if long(zip, at)? != 0x02014b50 {
                return Err(Skip::Unreadable);
            }
            if short(zip, at + 8)? & 1 != 0 {
                return Err(Skip::Protected);
            }
            let method = short(zip, at + 10)?;
            let packed = long(zip, at + 20)? as usize;
            let size = long(zip, at + 24)? as usize;
            let len = short(zip, at + 28)? as usize;
            let extra = short(zip, at + 30)? as usize;
            let comment = short(zip, at + 32)? as usize;
            let local = long(zip, at + 42)? as usize;
            let name =
                std::str::from_utf8(zip.get(at + 46..at + 46 + len).ok_or(Skip::Unreadable)?)
                    .map_err(|_| Skip::Unreadable)?;
            if name.contains('\\')
                || name.starts_with('/')
                || name.split('/').any(|x| x == "..")
                || name.contains(':')
                || long(zip, local)? != 0x04034b50
                || short(zip, local + 6)? & 1 != 0
                || short(zip, local + 8)? != method
                || short(zip, local + 26)? as usize != len
                || zip.get(local + 30..local + 30 + len) != Some(name.as_bytes())
            {
                return Err(Skip::Unreadable);
            }
            let from = local + 30 + len + short(zip, local + 28)? as usize;
            if from + packed > directory {
                return Err(Skip::Unreadable);
            }
            let data = zip.get(from..from + packed).ok_or(Skip::Unreadable)?;
            if files
                .insert(
                    name,
                    Member {
                        data,
                        method,
                        size,
                        crc: long(zip, at + 16)?,
                    },
                )
                .is_some()
            {
                return Err(Skip::Unreadable);
            }
            at += 46 + len + extra + comment;
        }
        if at != end {
            return Err(Skip::Unreadable);
        }
        Ok(Self {
            files,
            remaining: XML_BUDGET,
        })
    }

    pub fn paths(&self) -> impl Iterator<Item = &str> {
        self.files.keys().copied()
    }
    pub fn contains(&self, path: &str) -> bool {
        self.files.contains_key(path)
    }
    pub fn member(&mut self, path: &str) -> Result<Vec<u8>, Skip> {
        let entry = self.files.get(path).ok_or(Skip::MissingPart)?;
        if entry.size > self.remaining {
            return Err(Skip::ByteLimit);
        }
        self.remaining -= entry.size;
        let mut out = Vec::new();
        match entry.method {
            0 if entry.data.len() == entry.size => out.extend_from_slice(entry.data),
            8 => {
                flate2::read::DeflateDecoder::new(entry.data)
                    .take(entry.size as u64 + 1)
                    .read_to_end(&mut out)
                    .map_err(|_| Skip::Unreadable)?;
            }
            _ => return Err(Skip::Unsupported),
        }
        if out.len() != entry.size || crc32fast::hash(&out) != entry.crc {
            return Err(Skip::Unreadable);
        }
        Ok(out)
    }
}
