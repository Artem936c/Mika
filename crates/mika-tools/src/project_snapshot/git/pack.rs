//! Read bounded object chains from local Git packfiles. Only the selected
//! transfer can request a blob. No hooks or outside delta bases are used.
use super::*;
use flate2::read::ZlibDecoder;
use std::io::{Read, Seek, SeekFrom};

const MAX_OBJECT: usize = 4 << 20;
const MAX_INDEX: usize = 16 << 20;
const MAX_PACKS: usize = 16;
const MAX_CHAIN: usize = 16;
const TABLE: usize = 8 + 256 * 4;

pub(super) struct Packs {
    files: Vec<Pack>,
    compressed_left: usize,
}
struct Pack {
    path: PathBuf,
    file: fs::File,
    data: Vec<u8>,
    positions: Vec<(u64, usize)>,
    by_name: Vec<usize>,
    width: usize,
    end: u64,
}

fn word(data: &[u8], pos: usize) -> Option<usize> {
    Some(u32::from_be_bytes(data.get(pos..)?.first_chunk::<4>()?.to_owned()) as usize)
}

impl Packs {
    pub(super) fn open(scope: &ProjectScope, root: &Path, width: usize) -> Option<Self> {
        let dir = root.join(".git/objects/pack");
        if !scope.permits(&dir) || !ordinary(&dir).ok()?.is_dir() {
            return None;
        }
        let mut files = Vec::new();
        let mut available = MAX_INDEX;
        for (i, item) in fs::read_dir(dir).ok()?.enumerate() {
            if i > 512 || !scope.active() {
                return None;
            }
            let index = item.ok()?.path();
            let name = index.file_name()?.to_str()?;
            let Some(digest) = name
                .strip_prefix("pack-")
                .and_then(|s| s.strip_suffix(".idx"))
            else {
                continue;
            };
            if !valid_id(digest, width) || !scope.permits(&index) {
                continue;
            }
            if files.len() >= MAX_PACKS {
                return None;
            }
            let path = index.with_extension("pack");
            if !scope.permits(&path) {
                continue;
            }
            let data = load_bytes(&index, available as u64).ok()?;
            available = available.checked_sub(data.len())?;
            files.push(Pack::open(scope, path, width, digest, data)?);
        }
        Some(Self {
            files,
            compressed_left: 32 << 20,
        })
    }
    pub(super) fn read(
        &mut self,
        scope: &ProjectScope,
        id: &str,
        kind: &str,
        budget: &mut usize,
    ) -> Option<Vec<u8>> {
        let oid = id
            .as_bytes()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| u8::from_str_radix(std::str::from_utf8(b).ok()?, 16).ok())
            .collect::<Option<Vec<_>>>()?;
        for file in &mut self.files {
            if let Some(at) = file.find(&oid) {
                let mut chain = Chain {
                    scope,
                    kind,
                    bytes: budget,
                    compressed: &mut self.compressed_left,
                };
                return file.decode(at, MAX_CHAIN, &mut chain);
            }
        }
        None
    }
}

struct Chain<'a> {
    scope: &'a ProjectScope,
    kind: &'a str,
    bytes: &'a mut usize,
    compressed: &'a mut usize,
}

impl Pack {
    fn open(
        scope: &ProjectScope,
        path: PathBuf,
        width: usize,
        digest: &str,
        data: Vec<u8>,
    ) -> Option<Self> {
        if data.get(..8)? != b"\xfftOc\0\0\0\x02" {
            return None;
        }
        let n = word(&data, TABLE - 4)?;
        let (body, checksum) = data.split_at_checked(data.len().checked_sub(width)?)?;
        let (body, tail) = body.split_at_checked(body.len().checked_sub(width)?)?;
        if n > 250_000
            || body.len() < TABLE + n * (width + 8)
            || hex(tail) != digest
            || object_digest(&data[..data.len() - width], width) != checksum
        {
            return None;
        }
        let initial = ordinary(&path).ok()?;
        if !initial.is_file() || initial.len() < 12 + width as u64 {
            return None;
        }
        let mut file = crate::read_guard::open_single(&path, &initial)?;
        let end = initial.len() - width as u64;
        let mut hdr = [0; 12];
        file.read_exact(&mut hdr).ok()?;
        if &hdr[..4] != b"PACK" || !matches!(word(&hdr, 4)?, 2 | 3) || word(&hdr, 8)? != n {
            return None;
        }
        file.seek(SeekFrom::Start(end)).ok()?;
        let mut trailer = vec![0; width];
        file.read_exact(&mut trailer).ok()?;
        if trailer != tail {
            return None;
        }
        let mut positions = Vec::with_capacity(n);
        let offsets = TABLE + n * (width + 4);
        for i in 0..n {
            if i % 1024 == 0 && !scope.active() {
                return None;
            }
            let off = word(body, offsets + i * 4)?;
            let position = if off & 0x80000000 != 0 {
                let slot = (offsets + n * 4).checked_add((off & 0x7fff_ffff).checked_mul(8)?)?;
                u64::from_be_bytes(*body.get(slot..)?.first_chunk::<8>()?)
            } else {
                off as u64
            };
            if position < 12 || position >= end {
                return None;
            }
            positions.push((position, i));
        }
        positions.sort_unstable();
        let mut by_name = vec![0; n];
        for (at, &(_, i)) in positions.iter().enumerate() {
            by_name[i] = at;
        }
        Some(Self {
            path,
            file,
            data,
            positions,
            by_name,
            width,
            end,
        })
    }
    fn oid(&self, i: usize) -> &[u8] {
        &self.data[TABLE + i * self.width..TABLE + (i + 1) * self.width]
    }
    fn find(&self, oid: &[u8]) -> Option<usize> {
        let mut lo = 0;
        let mut hi = self.positions.len();
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            match self.oid(mid).cmp(oid) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => return self.by_name.get(mid).copied(),
            }
        }
        None
    }
    fn decode(&mut self, at: usize, remaining: usize, chain: &mut Chain<'_>) -> Option<Vec<u8>> {
        if remaining == 0 || !chain.scope.permits(&self.path) {
            return None;
        }
        let &(offset, i) = self.positions.get(at)?;
        let end = self.positions.get(at + 1).map(|p| p.0).unwrap_or(self.end);
        let length = usize::try_from(end.checked_sub(offset)?).ok()?;
        if length > MAX_OBJECT + 65536 {
            return None;
        }
        *chain.compressed = chain.compressed.checked_sub(length)?;
        let mut bytes = vec![0; length];
        self.file.seek(SeekFrom::Start(offset)).ok()?;
        self.file.read_exact(&mut bytes).ok()?;
        let crc = word(
            &self.data,
            TABLE + self.positions.len() * self.width + i * 4,
        )?;
        if crc32fast::hash(&bytes) as usize != crc || !chain.scope.active() {
            return None;
        }
        let mut src = bytes.as_slice();
        let tag = (src.first()? >> 4) & 7;
        let len = length_field(&mut src, 4)?;
        if len > MAX_OBJECT {
            return None;
        }
        let base = match (tag, chain.kind) {
            (1, "commit") | (2, "tree") | (3, "blob") => None,
            (6, _) => {
                let absolute = offset.checked_sub(distance(&mut src)?)?;
                let idx = self
                    .positions
                    .binary_search_by_key(&absolute, |p| p.0)
                    .ok()?;
                if idx >= at {
                    return None;
                }
                Some(idx)
            }
            (7, _) => {
                let (oid, rest) = src.split_at_checked(self.width)?;
                src = rest;
                Some(self.find(oid)?)
            }
            _ => return None,
        };
        *chain.bytes = chain.bytes.checked_sub(len)?;
        let mut inflated = Vec::new();
        let mut decoder = ZlibDecoder::new(src);
        decoder
            .by_ref()
            .take(len as u64 + 1)
            .read_to_end(&mut inflated)
            .ok()?;
        if inflated.len() != len || decoder.total_in() != src.len() as u64 {
            return None;
        }
        let object = if let Some(pos) = base {
            let parent = self.decode(pos, remaining - 1, chain)?;
            delta(&parent, &inflated, chain.bytes)?
        } else {
            inflated
        };
        let mut full = format!("{} {}\0", chain.kind, object.len()).into_bytes();
        full.extend_from_slice(&object);
        if !chain.scope.active() || object_digest(&full, self.width) != self.oid(i) {
            return None;
        }
        Some(object)
    }
}

fn byte(src: &mut &[u8]) -> Option<u8> {
    let (b, r) = src.split_first()?;
    *src = r;
    Some(*b)
}
fn length_field(src: &mut &[u8], bits: usize) -> Option<usize> {
    let mut b = byte(src)?;
    let mut value = b as usize & ((1 << bits) - 1);
    let mut size = bits;
    while b & 0x80 != 0 {
        if size > 25 {
            return None;
        }
        b = byte(src)?;
        value |= usize::from(b & 127) << size;
        size += 7;
    }
    Some(value)
}
fn distance(src: &mut &[u8]) -> Option<u64> {
    let mut b = byte(src)?;
    let mut d = u64::from(b & 127);
    while b & 128 != 0 {
        b = byte(src)?;
        d = d
            .checked_add(1)?
            .checked_mul(128)?
            .checked_add(u64::from(b & 127))?;
    }
    Some(d)
}
fn delta(parent: &[u8], mut src: &[u8], budget: &mut usize) -> Option<Vec<u8>> {
    if length_field(&mut src, 7)? != parent.len() {
        return None;
    }
    let size = length_field(&mut src, 7)?;
    if size > MAX_OBJECT {
        return None;
    }
    *budget = budget.checked_sub(size)?;
    let mut result = Vec::with_capacity(size);
    while !src.is_empty() {
        let command = byte(&mut src)?;
        let block = if command & 128 != 0 {
            let mut args = [0u8; 7];
            for (i, x) in args.iter_mut().enumerate() {
                if command & (1 << i) != 0 {
                    *x = byte(&mut src)?
                }
            }
            let start = u32::from_le_bytes(*args.first_chunk::<4>()?) as usize;
            let n = u32::from_le_bytes([args[4], args[5], args[6], 0]) as usize;
            parent.get(start..)?.get(..if n == 0 { 65536 } else { n })?
        } else if command != 0 {
            let (literal, tail) = src.split_at_checked(command as usize)?;
            src = tail;
            literal
        } else {
            return None;
        };
        if result.len() + block.len() > size {
            return None;
        }
        result.extend_from_slice(block)
    }
    (result.len() == size).then_some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pack_deltas_obey_copy_bounds_and_budget() {
        let mut budget = 16;
        let ok = [4, 6, 0x91, 1, 3, 3, b'x', b'y', b'z'];
        assert_eq!(delta(b"abcd", &ok, &mut budget).unwrap(), b"bcdxyz");
        assert_eq!(budget, 10);
        for bad in [
            &[4, 2, 0x91, 3, 2][..],
            &[3, 1, 1, 1],
            &[4, 2, 0],
            &[4, 1, 2, 3],
            &[4, 128],
            &[4, 255, 255, 255, 255, 127],
        ] {
            let mut cap = 1024;
            assert!(delta(b"abcd", bad, &mut cap).is_none());
        }
        let mut tiny = 5;
        assert!(delta(b"abcd", &ok, &mut tiny).is_none());
        assert_eq!(distance(&mut [0x81, 0x01].as_slice()), Some(257));
        assert_eq!(distance(&mut [0xff; 32].as_slice()), None);
    }
}
