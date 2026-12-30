//! Passive workbook model shared by the two legacy readers. References are
//! local to a visible sheet. No native spreadsheet engine evaluates input.
use super::{Error, Result, MAX_TEXT};
use std::collections::{BTreeMap, HashSet};
mod formula;
mod odf;
pub(super) use odf::odf;
mod readback;
pub(super) use formula::{Formula, Ref};
pub(super) use readback::reopen;
pub(super) type Key = (u32, u32);
pub(super) const ROWS: u32 = 4096;
pub(super) const COLS: u32 = 256;
pub(super) const SHEETS: usize = 32;
pub(super) const CELLS: usize = 20000;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Cell {
    Text(String),
    Number(f64),
    Date(u32),
    Boolean(bool),
    Formula { expr: Formula, value: Option<f64> },
}
#[derive(Debug, Default, PartialEq, Clone)]
pub(super) struct Sheet {
    pub name: String,
    pub cells: BTreeMap<Key, Cell>,
}
#[derive(Debug, Default, PartialEq, Clone)]
pub(super) struct Workbook {
    pub sheets: Vec<Sheet>,
    pub objects: usize,
}
pub(super) fn safe_number(n: f64) -> Result<f64> {
    if n.is_finite() && n.abs() < 1.0e15 {
        Ok(n)
    } else {
        Err(Error::ImportLimit)
    }
}
pub(super) fn date(serial: f64) -> Result<u32> {
    if (61.0..=2_958_465.0).contains(&serial) && serial.trunc() == serial {
        Ok(serial as u32)
    } else {
        Err(Error::ImportLayout)
    }
}
pub(super) fn parse_date(s: &str) -> Result<u32> {
    let value =
        chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(|_| Error::ImportLayout)?;
    let epoch = chrono::NaiveDate::from_ymd_opt(1899, 12, 30).ok_or(Error::ImportCheck)?;
    date((value - epoch).num_days() as f64)
}
pub(super) fn label((row, col): Key) -> String {
    let mut head = String::new();
    let mut n = col;
    while n > 0 {
        n -= 1;
        head.insert(0, (b'A' + (n % 26) as u8) as char);
        n /= 26
    }
    format!("{head}{row}")
}
fn escaped_literal(s: &str) -> bool {
    s.as_bytes().windows(7).any(|v| {
        v[0] == b'_'
            && v[1].eq_ignore_ascii_case(&b'x')
            && v[2..6].iter().all(u8::is_ascii_hexdigit)
            && v[6] == b'_'
    })
}
impl Sheet {
    pub fn new(name: &str) -> Result<Self> {
        if name.is_empty()
            || escaped_literal(name)
            || name.trim() != name
            || name.chars().count() > 31
            || name.contains(['/', '\\', '[', ']', ':', '*', '?', '!'])
            || name.starts_with(['\'', '+', '-', '='])
            || name.ends_with('\'')
            || name.chars().any(char::is_control)
        {
            return Err(Error::ImportLayout);
        }
        Ok(Self {
            name: name.into(),
            ..Self::default()
        })
    }
    pub fn push(&mut self, (row, col): Key, cell: Cell) -> Result<()> {
        if row == 0 || col == 0 || row > ROWS || col > COLS || self.cells.len() >= CELLS {
            return Err(Error::ImportLimit);
        }
        if let Cell::Text(value) = &cell {
            if value.len() > 8192
                || escaped_literal(value)
                || value
                    .chars()
                    .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
            {
                return Err(Error::ImportLayout);
            }
        }
        if self.cells.insert((row, col), cell).is_some() {
            return Err(Error::ImportUnreadable);
        }
        Ok(())
    }
}
impl Workbook {
    pub fn check(&self) -> Result<()> {
        if self.sheets.is_empty() || self.sheets.len() > SHEETS {
            return Err(Error::ImportLimit);
        }
        let mut names = HashSet::new();
        let mut bytes = 0;
        let mut count = 0;
        for sheet in &self.sheets {
            if !names.insert(sheet.name.to_lowercase()) {
                return Err(Error::ImportLayout);
            }
            count += sheet.cells.len();
            for cell in sheet.cells.values() {
                if let Cell::Text(v) = cell {
                    bytes += v.len()
                }
            }
            if count > CELLS || bytes > MAX_TEXT {
                return Err(Error::ImportLimit);
            }
        }
        if count == 0 {
            return Err(Error::ImportUnreadable);
        }
        Ok(())
    }
    pub fn calculate(&mut self) -> Result<()> {
        self.check()?;
        let mut budget = 200_000;
        for sheet in &mut self.sheets {
            let mut values = BTreeMap::new();
            for (key, cell) in &mut sheet.cells {
                match cell {
                    Cell::Number(v) => {
                        values.insert(*key, *v);
                    }
                    Cell::Formula { expr, value } => {
                        let n = expr.result(&values, &mut budget)?;
                        values.insert(*key, n);
                        *value = Some(n);
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }
}
