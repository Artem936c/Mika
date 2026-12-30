//! Local structural check of an existing export chosen in the native
//! picker. It doesn't decode tracks, follow references or scan directories.
use std::io::{Read, Seek, SeekFrom};

type R<T> = Option<T>;
pub fn complete(input: &mut (impl Read + Seek), extension: &str) -> bool {
    let Ok(len) = input.seek(SeekFrom::End(0)) else {
        return false;
    };
    let ext = extension.to_ascii_lowercase();
    match ext.as_str() {
        "mp4" | "mov" | "m4v" => movie(input, len, ext != "mov") == Some(true),
        "wav" => wave(input, len) == Some(true),
        _ => false,
    }
}
fn read<const N: usize>(r: &mut (impl Read + Seek), start: u64) -> R<[u8; N]> {
    r.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = [0; N];
    r.read_exact(&mut buf).ok()?;
    Some(buf)
}
fn atom(r: &mut (impl Read + Seek), pos: u64, end: u64) -> R<([u8; 4], u64, u64)> {
    if end.checked_sub(pos)? < 8 {
        return None;
    }
    let data = read::<8>(r, pos)?;
    let (len, head) = match u32::from_be_bytes(data[..4].try_into().ok()?) {
        // Size zero permits data through EOF, unsuitable as proof of completion.
        0 => return None,
        1 => (u64::from_be_bytes(read(r, pos + 8)?), 16),
        n => (u64::from(n), 8),
    };
    if len < head || len > end - pos {
        return None;
    }
    Some((data[4..].try_into().ok()?, pos + head, pos + len))
}
fn movie(r: &mut (impl Read + Seek), end: u64, brand: bool) -> R<bool> {
    let (mut ftyp, mut mdat, mut moov) = (false, false, false);
    let mut pos = 0;
    let mut remaining = 4096u32;
    while pos < end {
        remaining = remaining.checked_sub(1)?;
        let (kind, body, next) = atom(r, pos, end)?;
        match &kind {
            b"ftyp" => ftyp = next - body >= 8,
            b"mdat" => mdat |= next > body,
            b"moov" => {
                if moov {
                    return None;
                }
                let (mut header, mut track) = (false, false);
                let mut inner = body;
                while inner < next {
                    remaining = remaining.checked_sub(1)?;
                    let (key, start, limit) = atom(r, inner, next)?;
                    if &key == b"mvhd" && limit - start >= 100 {
                        header = true
                    }
                    if &key == b"trak" && limit - start >= 92 {
                        track = true
                    }
                    inner = limit;
                }
                if !(header && track) {
                    return None;
                }
                moov = true;
            }
            _ => (),
        }
        pos = next;
    }
    Some((ftyp || !brand) && moov && mdat)
}
fn wave(r: &mut (impl Read + Seek), end: u64) -> R<bool> {
    let riff = read::<12>(r, 0)?;
    if &riff[..4] != b"RIFF"
        || &riff[8..] != b"WAVE"
        || u64::from(u32::from_le_bytes(riff[4..8].try_into().ok()?)) + 8 != end
    {
        return None;
    }
    let mut pos = 12;
    let mut alignment = None;
    let mut data = false;
    for _ in 0..4096 {
        if pos == end {
            return Some(data);
        }
        let chunk = read::<8>(r, pos)?;
        let len = u64::from(u32::from_le_bytes(chunk[4..].try_into().ok()?));
        pos += 8;
        if pos + len > end {
            return None;
        }
        match &chunk[..4] {
            b"fmt " if alignment.is_none() && len >= 16 => {
                let fmt = read::<16>(r, pos)?;
                let a = u16::from_le_bytes([fmt[12], fmt[13]]);
                if a == 0 || fmt[2..4] == [0, 0] || fmt[4..8] == [0; 4] {
                    return None;
                }
                alignment = Some(u64::from(a));
            }
            b"data" => {
                if len == 0 || len % alignment? != 0 {
                    return None;
                }
                data = true;
            }
            _ => (),
        }
        pos += len + len % 2;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    #[test]
    fn not_just_a_magic_string() {
        for data in [
            b"RIFFxxxxWAVEfmt data".as_slice(),
            b"\0\0\0\x08moov\0\0\0\x08mdat",
            b"\0\0\0\x01mdat\xff\xff\xff\xff\xff\xff\xff\xff",
        ] {
            for ext in ["mp4", "mov", "wav"] {
                assert!(!complete(&mut Cursor::new(data), ext));
            }
        }
    }
    #[test]
    #[ignore = "set MIKA_EXPORT_TEST to a directory with small ffmpeg export.mp4, export.mov and export.wav"]
    fn real_exports_and_every_short_prefix() {
        let path = std::path::PathBuf::from(std::env::var_os("MIKA_EXPORT_TEST").unwrap());
        for ext in ["mp4", "mov", "wav"] {
            let b = std::fs::read(path.join(format!("export.{ext}"))).unwrap();
            assert!(complete(&mut Cursor::new(&b), ext));
            assert!(!complete(&mut Cursor::new(&b), "exe"));
            for i in 0..b.len() {
                assert!(!complete(&mut Cursor::new(&b[..i]), ext), "{ext} {i}");
            }
        }
    }
}
