//! Word 97-2003 main story. Resolve the CLX piece table, including files
//! which split the visible story across non-contiguous byte ranges.
use super::*;

fn story(data: &[u8], table: &[u8], count: u32) -> Result<String> {
    if count as usize > MAX_TEXT {
        return Err(Error::ImportLimit);
    }
    let mut clx = table;
    while clx.first() == Some(&1) {
        let bytes = 3 + usize::from(u16le(clx, 1)?);
        clx = clx.get(bytes..).ok_or(BAD)?;
    }
    if clx.first() != Some(&2) {
        return Err(BAD);
    }
    let size = u32le(clx, 1)? as usize;
    let entries = part(clx, 5, size)?;
    let n = size.checked_sub(4).ok_or(BAD)? / 12;
    if n > 16_384 || n * 12 + 4 != size || u32le(entries, 0)? != 0 {
        return Err(BAD);
    }
    let mut result = String::new();
    for i in 0..n {
        let start = u32le(entries, i * 4)?;
        let end = u32le(entries, (i + 1) * 4)?;
        if start >= end {
            return Err(BAD);
        }
        if start >= count {
            break;
        }
        let len = (end.min(count) - start) as usize;
        let offset = u32le(entries, 4 * (n + 1) + 8 * i + 2)?;
        if offset & 0x80000000 != 0 {
            return Err(BAD);
        }
        if offset & 0x40000000 != 0 {
            let bytes = part(data, ((offset & 0x3fff_ffff) / 2) as usize, len)?;
            let encoding = match u16le(data, 6)? & 0x03ff {
                0x19 => encoding_rs::WINDOWS_1251,
                0x09 => encoding_rs::WINDOWS_1252,
                _ if bytes.is_ascii() => encoding_rs::WINDOWS_1252,
                _ => return Err(Error::ImportLayout),
            };
            result.push_str(
                &encoding
                    .decode_without_bom_handling_and_without_replacement(bytes)
                    .ok_or(BAD)?,
            );
        } else {
            result.push_str(&utf16(part(data, offset as usize, len * 2)?)?);
        }
    }
    if result.encode_utf16().count() != count as usize || result.is_empty() {
        return Err(BAD);
    }
    if result.contains(['\u{13}', '\u{14}', '\u{15}']) {
        return Err(Error::ImportExternal);
    }
    Ok(result)
}
pub(super) fn read(file: &mut Compound<'_>) -> Result<Pages> {
    let data = stream(file, "WordDocument")?;
    let flags = u16le(&data, 10)?;
    if flags & 0x8d00 != 0 {
        return Err(Error::ImportProtected);
    }
    if u16le(&data, 0)? != 0xa5ec
        || !(0xc1..=0x112).contains(&u16le(&data, 2)?)
        || u16le(&data, 32)? != 14
        || u16le(&data, 62)? != 22
        || u16le(&data, 152)? < 34
    {
        return Err(BAD);
    }
    let table = stream(
        file,
        if flags & 0x200 != 0 {
            "1Table"
        } else {
            "0Table"
        },
    )?;
    let entry = |index: usize| -> Result<&[u8]> {
        let base = 154 + index * 8;
        part(
            &table,
            u32le(&data, base)? as usize,
            u32le(&data, base + 4)? as usize,
        )
    };
    // None of the input text fields, links, macros or objects is evaluated.
    for index in [16, 17, 18, 19, 20] {
        if !entry(index)?.is_empty() {
            return Err(Error::ImportExternal);
        }
    }
    let text = story(&data, entry(33)?, u32le(&data, 0x4c)?)?;
    let pictures = text.matches('\u{1}').count();
    let tables = (!text.contains('\u{7}')).then_some(0);
    let footnotes = (u32le(&data, 0x50)? == 0).then_some(0);
    let text = text
        .split(char::is_control)
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
        .collect();
    Ok(Pages {
        text,
        pictures: Some(pictures),
        tables,
        footnotes,
        ..Pages::default()
    })
}
