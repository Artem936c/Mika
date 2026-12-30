//! Word geometry is the source of row and column boundaries. The arithmetic
//! check is a second observation. It never supplies a missing digit.
use crate::{
    page_layout::{Rect, Status},
    sys::OcrWord,
};
use serde::Serialize;

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Cell {
    pub text: String,
    pub area: Rect,
    pub original: Rect,
    pub suggestion: Option<String>,
    pub confirmed: Option<String>,
}
impl Cell {
    pub fn value(&self) -> Option<&str> {
        self.confirmed
            .as_deref()
            .or_else(|| self.suggestion.is_none().then_some(&self.text))
    }
}
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Product {
    pub quantity: String,
    pub price: String,
    pub expected: String,
    pub matches: Option<bool>,
}
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Row {
    pub cells: Vec<Cell>,
    pub check: Option<Product>,
    pub shifted: bool,
    pub repeated: bool,
    pub header: bool,
    /// None means the cell is too far from every known header.
    pub columns: Vec<Option<usize>>,
    pub invalid: bool,
    #[serde(skip)]
    product_columns: Option<[usize; 3]>,
}

impl Row {
    pub(crate) fn verify(&mut self) {
        self.check = self
            .product_columns
            .and_then(|indices| product(&self.cells, indices));
        self.invalid = self.product_columns.is_some() && self.check.is_none();
    }
    pub(crate) fn ready(&self) -> bool {
        !self.shifted
            && !self.invalid
            && self.cells.iter().all(|c| c.value().is_some())
            && self.check.as_ref().is_none_or(|c| c.matches == Some(true))
    }
}

fn scalar(value: &str) -> &str {
    let value = value.trim();
    ["₽", "руб.", "руб", "RUB", "шт.", "шт", "pcs"]
        .iter()
        .find_map(|unit| value.strip_suffix(unit))
        .unwrap_or(value)
        .trim()
}

fn confused(text: &str) -> Option<String> {
    let value = scalar(text);
    if !value.contains(['O', 'o', 'О', 'о'])
        || !value.bytes().any(|c| c.is_ascii_digit())
        || !value.chars().all(|c| {
            c.is_ascii_digit()
                || c.is_whitespace()
                || matches!(c, 'O' | 'o' | 'О' | 'о' | ',' | '.' | '-' | '+')
        })
    {
        return None;
    }
    Some(text.replace(['O', 'o', 'О', 'о'], "0"))
}

// Signed, grouped decimal. Multiplication is exact at the hundredth scale.
// Oversized, ambiguous and malformed groups are not rounded or guessed.
fn scaled(input: &str) -> Option<i64> {
    let n = scalar(input);
    let sign = if n.starts_with('-') { -1 } else { 1 };
    let n = n.strip_prefix(['+', '-']).unwrap_or(n);
    let (whole, fraction) = match n.split_once([',', '.']) {
        None => (n, 0),
        Some((a, b)) if b.len() <= 2 && !b.is_empty() && b.bytes().all(|c| c.is_ascii_digit()) => (
            a,
            b.parse::<i64>().ok()? * if b.len() == 1 { 10 } else { 1 },
        ),
        _ => return None,
    };
    let mut groups = whole.split_whitespace();
    let first = groups.next()?;
    if !first.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let mut base = first.parse::<i64>().ok()?;
    for part in groups {
        if first.len() > 3 || part.len() != 3 || !part.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        base = base.checked_mul(1000)?.checked_add(part.parse().ok()?)?;
    }
    Some(sign * base.checked_mul(100)?.checked_add(fraction)?)
}

fn product(cells: &[Cell], [quantity, price, amount]: [usize; 3]) -> Option<Product> {
    let q = cells.get(quantity)?.value()?;
    let p = cells.get(price)?.value()?;
    let amount = cells.get(amount)?;
    let product = i128::from(scaled(q)?) * i128::from(scaled(p)?);
    if product % 100 != 0 {
        return None;
    }
    let cents = i64::try_from(product / 100).ok()?;
    let expected = if cents % 100 == 0 {
        (cents / 100).to_string()
    } else {
        let a = cents.unsigned_abs();
        format!(
            "{}{}.{:02}",
            if cents < 0 { "-" } else { "" },
            a / 100,
            a % 100
        )
    };
    Some(Product {
        quantity: q.into(),
        price: p.into(),
        expected,
        matches: amount.value().map(|s| scaled(s) == Some(cents)),
    })
}

pub(crate) fn bounds(word: &OcrWord, w: u32, h: u32) -> Result<Rect, Status> {
    let (x, y, r, b) = (
        word.x.floor(),
        word.y.floor(),
        (word.x + word.w).ceil(),
        (word.y + word.h).ceil(),
    );
    if ![x, y, r, b].into_iter().all(f32::is_finite)
        || x < 0.
        || y < 0.
        || r <= x
        || b <= y
        || r > w as f32
        || b > h as f32
    {
        return Err(Status::Clipped);
    }
    Ok(Rect {
        x: x as u32,
        y: y as u32,
        w: (r - x) as u32,
        h: (b - y) as u32,
    })
}

pub(crate) fn layout(
    words: Vec<OcrWord>,
    w: u32,
    h: u32,
    turn: u16,
    skew: f32,
) -> Result<Vec<Row>, Status> {
    if words.len() > crate::page_layout::MAX_WORDS {
        return Err(Status::Limit);
    }
    let size = if turn.is_multiple_of(180) {
        (w, h)
    } else {
        (h, w)
    };
    let mut tokens = Vec::with_capacity(words.len());
    for word in words {
        if word.text.trim().is_empty() {
            continue;
        }
        if word.text.len() > 1024 || word.text.chars().any(char::is_control) {
            return Err(Status::Limit);
        }
        tokens.push((bounds(&word, size.0, size.1)?, word.text));
    }
    tokens.sort_by_key(|(a, _)| (2 * a.y + a.h, a.x));
    let mut rows = vec![];
    let mut rest = tokens.as_slice();
    while let Some((first, _)) = rest.first() {
        let count = rest
            .iter()
            .take_while(|(a, _)| {
                (2 * a.y + a.h).abs_diff(2 * first.y + first.h) <= first.h.max(a.h)
            })
            .count();
        let mut line = rest[..count].iter().collect::<Vec<_>>();
        rest = &rest[count..];
        line.sort_by_key(|(a, _)| a.x);
        line.dedup();
        let mut cells = Vec::<Cell>::new();
        for (a, word) in line {
            if let Some(last) = cells.last_mut() {
                let gap = a.x.saturating_sub(last.area.x + last.area.w);
                if gap <= last.area.h.min(a.h) * 5 / 4 {
                    if last.text.len() + word.len() >= 4096 {
                        return Err(Status::Limit);
                    }
                    last.text.push(' ');
                    last.text.push_str(word.trim());
                    last.area = last.area.union(*a);
                    continue;
                }
            }
            cells.push(Cell {
                text: word.trim().into(),
                area: *a,
                original: *a,
                suggestion: None,
                confirmed: None,
            });
        }
        for cell in &mut cells {
            cell.suggestion = confused(&cell.text);
            cell.original = cell.area.original(w, h, turn, skew);
            if !cell.original.inside(w, h) {
                return Err(Status::Clipped);
            }
        }
        rows.push(Row {
            cells,
            check: None,
            product_columns: None,
            invalid: false,
            shifted: false,
            repeated: false,
            header: false,
            columns: vec![],
        });
    }
    Ok(rows)
}

/// An invoice check needs explicit column names. Three adjacent numbers
/// can just as easily be three periods in an unrelated table.
pub(crate) struct Columns {
    width: u32,
    starts: Vec<u32>,
    labels: Vec<String>,
    named: bool,
    product: Option<[usize; 3]>,
}

fn heading(row: &Row, width: u32) -> Option<Columns> {
    if row.cells.len() < 2 {
        return None;
    }
    let mut labels = vec![];
    for cell in &row.cells {
        let text = cell.value()?;
        if text.chars().any(|c| c.is_ascii_digit())
            || (!text.chars().any(char::is_alphabetic) && text != "№")
        {
            return None;
        }
        labels.push(text.to_lowercase());
    }
    let mut indices = [None; 3];
    let mut known = 0;
    for (i, text) in labels.iter().enumerate() {
        let name = text
            .chars()
            .filter(|c| c.is_alphabetic())
            .collect::<String>();
        let title = ["шт", "pcs", "руб", "rub"]
            .iter()
            .find_map(|suffix| name.strip_suffix(suffix))
            .unwrap_or(&name);
        let pos = match title {
            "кол" | "колво" | "количество" | "qty" | "quantity" => 0,
            "цена" | "price" | "unitprice" => 1,
            "сумма" | "итого" | "стоимость" | "amount" | "total" | "totalamount" => {
                2
            }
            "код"
            | "номер"
            | "наименование"
            | "товар"
            | "дата"
            | "единица"
            | "имя"
            | "город"
            | "code"
            | "number"
            | "name"
            | "city"
            | "item"
            | "date"
            | "unit"
            | "description" => {
                known += 1;
                continue;
            }
            _ => continue,
        };
        known += 1;
        if indices[pos].replace(i).is_some() {
            return None;
        }
    }
    let product = match indices {
        [Some(q), Some(p), Some(a)] => Some([q, p, a]),
        _ => None,
    };
    Some(Columns {
        width,
        starts: row.cells.iter().map(|c| c.area.x).collect(),
        labels,
        named: known >= 2,
        product,
    })
}

/// Carry page-relative positions through consecutive pages. Only the
/// header can repeat. Equal data rows always remain separate observations.
pub(crate) fn classify(
    rows: &mut [Row],
    mut columns: Option<Columns>,
    width: u32,
) -> Option<Columns> {
    let mut at_top = true;
    for i in 0..rows.len() {
        let next = rows.get(i + 1);
        let header = heading(&rows[i], width).filter(|h| {
            let known = columns.as_ref().is_some_and(|c| c.labels == h.labels);
            (columns.is_none() || known || h.product.is_some())
                && next.is_some_and(|r| {
                    r.cells.len() >= 2
                        && r.cells.len().abs_diff(h.labels.len()) <= 1
                        && (h.named
                            || r.cells
                                .iter()
                                .any(|c| c.text.bytes().any(|b| b.is_ascii_digit())))
                })
        });
        let row = &mut rows[i];
        row.header = header.is_some();
        row.repeated = false;
        row.shifted = false;
        row.product_columns = None;
        row.columns.clear();
        if let Some(header) = header {
            row.repeated = at_top
                && header.named
                && columns
                    .as_ref()
                    .is_some_and(|prev| prev.labels == header.labels);
            columns = Some(header);
        } else if row.cells.len() == 1 {
            if !at_top || i >= 2 {
                columns = None;
            }
        } else if let Some(ref schema) = columns {
            row.shifted = schema.starts.len() != row.cells.len();
            for (j, cell) in row.cells.iter().enumerate() {
                let x = cell.area.x;
                let nearest = schema
                    .starts
                    .iter()
                    .enumerate()
                    .map(|(k, p)| (k, (p * width / schema.width).abs_diff(x)))
                    .min_by_key(|(_, distance)| *distance)
                    .filter(|(_, distance)| *distance <= cell.area.h.max(width / 55) * 2)
                    .map(|(k, _)| k);
                row.columns.push(nearest);
                row.shifted |= nearest != Some(j);
            }
            if !row.shifted {
                row.product_columns = schema.product;
            }
        }
        at_top &= row.cells.len() == 1;
        row.verify()
    }
    columns
}

#[cfg(test)]
pub(crate) mod tests;
