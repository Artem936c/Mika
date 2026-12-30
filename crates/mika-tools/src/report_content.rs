//! Facts shared by the Word, slide and PDF writers. No private source paths,
//! fragments of the conversation, or user-provided markup enter these files.
use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ComposeError {
    Layout,
    Facts,
    UnsupportedTemplate,
    InvalidPatch,
    UnavailablePart,
    CheckedCopy,
    UnsupportedFont,
    PdfVerification,
    SlideVerification,
}
pub(crate) type Result<T> = std::result::Result<T, ComposeError>;

pub(crate) fn fits(s: &str, n: usize) -> bool {
    !s.is_empty() && s.trim()==s && s.chars().count()<=n
        && !s.chars().any(|c| c.is_control() || matches!(c,
            '\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}'|'\u{fffe}'|'\u{ffff}'))
}
pub fn cash(cents: i64) -> String {
    let n = cents.unsigned_abs();
    let whole = (n / 100).to_string();
    let mut out = String::new();
    if cents < 0 {
        out.push('−')
    }
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            out.push(' ')
        }
        out.push(c)
    }
    if !n.is_multiple_of(100) {
        out.push_str(&format!(",{:02}", n % 100))
    }
    format!("{out} ₽")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Region {
    pub name: String,
    pub date: String,
    pub kopecks: i64,
    pub file: usize,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Sales {
    pub year: i32,
    pub month: u32,
    pub lines: Vec<Region>,
    pub exclusions: Vec<Region>,
    pub total: i64,
    pub delta: i64,
}
impl Sales {
    pub fn validate(&self) -> Result<()> {
        use ComposeError::{Facts, Layout};
        if !(1900..=9999).contains(&self.year) || !(1..=12).contains(&self.month) {
            return Err(Facts);
        }
        if !(2..=6).contains(&self.lines.len()) || self.exclusions.len() > 2 {
            return Err(Layout);
        }
        let mut files = BTreeSet::new();
        let mut names = BTreeSet::new();
        for r in self.lines.iter().chain(&self.exclusions) {
            if !fits(&r.name, 24)
                || r.name.contains(['\\', '/', ':'])
                || r.file >= 12
                || cash(r.kopecks).chars().count() > 18
            {
                return Err(Layout);
            }
            let date = NaiveDate::parse_from_str(&r.date, "%d.%m.%Y").map_err(|_| Facts)?;
            if date.format("%d.%m.%Y").to_string() != r.date {
                return Err(Facts);
            }
            if self.lines.contains(r) {
                if date.month() != self.month
                    || date.year() != self.year
                    || !files.insert(r.file)
                    || !names.insert(r.name.to_lowercase())
                {
                    return Err(Facts);
                }
            } else if !self
                .lines
                .iter()
                .any(|cur| cur.file == r.file && cur.name == r.name)
            {
                return Err(Facts);
            }
        }
        if self
            .lines
            .iter()
            .map(|r| i128::from(r.kopecks))
            .sum::<i128>()
            != i128::from(self.total)
            || self.lines[0].kopecks.checked_sub(self.lines[1].kopecks) != Some(self.delta)
        {
            return Err(Facts);
        }
        if cash(self.total).chars().count() > 18 || cash(self.delta).chars().count() > 18 {
            return Err(Layout);
        }
        Ok(())
    }
    fn month_name(&self) -> &'static str {
        [
            "январь",
            "февраль",
            "март",
            "апрель",
            "май",
            "июнь",
            "июль",
            "август",
            "сентябрь",
            "октябрь",
            "ноябрь",
            "декабрь",
        ]
        .get(self.month.wrapping_sub(1) as usize)
        .copied()
        .unwrap_or("")
    }
    pub fn period(&self) -> String {
        format!("{} {}", self.month_name(), self.year)
    }
    pub fn lead(&self) -> String {
        format!(
            "Выручка за {} года — {}",
            self.period(),
            cash(self.total).replace(' ', "\u{a0}")
        )
    }
    pub fn summary(&self) -> Result<String> {
        self.validate()?;
        let (a, b) = (&self.lines[0].name, &self.lines[1].name);
        if self.delta == 0 {
            return Ok(format!("У регионов «{a}» и «{b}» одинаковая выручка."));
        }
        let (higher, lower) = if self.delta > 0 { (a, b) } else { (b, a) };
        Ok(format!(
            "Выручка региона «{higher}» на {} выше, чем у региона «{lower}».",
            cash(self.delta.abs())
        ))
    }
    pub fn note(&self) -> String {
        let mut sentences = vec![];
        for r in &self.exclusions {
            let prior = NaiveDate::parse_from_str(&r.date, "%d.%m.%Y").ok();
            let why =
                if prior.is_some_and(|day| day.year() != self.year || day.month() != self.month) {
                    "Дата вне отчётного месяца."
                } else {
                    "Источник заменён."
                };
            sentences.push(format!(
                "Для региона «{}» исключена запись от {} на сумму {}. {why}",
                r.name,
                r.date,
                cash(r.kopecks)
            ));
        }
        if sentences.is_empty() {
            sentences.push("В итог вошли только строки за отчётный месяц.".into())
        }
        sentences.join(" ")
    }
    pub fn rows(&self) -> Vec<Vec<String>> {
        let mut grid = vec![vec![
            "Регион".into(),
            "Дата".into(),
            "Выручка".into(),
            "Источник".into(),
        ]];
        for region in &self.lines {
            grid.push(vec![
                region.name.clone(),
                region.date.clone(),
                cash(region.kopecks),
                format!("Файл {} · C4", region.file + 1),
            ])
        }
        grid.push(vec![
            "Итого".into(),
            String::new(),
            cash(self.total),
            format!("Продажи · C{}", self.lines.len() + 3),
        ]);
        grid
    }
    #[cfg(test)]
    pub(crate) fn march() -> Self {
        let row = |name: &str, date: &str, k, file| Region {
            name: name.to_owned(),
            date: date.into(),
            kopecks: k,
            file,
        };
        Self {
            year: 2026,
            month: 3,
            lines: vec![
                row("Север", "12.03.2026", 12_840_000, 3),
                row("Центр", "21.03.2026", 9_620_000, 2),
                row("Юг", "27.03.2026", 7_280_000, 1),
            ],
            exclusions: vec![row("Центр", "21.02.2026", 8_490_000, 2)],
            total: 29_740_000,
            delta: 3_220_000,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Decision,
    Proposal,
    Question,
    Information,
}
impl Role {
    pub fn label(self) -> &'static str {
        match self {
            Self::Decision => "Решение",
            Self::Proposal => "Предложение",
            Self::Question => "Вопрос",
            Self::Information => "Справка",
        }
    }
}
#[derive(Debug, Clone, Serialize)]
pub struct Note {
    pub line: usize,
    pub role: Role,
    pub text: String,
}
#[derive(Debug, Serialize)]
pub struct Meeting {
    pub(crate) title: String,
    pub(crate) notes: Vec<Note>,
}
impl Meeting {
    pub fn from_notes(title: &str, notes: &[Note]) -> Result<Self> {
        if !fits(title, 70) || notes.is_empty() || notes.len() > 12 {
            return Err(ComposeError::Layout);
        }
        let mut seen = BTreeSet::new();
        for n in notes {
            if !fits(&n.text, 280) || n.line == 0 || !seen.insert(n.line) {
                return Err(ComposeError::Facts);
            }
        }
        Ok(Self {
            title: title.to_owned(),
            notes: notes.to_vec(),
        })
    }
}
