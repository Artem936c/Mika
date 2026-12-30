use chrono::{Datelike, NaiveDate};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Period {
    pub(super) year: i32,
    pub(super) month: u32,
}
impl Period {
    pub fn parse(value: &str) -> Option<Self> {
        if !value.is_ascii() || value.len() != 7 || value.as_bytes()[4] != b'-' {
            return None;
        }
        let date = NaiveDate::parse_from_str(&format!("{value}-01"), "%Y-%m-%d").ok()?;
        (date.year() >= 1900 && date.format("%Y-%m").to_string() == value).then_some(Self {
            year: date.year(),
            month: date.month(),
        })
    }
    pub(crate) fn parts(self) -> (i32, u32) {
        (self.year, self.month)
    }
    pub fn iso(&self) -> String {
        format!("{:04}-{:02}", self.year, self.month)
    }
    pub fn title(&self) -> String {
        let months = [
            "Январь",
            "Февраль",
            "Март",
            "Апрель",
            "Май",
            "Июнь",
            "Июль",
            "Август",
            "Сентябрь",
            "Октябрь",
            "Ноябрь",
            "Декабрь",
        ];
        format!("{} {}", months[self.month as usize - 1], self.year)
    }
    pub fn includes(&self, date: NaiveDate) -> bool {
        date.year() == self.year && date.month() == self.month
    }
}

pub(crate) fn day(value: &str) -> Option<NaiveDate> {
    if value.len() == 10 && value.is_ascii() {
        for fmt in ["%Y-%m-%d", "%d.%m.%Y"] {
            if let Ok(d) = NaiveDate::parse_from_str(value, fmt) {
                if d.year() >= 1900 && d.format(fmt).to_string() == value {
                    return Some(d);
                }
            }
        }
        return None;
    }
    if !value.bytes().all(|v| v.is_ascii_digit()) {
        return None;
    }
    // Only the Gregorian portion of Excel's 1900 system. Day 60 is fictional.
    let serial = value.parse::<u64>().ok()?;
    if !(61..=2_958_465).contains(&serial) {
        return None;
    }
    NaiveDate::from_ymd_opt(1899, 12, 30)?.checked_add_days(chrono::Days::new(serial))
}

/// Keep no more than 15 significant digits in the workbook. Never round an
/// unannounced fraction of a kopeck or parse scientific notation as text.
pub(crate) const LIMIT: i64 = 999_999_999_999_999;
pub(crate) fn money(value: &str) -> Option<i64> {
    let digits = value.strip_prefix('-').unwrap_or(value);
    let (rub, frac) = match digits.split_once('.') {
        Some((_, "")) => return None,
        Some(v) => v,
        None => (digits, "0"),
    };
    if rub.is_empty() || !rub.bytes().chain(frac.bytes()).all(|v| v.is_ascii_digit()) {
        return None;
    }
    let f = frac.trim_end_matches('0');
    let cents = match f.len() {
        0 => 0,
        1 => f.parse::<i64>().ok()? * 10,
        2 => f.parse::<i64>().ok()?,
        _ => return None,
    };
    let n = rub
        .parse::<i64>()
        .ok()?
        .checked_mul(100)?
        .checked_add(cents)?;
    (n <= LIMIT).then_some(if value.starts_with('-') { -n } else { n })
}
pub(crate) fn decimal(cents: i64) -> String {
    let abs = cents.unsigned_abs();
    if abs.is_multiple_of(100) {
        return (cents / 100).to_string();
    }
    format!(
        "{}{}.{:02}",
        if cents < 0 { "-" } else { "" },
        abs / 100,
        abs % 100
    )
}
