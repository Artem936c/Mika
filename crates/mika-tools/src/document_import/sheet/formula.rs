//! A small, closed formula language. Never propagate a raw formula string or
//! evaluate a workbook field, name, external reference, add-in or script.
use super::*;
const INVALID: Error = Error::ImportFormula;
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::document_import) struct Ref {
    pub key: Key,
    pub abs_col: bool,
    pub abs_row: bool,
}
impl Ref {
    pub fn parse(s: &str) -> Result<Self> {
        let s = s.strip_prefix('.').unwrap_or(s);
        let abs_col = s.starts_with('$');
        let s = s.strip_prefix('$').unwrap_or(s);
        let end = s.find(|c: char| !c.is_ascii_uppercase()).ok_or(INVALID)?;
        if !(1..=2).contains(&end) {
            return Err(INVALID);
        }
        let mut col = 0;
        for c in s[..end].bytes() {
            col = col * 26 + u32::from(c - b'A' + 1)
        }
        let digits = &s[end..];
        let abs_row = digits.starts_with('$');
        let digits = digits.strip_prefix('$').unwrap_or(digits);
        if digits.starts_with('0') || !digits.bytes().all(|v| v.is_ascii_digit()) {
            return Err(INVALID);
        }
        let row = digits.parse().map_err(|_| INVALID)?;
        if row > ROWS || col > COLS {
            return Err(INVALID);
        }
        Ok(Self {
            key: (row, col),
            abs_col,
            abs_row,
        })
    }
    fn address(self) -> String {
        let (r, c) = self.key;
        let mut s = label((r, c));
        if self.abs_row {
            s.insert(s.len() - r.to_string().len(), '$')
        }
        if self.abs_col {
            s.insert(0, '$')
        }
        s
    }
}
#[derive(Debug, Clone, PartialEq)]
pub(in crate::document_import) enum Formula {
    Pair(Ref, char, Ref),
    Sum(Ref, Ref),
}
impl Formula {
    /// Read a single ODF or OOXML formula and print from the parsed shape.
    pub fn from_text(input: &str, odf: bool) -> Result<Self> {
        if input.len() > 96 || !input.is_ascii() {
            return Err(INVALID);
        }
        let text = if odf {
            input
                .strip_prefix("of:=")
                .or_else(|| input.strip_prefix("oooc:="))
                .ok_or(INVALID)?
        } else {
            input
        };
        let term = |s: &str| -> Result<Ref> {
            if odf {
                let s = s
                    .strip_prefix('[')
                    .and_then(|s| s.strip_suffix(']'))
                    .ok_or(INVALID)?;
                if !s.starts_with('.') {
                    return Err(INVALID);
                }
                Ref::parse(s)
            } else {
                if s.starts_with('.') {
                    return Err(INVALID);
                }
                Ref::parse(s)
            }
        };
        if let Some(area) = text.strip_prefix("SUM(").and_then(|x| x.strip_suffix(')')) {
            let range = if odf {
                area.strip_prefix('[')
                    .and_then(|x| x.strip_suffix(']'))
                    .ok_or(INVALID)?
            } else {
                area
            };
            let (a, b) = range.split_once(':').ok_or(INVALID)?;
            if a.starts_with('.') != odf || b.starts_with('.') != odf {
                return Err(INVALID);
            }
            return Ok(Self::Sum(Ref::parse(a)?, Ref::parse(b)?));
        }
        for op in ['+', '-', '*', '/'] {
            if let Some((a, b)) = text.split_once(op) {
                return Ok(Self::Pair(term(a)?, op, term(b)?));
            }
        }
        Err(INVALID)
    }
    pub fn text(&self) -> String {
        match self {
            Self::Pair(a, op, b) => format!("{}{op}{}", a.address(), b.address()),
            Self::Sum(a, b) => format!("SUM({}:{})", a.address(), b.address()),
        }
    }
    pub(super) fn result(&self, values: &BTreeMap<Key, f64>, budget: &mut usize) -> Result<f64> {
        let mut value = |k: Key| {
            *budget = budget.checked_sub(1).ok_or(Error::ImportLimit)?;
            values.get(&k).copied().ok_or(INVALID)
        };
        let n = match *self {
            Self::Pair(a, op, b) => {
                let (x, y) = (value(a.key)?, value(b.key)?);
                match op {
                    '+' => x + y,
                    '-' => x - y,
                    '*' => x * y,
                    '/' if y != 0.0 => x / y,
                    _ => return Err(INVALID),
                }
            }
            Self::Sum(a, b) => {
                let ((r1, c1), (r2, c2)) = (a.key, b.key);
                if r1 > r2 || c1 > c2 {
                    return Err(INVALID);
                }
                let mut sum = 0.0;
                for row in r1..=r2 {
                    for col in c1..=c2 {
                        sum = safe_number(sum + value((row, col))?)?
                    }
                }
                sum
            }
        };
        safe_number(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn formula_grammar_excludes_unbound_or_executable_input() {
        assert_eq!(
            Formula::from_text("of:=[.$C2]*[.D$2]", true)
                .unwrap()
                .text(),
            "$C2*D$2"
        );
        for f in [
            "[1]A2+B2",
            "A0+B2",
            "[C1]+[D1]",
            "SUM(A1:B1)+D1",
            "SUM(A1:A99999)",
            "DDE(A1)",
            "HYPERLINK(A1,B1)",
            "1+X1",
            "NOW()",
            "CMD|'z'!A1",
        ] {
            assert_eq!(Formula::from_text(f, false), Err(INVALID), "{f}");
        }
    }
}
