//! Visible BIFF8 worksheets. Reject unknown value records, continuations,
//! named expressions and auxiliary streams instead of inferring lost cells.
use super::*;
use crate::document_import::sheet::{self, Cell, Formula, Ref, Sheet, Workbook};
use std::collections::BTreeMap;

fn wide_string(b: &[u8], units: usize) -> Result<(String, usize)> {
    if units > 8192 {
        return Err(Error::ImportLimit);
    }
    match b.first() {
        Some(0) => Ok((
            part(b, 1, units)?.iter().map(|v| char::from(*v)).collect(),
            units + 1,
        )),
        Some(1) => Ok((utf16(part(b, 1, units * 2)?)?, units * 2 + 1)),
        _ => Err(Error::ImportLayout),
    }
}
fn word(s: &[u8]) -> Result<(String, usize)> {
    let (v, n) = wide_string(s.get(2..).ok_or(BAD)?, u16le(s, 0)? as usize)?;
    Ok((v, n + 2))
}
fn rk(data: u32) -> Result<f64> {
    let number = if data & 2 != 0 {
        f64::from((data as i32) >> 2)
    } else {
        f64::from_bits(u64::from(data & !3) << 32)
    };
    sheet::safe_number(if data & 1 == 0 { number } else { number / 100. })
}
fn numeric(b: &[u8], i: usize) -> Result<f64> {
    sheet::safe_number(f64::from_le_bytes(
        part(b, i, 8)?.try_into().map_err(|_| BAD)?,
    ))
}
fn formula(b: &[u8]) -> Result<Formula> {
    let invalid = Error::ImportFormula;
    let cell = |row: usize, col: usize| -> Result<Ref> {
        let r = u32::from(u16le(b, row)?) + 1;
        let flags = u16le(b, col)?;
        let c = u32::from(flags & 0x3fff) + 1;
        if r > sheet::ROWS || c > sheet::COLS {
            return Err(invalid);
        }
        Ok(Ref {
            key: (r, c),
            abs_col: flags & 0x4000 == 0,
            abs_row: flags & 0x8000 == 0,
        })
    };
    match b {
        [0x24 | 0x44 | 0x64, _, _, _, _, 0x24 | 0x44 | 0x64, _, _, _, _, op] => {
            let op = match op {
                3 => '+',
                4 => '-',
                5 => '*',
                6 => '/',
                _ => return Err(invalid),
            };
            Ok(Formula::Pair(cell(1, 3)?, op, cell(6, 8)?))
        }
        [0x25 | 0x45 | 0x65, _, _, _, _, _, _, _, _, 0x19, 0x10, 0, 0]
        | [0x25 | 0x45 | 0x65, _, _, _, _, _, _, _, _, 0x22 | 0x42 | 0x62, 1, 4, 0] => {
            Ok(Formula::Sum(cell(1, 5)?, cell(3, 7)?))
        }
        _ => Err(invalid),
    }
}
#[derive(Default)]
struct Catalog {
    sheets: Vec<(usize, String)>,
    strings: Vec<String>,
    formats: BTreeMap<u16, String>,
    styles: Vec<u16>,
}
impl Catalog {
    fn bounds(&mut self, p: &[u8]) -> Result<()> {
        if self.sheets.len() >= sheet::SHEETS {
            return Err(Error::ImportLimit);
        }
        if p.get(4) != Some(&0) {
            return Err(Error::ImportHidden);
        }
        match p.get(5) {
            Some(0) => {}
            Some(1 | 6) => return Err(Error::ImportMacro),
            _ => return Err(Error::ImportObject),
        }
        let len = *p.get(6).ok_or(BAD)? as usize;
        let (value, n) = wide_string(p.get(7..).ok_or(BAD)?, len)?;
        if n + 7 != p.len() {
            return Err(BAD);
        }
        self.sheets.push((u32le(p, 0)? as usize, value));
        Ok(())
    }
    fn string_table(&mut self, p: &[u8]) -> Result<()> {
        let count = u32le(p, 4)? as usize;
        if !self.strings.is_empty() || count > sheet::CELLS {
            return Err(Error::ImportLimit);
        }
        let mut i = 8;
        for _ in 0..count {
            let (v, n) = word(p.get(i..).ok_or(BAD)?)?;
            self.strings.push(v);
            i += n;
        }
        if i != p.len() {
            return Err(BAD);
        }
        Ok(())
    }
    fn number(&self, style: u16, n: f64) -> Result<Cell> {
        let id = *self.styles.get(style as usize).ok_or(BAD)?;
        let date = match id {
            14..=17 => true,
            0..=13 | 37..=49 => false,
            _ => {
                let pattern = self
                    .formats
                    .get(&id)
                    .ok_or(Error::ImportLayout)?
                    .to_ascii_lowercase();
                if pattern.contains(';') {
                    return Err(Error::ImportHidden);
                }
                if pattern == "general" || pattern.chars().all(|ch| "#0., +-()".contains(ch)) {
                    false
                } else if pattern.contains('y')
                    && pattern.contains('d')
                    && pattern.chars().all(|ch| "ymd./- ".contains(ch))
                {
                    true
                } else {
                    return Err(Error::ImportLayout);
                }
            }
        };
        if date {
            Ok(Cell::Date(sheet::date(n)?))
        } else {
            Ok(Cell::Number(n))
        }
    }
    fn value(&self, tag: u16, p: &[u8], budget: &mut usize) -> Result<Cell> {
        let style = u16le(p, 4)?;
        match tag {
            0x00fd => {
                let v = self.strings.get(u32le(p, 6)? as usize).ok_or(BAD)?;
                *budget = budget.checked_sub(v.len()).ok_or(Error::ImportLimit)?;
                Ok(Cell::Text(v.clone()))
            }
            0x0203 => self.number(style, numeric(p, 6)?),
            0x027e => self.number(style, rk(u32le(p, 6)?)?),
            0x0205 if p.get(7) == Some(&0) => Ok(Cell::Boolean(*p.get(6).ok_or(BAD)? != 0)),
            0x0006 => {
                let n = u16le(p, 20)? as usize;
                if p.len() != 22 + n {
                    return Err(Error::ImportFormula);
                }
                let expr = formula(part(p, 22, n)?)?;
                let value = if u16le(p, 12)? == 0xffff {
                    if p[6] != 3 {
                        return Err(Error::ImportFormula);
                    }
                    None
                } else {
                    Some(numeric(p, 6)?)
                };
                if !matches!(
                    self.number(style, value.unwrap_or(1000.0))?,
                    Cell::Number(_)
                ) {
                    return Err(Error::ImportFormula);
                }
                Ok(Cell::Formula { expr, value })
            }
            _ => Err(Error::ImportLayout),
        }
    }
}
fn ordinary(tag: u16) -> bool {
    matches!(tag,
        0x000c..=0x0011|0x0014|0x0015|0x001a|0x001b|0x0026..=0x002b|
        0x0031|0x003d|0x0040|0x0042|0x005c|0x005f|0x0080..=0x0084|0x008d|
        0x0092|0x009c|0x00a1|0x00be|0x00c1|0x00d7|0x00da|0x00dd|0x00e1|
        0x00e2|0x00ff|0x013d|0x0160|0x0161|0x01af|0x01b7|0x01bc|
        0x0200|0x0201|0x020b|0x0225|0x023e|0x0293|0x0862|0x087c)
}
pub(super) fn read(data: &[u8]) -> Result<Workbook> {
    let mut catalog = Catalog::default();
    let mut book = Workbook::default();
    let mut budget = MAX_TEXT;
    let mut i = 0;
    let mut count = 0;
    let mut in_stream = false;
    while i < data.len() {
        let offset = i;
        let tag = u16le(data, i)?;
        let n = u16le(data, i + 2)? as usize;
        if tag == 0 && n == 0 && !in_stream && data[i..].iter().all(|&x| x == 0) {
            break;
        }
        if n > 8224 {
            return Err(Error::ImportLimit);
        }
        let p = part(data, i + 4, n)?;
        i += 4 + n;
        if !in_stream && tag != 0x0809 {
            return Err(BAD);
        }
        match tag {
            0x0809 => {
                if in_stream || u16le(p, 0)? != 0x0600 {
                    return Err(Error::ImportLayout);
                }
                match u16le(p, 2)? {
                    5 if offset == 0 => {}
                    0x10 => {
                        let name = catalog
                            .sheets
                            .iter()
                            .find_map(|(at, name)| (*at == offset).then_some(name))
                            .ok_or(BAD)?;
                        book.sheets.push(Sheet::new(name)?);
                    }
                    6 | 0x40 => return Err(Error::ImportMacro),
                    _ => return Err(Error::ImportLayout),
                }
                in_stream = true;
            }
            0x000a => in_stream = false,
            0x002f | 0x005b => return Err(Error::ImportProtected),
            0x0012 | 0x0013 | 0x0019 | 0x0063 if u16le(p, 0)? != 0 => {
                return Err(Error::ImportProtected)
            }
            0x0012 | 0x0013 | 0x0019 | 0x0063 => {}
            0x00d3 | 0x01ba => return Err(Error::ImportMacro),
            0x0017 | 0x0023 | 0x01ae | 0x01b8 => return Err(Error::ImportExternal),
            0x0018 | 0x0221 | 0x04bc => return Err(Error::ImportFormula),
            0x005d | 0x00eb | 0x00ec => return Err(Error::ImportObject),
            0x0022 if u16le(p, 0)? == 0 => {}
            0x0208 => {
                if u16le(p, 12)? & 32 != 0 {
                    return Err(Error::ImportHidden);
                }
            }
            0x007d => {
                if u16le(p, 8)? & 1 != 0 || u16le(p, 4)? == 0 {
                    return Err(Error::ImportHidden);
                }
            }
            0x0085 => catalog.bounds(p)?,
            0x00fc => catalog.string_table(p)?,
            0x041e => {
                let id = u16le(p, 0)?;
                if catalog.formats.insert(id, word(&p[2..])?.0).is_some() {
                    return Err(BAD);
                }
            }
            0x00e0 => {
                if u16le(p, 4)? & 2 != 0 {
                    return Err(Error::ImportHidden);
                }
                catalog.styles.push(u16le(p, 2)?)
            }
            0x0006 | 0x00fd | 0x0203 | 0x027e | 0x0205 | 0x00bd => {
                let row = u32::from(u16le(p, 0)?) + 1;
                let col = u32::from(u16le(p, 2)?) + 1;
                let sheet = book.sheets.last_mut().ok_or(BAD)?;
                let mut put = |index: u32, cell: Cell| -> Result<()> {
                    count += 1;
                    if count > sheet::CELLS {
                        return Err(Error::ImportLimit);
                    }
                    sheet.push((row, index), cell)
                };
                if tag == 0x00bd {
                    if n < 12
                        || !(n - 6).is_multiple_of(6)
                        || u32::from(u16le(p, n - 2)?) + 2 != col + ((n - 6) / 6) as u32
                    {
                        return Err(BAD);
                    }
                    for (j, item) in p[4..n - 2].as_chunks::<6>().0.iter().enumerate() {
                        put(
                            col + j as u32,
                            catalog.number(u16le(item, 0)?, rk(u32le(item, 2)?)?)?,
                        )?;
                    }
                } else {
                    put(col, catalog.value(tag, p, &mut budget)?)?
                }
            }
            _ if ordinary(tag) => {}
            _ => return Err(Error::ImportLayout),
        }
    }
    if in_stream || book.sheets.len() != catalog.sheets.len() {
        return Err(BAD);
    }
    book.sheets
        .sort_by_key(|s| catalog.sheets.iter().position(|(_, name)| *name == s.name));
    book.check()?;
    Ok(book)
}
