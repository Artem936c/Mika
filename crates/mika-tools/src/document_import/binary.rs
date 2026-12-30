//! Bounded legacy Office readers. A compound document is accepted only if it
//! contains the expected top-level streams and no nested storage or project.
use super::*;
use std::io::{Cursor, Read};
mod slides;
mod word;
mod xls;
const BAD: Error = Error::ImportUnreadable;
type Compound<'a> = cfb::CompoundFile<Cursor<&'a [u8]>>;

fn part(b: &[u8], offset: usize, len: usize) -> Result<&[u8]> {
    b.get(offset..offset.checked_add(len).ok_or(BAD)?)
        .ok_or(BAD)
}
fn u16le(b: &[u8], i: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(
        part(b, i, 2)?.try_into().map_err(|_| BAD)?,
    ))
}
fn u32le(b: &[u8], i: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(
        part(b, i, 4)?.try_into().map_err(|_| BAD)?,
    ))
}
fn utf16(s: &[u8]) -> Result<String> {
    if !s.len().is_multiple_of(2) || s.len() > 2 * MAX_TEXT {
        return Err(Error::ImportLimit);
    }
    let u: Vec<_> = s
        .as_chunks::<2>()
        .0
        .iter()
        .map(|v| u16::from_le_bytes(*v))
        .collect();
    String::from_utf16(&u).map_err(|_| BAD)
}
fn stream(file: &mut Compound<'_>, name: &str) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    file.open_stream(name)
        .map_err(|_| BAD)?
        .take(MAX_INPUT + 1)
        .read_to_end(&mut out)
        .map_err(|_| BAD)?;
    if out.len() as u64 > MAX_INPUT {
        return Err(Error::ImportLimit);
    }
    Ok(out)
}
fn checked(format: Format, bytes: &[u8]) -> Result<Compound<'_>> {
    // Writer and Impress may produce adjacent red directory nodes. Accept
    // their directory for reading only. The original envelope is discarded.
    let file = cfb::CompoundFile::open(Cursor::new(bytes)).map_err(|_| BAD)?;
    let mut remaining = MAX_INPUT;
    for (i, entry) in file.walk().enumerate() {
        if i > 64 {
            return Err(Error::ImportLimit);
        }
        if entry.path() == std::path::Path::new("/") {
            continue;
        }
        let name = entry.name();
        let low = name.to_ascii_lowercase();
        if low.contains("vba") || low.contains("macro") {
            return Err(Error::ImportMacro);
        }
        if low.contains("encrypt") || low.contains("signature") || low.contains("dataspaces") {
            return Err(Error::ImportProtected);
        }
        if !entry.is_stream() {
            return Err(Error::ImportObject);
        }
        remaining = remaining
            .checked_sub(entry.len())
            .ok_or(Error::ImportLimit)?;
        if matches!(
            name,
            "\u{1}Ole"
                | "\u{1}CompObj"
                | "\u{5}SummaryInformation"
                | "\u{5}DocumentSummaryInformation"
        ) {
            continue;
        }
        let allowed = match format {
            Format::Doc => matches!(name, "WordDocument" | "Data" | "0Table" | "1Table"),
            Format::Ppt => matches!(name, "Pictures" | "Current User" | "PowerPoint Document"),
            Format::Xls => name == "Workbook",
            _ => false,
        };
        if !allowed {
            return Err(Error::ImportObject);
        }
    }
    Ok(file)
}
pub(super) fn input(format: Format, bytes: &[u8]) -> Result<Inventory> {
    let mut file = checked(format, bytes)?;
    match format {
        Format::Doc => Ok(Inventory::Pages(word::read(&mut file)?)),
        Format::Ppt => Ok(Inventory::Pages(slides::read(&mut file)?)),
        Format::Xls => Ok(Inventory::Book(xls::read(&stream(&mut file, "Workbook")?)?)),
        _ => Err(BAD),
    }
}

/// Give the helper only the accepted primary streams. This removes property
/// sets, directory slack, historical allocations and OLE activation metadata.
pub(super) fn canonical(bytes: &[u8], format: Format) -> Result<Vec<u8>> {
    use std::io::Write;
    let mut source = checked(format, bytes)?;
    let mut clean =
        cfb::CompoundFile::create_with_version(source.version(), Cursor::new(Vec::new()))
            .map_err(|_| BAD)?;
    let allowed = &match format {
        Format::Doc => [
            "WordDocument",
            if u16le(&stream(&mut source, "WordDocument")?, 10)? & 0x200 != 0 {
                "1Table"
            } else {
                "0Table"
            },
            "Data",
        ],
        Format::Ppt => ["Current User", "PowerPoint Document", "Pictures"],
        _ => return Err(BAD),
    };
    for name in allowed {
        if source.is_stream(name) {
            let data = stream(&mut source, name)?;
            clean
                .create_stream(name)
                .and_then(|mut out| out.write_all(&data))
                .map_err(|_| BAD)?;
        }
    }
    clean.flush().map_err(|_| BAD)?;
    let out = clean.into_inner().into_inner();
    if out.len() > MAX_OUTPUT {
        return Err(Error::ImportLimit);
    }
    let mut read = cfb::CompoundFile::open_strict(Cursor::new(out.as_slice())).map_err(|_| BAD)?;
    for name in allowed {
        if source.is_stream(name) && stream(&mut source, name)? != stream(&mut read, name)? {
            return Err(Error::ImportCheck);
        }
    }
    Ok(out)
}
