//! Local monthly revenue report. The only supported calculation in the
//! summary cell is a contiguous SUM of the visible detail column.
use crate::{document_anchor::Sources, document_probe::Skip};
use mika_core::{document_evidence::Finding, document_flow::Address};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
pub(crate) mod values;
pub use values::Period;
use values::{day, money, LIMIT};
mod read;
pub use read::BookReadback;
#[cfg(test)]
pub(crate) mod tests;
mod write;

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mismatch {
    Revision,
    Unsafe,
    Unreadable,
    Shape,
    Date,
    Period,
    Value,
    Unit,
    Duplicate,
    Missing,
    Region,
    Range,
    UnknownFormula,
    Cache,
    Theme,
    Total,
    Overflow,
    Destination,
    Write,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Issue {
    pub file: usize,
    pub at: String,
    pub reason: Mismatch,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SourceRow {
    pub file: usize,
    pub region: String,
    pub date: String,
    pub kopecks: i64,
    pub source: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Totals {
    pub kopecks: i64,
    pub delta: i64,
    pub formula: String,
    pub at: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Inspection {
    pub template: usize,
    pub period: String,
    pub rows: Vec<SourceRow>,
    pub issues: Vec<Issue>,
    pub totals: Option<Totals>,
}
#[derive(Debug)]
pub struct Receipt {
    pub kopecks: i64,
    pub delta: i64,
    pub sum: Finding,
    pub difference: Finding,
}

fn safe_name(name: &str, max: usize) -> bool {
    !name.is_empty()
        && name.trim() == name
        && name.chars().count() <= max
        && !name.contains(['\\', '/', '!', '\u{202e}', ':', '|', '\u{202d}'])
        && !name.starts_with(['=', '+', '-', '@'])
        && !name.chars().any(char::is_control)
}
fn row(sources: &Sources, file: usize) -> Result<SourceRow, (&'static str, Mismatch)> {
    use Mismatch as E;
    let bytes = sources
        .bytes(file, 8_000_000)
        .map_err(|e| ("", E::from(e)))?;
    let data = BookReadback::read(&bytes).map_err(|e| ("", e))?;
    if data.sheet != "Данные" || data.layout.heights.len() != 4 {
        return Err(("", E::Shape));
    }
    data.heading(3).map_err(|e| ("Данные!A3:D3", e))?;
    let region = data
        .text(Address::REGION.cell())
        .map_err(|e| ("Данные!A4", e))?;
    if !safe_name(region, 24) {
        return Err(("Данные!A4", E::Region));
    }
    let date = data
        .date(Address::DATE.cell())
        .map_err(|e| ("Данные!B4", e))?;
    let amount = data
        .amount(Address::AMOUNT.cell())
        .map_err(|e| ("Данные!C4", e))?;
    for k in ["Данные!A4", "Данные!B4", "Данные!C4"] {
        sources.exact(file, k).map_err(|_| (k, E::Unreadable))?;
    }
    let name = sources
        .path(file)
        .map_err(|_| ("", E::Revision))?
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| safe_name(s, 42))
        .ok_or(("", E::Shape))?;
    Ok(SourceRow {
        file,
        region: region.into(),
        date: date.format("%d.%m.%Y").to_string(),
        kopecks: amount,
        source: name.into(),
    })
}
fn calculate(rows: &[SourceRow]) -> Result<Totals, Mismatch> {
    let n = rows.len();
    if !(2..=11).contains(&n) {
        return Err(Mismatch::Shape);
    }
    let kopecks = rows.iter().map(|r| r.kopecks).sum::<i64>();
    let delta = rows[0].kopecks - rows[1].kopecks;
    if kopecks.abs() > LIMIT || delta.abs() > LIMIT {
        return Err(Mismatch::Overflow);
    }
    Ok(Totals {
        kopecks,
        delta,
        formula: format!("SUM(C3:C{})", n + 2),
        at: format!("C{}", n + 3),
    })
}
pub fn assess(sources: &Sources, template: usize, period: Period) -> Result<Inspection, Mismatch> {
    use Mismatch as E;
    let coverage = sources.coverage()?;
    let mut out = Inspection {
        template,
        period: period.iso(),
        rows: vec![],
        issues: vec![],
        totals: None,
    };
    let mut issue = |file, loc: &str, reason| {
        out.issues.push(Issue {
            file,
            at: loc.into(),
            reason,
        })
    };
    let mut entries = BTreeMap::new();
    for (i, c) in coverage.iter().enumerate() {
        let unexpected = c
            .skips
            .iter()
            .find(|&&s| s != Skip::NotEvaluated || i != template);
        if let Some(&why) = unexpected {
            issue(i, "", E::from(why));
            continue;
        }
        if i == template {
            continue;
        }
        let record = match row(sources, i) {
            Ok(r) => r,
            Err((at, e)) => {
                issue(i, at, e);
                continue;
            }
        };
        if !day(&record.date).is_some_and(|d| period.includes(d)) {
            issue(i, "Данные!B4", E::Period)
        }
        let key = record.region.to_lowercase();
        if let Some(old) = entries.insert(key, i) {
            issue(old, "Данные!A4", E::Duplicate);
            issue(i, "Данные!A4", E::Duplicate)
        }
        out.rows.push(record);
    }
    let book = sources
        .bytes(template, 8_000_000)
        .map_err(E::from)
        .and_then(|bytes| BookReadback::read(&bytes));
    match book.and_then(|b| b.template().map(|keys| (b, keys))) {
        Ok((b, keys)) => {
            let ordered: BTreeMap<_, _> = keys
                .iter()
                .enumerate()
                .map(|(i, k)| (k.to_lowercase(), i))
                .collect();
            for (i, k) in keys.iter().enumerate() {
                if !entries.contains_key(&k.to_lowercase()) {
                    issue(template, &format!("Продажи!A{}", i + 3), E::Missing)
                }
            }
            for r in &out.rows {
                if let Some(index) = ordered.get(&r.region.to_lowercase()) {
                    if !b
                        .layout
                        .displays_money(&format!("C{}", index + 3), r.kopecks)
                    {
                        issue(template, &format!("Продажи!C{}", index + 3), E::Theme)
                    }
                } else {
                    issue(r.file, "Данные!A4", E::Region)
                }
            }
            out.rows.sort_by_key(|r| {
                ordered
                    .get(&r.region.to_lowercase())
                    .copied()
                    .unwrap_or(usize::MAX)
            });
            if out.issues.is_empty() {
                match calculate(&out.rows) {
                    Ok(v) if b.layout.displays_money(&v.at, v.kopecks) => out.totals = Some(v),
                    other => out.issues.push(Issue {
                        file: template,
                        at: format!("Продажи!C{}", keys.len() + 3),
                        reason: other.err().unwrap_or(E::Theme),
                    }),
                }
            }
        }
        Err(e) => issue(template, "Продажи", e),
    }
    if !sources.scope().active() {
        return Err(E::Revision);
    }
    Ok(out)
}

pub struct Report {
    selection: u64,
    period: Period,
    rows: Vec<SourceRow>,
    totals: Totals,
    layout: read::Layout,
}
impl Report {
    pub fn build(sources: &Sources, template: usize, period: Period) -> Result<Self, Mismatch> {
        let checks = assess(sources, template, period)?;
        let totals = checks.totals.ok_or_else(|| {
            checks
                .issues
                .first()
                .map(|i| i.reason)
                .unwrap_or(Mismatch::Shape)
        })?;
        let layout = BookReadback::read(&sources.bytes(template, 8_000_000)?)?.layout;
        Ok(Self {
            selection: sources.scope().id(),
            period,
            rows: checks.rows,
            totals,
            layout,
        })
    }
    pub fn title(&self) -> String {
        format!("{}  /  Продажи", self.period.title())
    }
    pub fn period(&self) -> Period {
        self.period
    }
    pub fn totals(&self) -> &Totals {
        &self.totals
    }
    pub fn rows(&self) -> &[SourceRow] {
        &self.rows
    }
    pub fn validate(&self, sources: &Sources) -> Result<(), Mismatch> {
        if sources.scope().id() != self.selection {
            return Err(Mismatch::Revision);
        }
        for i in 0..sources.scope().picks().len() {
            sources.bytes(i, 8_000_000)?;
        }
        Ok(())
    }
    pub fn xlsx(&self, sources: &Sources) -> Result<Vec<u8>, Mismatch> {
        self.validate(sources)?;
        let data = self.render()?;
        self.verify_xlsx(sources, &data)?;
        Ok(data)
    }
    pub fn verify_xlsx(&self, sources: &Sources, bytes: &[u8]) -> Result<Receipt, Mismatch> {
        let book = BookReadback::read(bytes)?;
        if book.layout != self.layout {
            return Err(Mismatch::Theme);
        }
        if book.text("A1")? != self.title() {
            return Err(Mismatch::Period);
        }
        self.validate(sources)?;
        check_report(&self.rows, &book, self.period, sources)
    }
}

pub fn check_report(
    rows: &[SourceRow],
    book: &BookReadback,
    period: Period,
    sources: &Sources,
) -> Result<Receipt, Mismatch> {
    use Mismatch as E;
    let keys = book.template()?;
    if rows.len() != keys.len() || rows.len() + 1 != sources.scope().picks().len() {
        return Err(E::Shape);
    }
    if book.text("A1")? != format!("{}  /  Продажи", period.title()) {
        return Err(E::Period);
    }
    let mut seen = BTreeSet::new();
    let mut anchors = Vec::new();
    for (i, source) in rows.iter().enumerate() {
        if !seen.insert(source.file) {
            return Err(E::Duplicate);
        }
        // Re-extract the typed primary row instead of trusting the displayed value.
        let current = row(sources, source.file).map_err(|(_, e)| e)?;
        if current != *source {
            return Err(E::Revision);
        }
        let index = i + 3;
        if keys[i] != source.region || book.text(&format!("D{index}"))? != source.source {
            return Err(E::Region);
        }
        if !period.includes(book.date(&format!("B{index}"))?)
            || book.text(&format!("B{index}"))? != source.date
        {
            return Err(E::Period);
        }
        if book.amount(&format!("C{index}"))? != source.kopecks {
            return Err(E::Value);
        }
        anchors.push(sources.exact(source.file, "Данные!C4")?);
    }
    let totals = calculate(rows)?;
    if money(&book.cell(&totals.at)?.value) != Some(totals.kopecks) {
        return Err(E::Total);
    }
    let difference = Finding::derive(
        sources.scope(),
        "RUB",
        &period.iso(),
        "C3-C4",
        anchors[..2].to_vec(),
    )
    .map_err(|_| E::Revision)?;
    let sum = Finding::derive(
        sources.scope(),
        "RUB",
        &period.iso(),
        &totals.formula,
        anchors,
    )
    .map_err(|_| E::Revision)?;
    Ok(Receipt {
        kopecks: totals.kopecks,
        delta: totals.delta,
        sum,
        difference,
    })
}
