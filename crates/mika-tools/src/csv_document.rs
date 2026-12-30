//! Local, explicit CSV typing. No active expressions come from input.
//! Records carry their original physical line interval, even with CRLF.
use crate::{
    text_document::{decode, detect, Charset, Detection},
    workbook::values::{day, LIMIT},
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
mod export;
#[cfg(test)]
mod tests;
const MAX_ROWS: usize = 2500;
const MAX_COLS: usize = 24;
type Result<T> = std::result::Result<T, CsvError>;

#[derive(Clone, Copy, Serialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CsvError {
    BadEncoding,
    TooLarge,
    Delimiter,
    Quotes,
    Columns,
    CsvShape,
    Headers,
    Unresolved,
    Readback,
    Overflow,
}
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Delimiter {
    Comma,
    Semicolon,
    Tab,
    Pipe,
}
impl Delimiter {
    fn byte(self) -> u8 {
        match self {
            Self::Comma => b',',
            Self::Semicolon => b';',
            Self::Tab => b'\t',
            Self::Pipe => b'|',
        }
    }
}
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Dialect {
    pub charset: Charset,
    pub delimiter: Delimiter,
}
#[derive(Clone, Copy, Serialize, Deserialize, Default, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Duplicates {
    #[default]
    Review,
    Keep,
    DropIdentical,
}
#[derive(Clone, Copy, Serialize, Deserialize, Default, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    #[default]
    Rubles,
    Thousands,
}
#[derive(Clone, Copy, Serialize, Deserialize, Default, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Rounding {
    #[default]
    Exact,
    Nearest,
    Truncate,
}
#[derive(Clone, Copy, Serialize, Deserialize, Default, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Schema {
    pub key: Option<usize>,
    pub date: Option<usize>,
    pub amount: Option<usize>,
    pub duplicates: Duplicates,
    pub unit: Unit,
    pub rounding: Rounding,
}
#[derive(Serialize, Debug, PartialEq, Eq, Clone)]
pub struct Guess {
    pub encoding: Detection,
    pub options: Vec<Delimiter>,
}
#[derive(Serialize, Debug, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Issue {
    Repeated,
    Conflicting,
    NoKey,
    BadDate,
    BadAmount,
    Fraction,
    Unit,
}
#[derive(Serialize, Debug, PartialEq, Eq, Clone)]
pub struct Record {
    pub start: usize,
    pub end: usize,
    pub raw: Vec<String>,
    pub active: Vec<usize>,
    pub kopecks: Option<i64>,
    pub date: Option<String>,
    pub duplicate: Option<usize>,
    pub excluded: bool,
    pub rounded: bool,
    pub issues: Vec<Issue>,
}
#[derive(Serialize, Debug, PartialEq, Eq, Clone)]
pub struct TypedPreview {
    pub headers: Vec<String>,
    pub rows: Vec<Record>,
    pub total: Option<i64>,
    pub schema: Schema,
    pub dialect: Dialect,
}
impl TypedPreview {
    pub fn ready(&self) -> bool {
        self.rows.iter().all(|r| r.issues.is_empty())
    }
}
pub fn sniff(bytes: &[u8]) -> Result<Guess> {
    let encoding = detect(bytes).map_err(|_| CsvError::BadEncoding)?;
    let (text, _) = decode(bytes, encoding.charset).map_err(|_| CsvError::BadEncoding)?;
    let options = [
        Delimiter::Semicolon,
        Delimiter::Comma,
        Delimiter::Tab,
        Delimiter::Pipe,
    ]
    .into_iter()
    .filter(|d| parse(&text, *d).is_ok())
    .collect::<Vec<_>>();
    if options.is_empty() {
        return Err(CsvError::Delimiter);
    }
    Ok(Guess { encoding, options })
}

/// The CSV reader accepts unclosed quotations. Require a closed field,
/// and track lines in the same forward pass. Empty lines remain unnumbered
/// as records, but count when referring the user back to the source.
fn spans(text: &str, delim: u8) -> Result<Vec<(usize, usize)>> {
    let mut positions = Vec::new();
    let (mut line, mut start) = (1, 1);
    let (mut quoted, mut closed, mut field, mut any) = (false, false, true, false);
    let mut it = text.bytes().peekable();
    while let Some(c) = it.next() {
        if c == b'\r' || c == b'\n' {
            if c == b'\r' && it.peek() == Some(&b'\n') {
                it.next();
            }
            if !quoted {
                if any {
                    positions.push((start, line));
                }
                if positions.len() > MAX_ROWS + 1 {
                    return Err(CsvError::TooLarge);
                }
                start = line + 1;
                field = true;
                closed = false;
                any = false;
            }
            line += 1;
            continue;
        }
        any = true;
        if quoted {
            if c == b'"' {
                if it.peek() == Some(&b'"') {
                    it.next();
                } else {
                    quoted = false;
                    closed = true;
                }
            }
        } else if c == delim {
            field = true;
            closed = false
        } else if c == b'"' && field {
            quoted = true;
            field = false
        } else if closed || c == b'"' {
            return Err(CsvError::Quotes);
        } else {
            field = false
        }
    }
    if quoted {
        return Err(CsvError::Quotes);
    }
    if any {
        positions.push((start, line))
    }
    if positions.len() > MAX_ROWS + 1 {
        return Err(CsvError::TooLarge);
    }
    Ok(positions)
}
struct Input {
    head: Vec<String>,
    data: Vec<(usize, usize, Vec<String>)>,
}
fn parse(text: &str, delimiter: Delimiter) -> Result<Input> {
    let positions = spans(text, delimiter.byte())?;
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter.byte())
        .has_headers(false)
        .from_reader(text.as_bytes());
    if positions.len() < 2 {
        return Err(CsvError::CsvShape);
    }
    let mut out = Input {
        head: Vec::new(),
        data: Vec::new(),
    };
    for (i, record) in reader.records().enumerate() {
        let row = record.map_err(|_| CsvError::Columns)?;
        if !(2..=MAX_COLS).contains(&row.len()) || row.iter().any(|field| field.len() > 8000) {
            return Err(CsvError::Columns);
        }
        let fields = row.iter().map(str::to_string).collect::<Vec<_>>();
        if i == 0 {
            if fields
                .iter()
                .any(|f| f.trim().is_empty() || f.chars().count() > 120)
            {
                return Err(CsvError::Headers);
            }
            out.head = fields;
        } else {
            let (a, b) = *positions.get(i).ok_or(CsvError::CsvShape)?;
            out.data.push((a, b, fields))
        }
    }
    if out.data.len() + 1 != positions.len() {
        return Err(CsvError::CsvShape);
    }
    Ok(out)
}

fn amount(input: &str, unit: Unit, rounding: Rounding) -> std::result::Result<(i64, bool), Issue> {
    let line = input
        .trim()
        .to_lowercase()
        .replace(['\u{a0}', '\u{202f}'], " ");
    let mut s = line.as_str();
    let suffix = [
        "тыс. руб.",
        "тыс. ₽",
        "тыс руб",
        "тыс ₽",
        "руб.",
        "руб",
        "₽",
        "rub",
    ]
    .iter()
    .find(|tail| s.ends_with(**tail));
    if let Some(suffix) = suffix {
        if suffix.starts_with("тыс") != (unit == Unit::Thousands) {
            return Err(Issue::Unit);
        }
        s = s[..s.len() - suffix.len()].trim_end();
    }
    let unsigned = s.strip_prefix(['-', '+']).unwrap_or(s);
    let (main, frac) = match unsigned.split_once(['.', ',']) {
        Some((_, "")) => return Err(Issue::BadAmount),
        Some(parts) => parts,
        None => (unsigned, ""),
    };
    let pieces = main.split(' ').collect::<Vec<_>>();
    if pieces[0].is_empty()
        || (pieces.len() > 1 && pieces[0].len() > 3)
        || pieces.iter().skip(1).any(|v| v.len() != 3)
    {
        return Err(Issue::BadAmount);
    }
    let body = pieces.concat();
    if body.len() > 15
        || frac.len() > 12
        || !body.bytes().chain(frac.bytes()).all(|v| v.is_ascii_digit())
    {
        return Err(Issue::BadAmount);
    }
    let count = if unit == Unit::Thousands { 5 } else { 2 };
    let (useful, excess) = frac.split_at(count.min(frac.len()));
    let mut value = format!("{body}{useful:0<count$}")
        .parse::<i64>()
        .map_err(|_| Issue::BadAmount)?;
    let rounded = excess.bytes().any(|v| v != b'0');
    if rounded {
        match rounding {
            Rounding::Exact => return Err(Issue::Fraction),
            Rounding::Nearest if excess.as_bytes()[0] >= b'5' => {
                value = value.checked_add(1).ok_or(Issue::BadAmount)?
            }
            _ => {}
        }
    }
    if value > LIMIT {
        return Err(Issue::BadAmount);
    }
    Ok((if s.starts_with('-') { -value } else { value }, rounded))
}

pub fn preview_import(bytes: &[u8], dialect: Dialect, schema: Schema) -> Result<TypedPreview> {
    let (text, _) = decode(bytes, dialect.charset).map_err(|_| CsvError::BadEncoding)?;
    let input = parse(&text, dialect.delimiter)?;
    let mut used = std::collections::HashSet::new();
    for i in [schema.date, schema.key, schema.amount]
        .into_iter()
        .flatten()
    {
        if i >= input.head.len() || !used.insert(i) {
            return Err(CsvError::Columns);
        }
    }
    let mut total = 0i128;
    let mut first = HashMap::new();
    let mut rows: Vec<Record> = vec![];
    let mut ready = true;
    for (start, end, raw) in input.data {
        let active = raw
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                s.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
                    .starts_with(['+', '-', '=', '@'])
                    .then_some(i)
            })
            .collect();
        let mut row = Record {
            start,
            end,
            raw,
            active,
            date: None,
            kopecks: None,
            duplicate: None,
            excluded: false,
            rounded: false,
            issues: vec![],
        };
        let key = if let Some(i) = schema.key {
            if row.raw[i].trim().is_empty() {
                row.issues.push(Issue::NoKey)
            }
            vec![row.raw[i].clone()]
        } else {
            row.raw.clone()
        };
        if let Some(&original) = first.get(&key) {
            let prior: &Record = &rows[original];
            row.duplicate = Some(prior.start);
            match schema.duplicates {
                Duplicates::Review => row.issues.push(Issue::Repeated),
                Duplicates::DropIdentical if row.raw == prior.raw => row.excluded = true,
                Duplicates::DropIdentical => row.issues.push(Issue::Conflicting),
                Duplicates::Keep => {}
            }
        } else {
            first.insert(key, rows.len());
        }
        if let Some(i) = schema.date {
            let raw = row.raw[i].trim();
            if let Some(v) =
                day(raw).filter(|d| raw.len() == 10 && d.to_string().as_str() > "1900-02-28")
            {
                row.date = Some(v.to_string());
            } else {
                row.issues.push(Issue::BadDate)
            }
        }
        if let Some(i) = schema.amount {
            match amount(&row.raw[i], schema.unit, schema.rounding) {
                Ok((value, rounded)) => {
                    row.kopecks = Some(value);
                    row.rounded = rounded;
                    if !row.excluded {
                        total += i128::from(value)
                    }
                }
                Err(reason) => row.issues.push(reason),
            }
        }
        ready &= row.issues.is_empty();
        rows.push(row)
    }
    if total.abs() > i128::from(LIMIT) {
        return Err(CsvError::Overflow);
    }
    Ok(TypedPreview {
        headers: input.head,
        rows,
        total: (schema.amount.is_some() && ready).then_some(total as i64),
        schema,
        dialect,
    })
}
