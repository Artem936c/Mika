use super::{CsvError as E, Result, TypedPreview};
use crate::{
    document_probe::office::{archive::Archive, xml::parse},
    office_package::{escape, xlsx, HEAD, NS},
    workbook::values::{day, decimal, money},
};
use chrono::NaiveDate;

const STYLES: &str = concat!(
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
    r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">"#,
    r#"<numFmts count="1"><numFmt numFmtId="164" formatCode="dd.mm.yyyy"/></numFmts>"#,
    r#"<fonts count="3"><font><sz val="11"/><color rgb="FF29283A"/><name val="Arial"/></font><font><b/><sz val="11"/><color rgb="FFFFFFFF"/><name val="Arial"/></font><font><b/><sz val="11"/><color rgb="FF442881"/><name val="Arial"/></font></fonts>"#,
    r#"<fills count="4"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FF272442"/></patternFill></fill><fill><patternFill patternType="solid"><fgColor rgb="FFF0ECFD"/></patternFill></fill></fills>"#,
    r#"<borders count="1"><border/></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>"#,
    r#"<cellXfs count="6"><xf numFmtId="49" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1" applyNumberFormat="1"><alignment vertical="center" horizontal="left" indent="1" wrapText="1"/></xf>"#,
    r#"<xf numFmtId="0" fontId="1" fillId="2" borderId="0" xfId="0" applyFont="1" applyFill="1" applyAlignment="1"><alignment horizontal="center" vertical="center" wrapText="1"/></xf>"#,
    r#"<xf numFmtId="164" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1" applyAlignment="1"><alignment vertical="center" horizontal="center"/></xf>"#,
    r#"<xf numFmtId="4" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1" applyAlignment="1"><alignment vertical="center" horizontal="right" indent="1"/></xf>"#,
    r#"<xf numFmtId="4" fontId="2" fillId="3" borderId="0" xfId="0" applyFont="1" applyFill="1" applyNumberFormat="1" applyAlignment="1"><alignment vertical="center" horizontal="right" indent="1"/></xf>"#,
    r#"<xf numFmtId="0" fontId="2" fillId="3" borderId="0" xfId="0" applyFont="1" applyFill="1" applyAlignment="1"><alignment vertical="center"/></xf></cellXfs>"#,
    r#"<cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#
);
fn letter(i: usize) -> char {
    (b'A' + i as u8) as char
}
fn serial(date: &str) -> Result<i64> {
    let d = day(date).ok_or(E::Readback)?;
    Ok((d - NaiveDate::from_ymd_opt(1899, 12, 30).unwrap()).num_days())
}
fn line_label(r: &super::Record) -> String {
    if r.start == r.end {
        r.start.to_string()
    } else {
        format!("{}–{}", r.start, r.end)
    }
}
/// Escape the leading underscore of each reserved ST_Xstring code, even
/// where two codes share the same underscore. Do not interpret input escapes.
fn excel_text(s: &str) -> std::borrow::Cow<'_, str> {
    let mut out = String::new();
    let mut from = 0;
    for (i, _) in s.match_indices('_') {
        let Some(b) = s.as_bytes().get(i..i + 7) else {
            break;
        };
        if b[1] == b'x' && b[6] == b'_' && b[2..6].iter().all(u8::is_ascii_hexdigit) {
            out.push_str(&s[from..i]);
            out.push_str("_x005F_");
            from = i + 1;
        }
    }
    if from == 0 {
        return s.into();
    }
    out.push_str(&s[from..]);
    out.into()
}
fn literal(k: &str, s: &str, style: u8) -> String {
    let text = escape(&excel_text(s)).replace('\r', "&#13;");
    format!(
        r#"<c r="{k}" s="{style}" t="inlineStr"><is><t xml:space="preserve">{text}</t></is></c>"#
    )
}
impl TypedPreview {
    fn titles(&self) -> Vec<String> {
        let mut h = self.headers.clone();
        if let Some(i) = self.schema.amount {
            h[i] = "Сумма, ₽".into()
        }
        h.push("Строки CSV".into());
        h
    }
    pub fn xlsx(&self) -> Result<Vec<u8>> {
        if !self.ready() {
            return Err(E::Unresolved);
        }
        let titles = self.titles();
        let mut widths = titles
            .iter()
            .map(|v| v.chars().count().clamp(15, 42) + 4)
            .collect::<Vec<_>>();
        for r in &self.rows {
            for (k, f) in r.raw.iter().enumerate() {
                let width = f.lines().map(|l| l.chars().count()).max().unwrap_or(0);
                widths[k] = widths[k].max(width.min(45) + 5)
            }
        }
        if let Some(i) = self.schema.amount {
            widths[i] = widths[i].max(27)
        }
        let mut sheet = format!(
            r#"{HEAD}<worksheet xmlns="{NS}"><sheetPr><pageSetUpPr fitToPage="1"/></sheetPr><sheetViews><sheetView showGridLines="0" workbookViewId="0"><pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/></sheetView></sheetViews><cols>"#
        );
        for (i, width) in widths.iter().enumerate() {
            let k = i + 1;
            sheet.push_str(&format!(
                r#"<col min="{k}" max="{k}" width="{width}" customWidth="1"/>"#
            ));
        }
        sheet.push_str(r#"</cols><sheetData><row r="1" ht="36" customHeight="1">"#);
        for (i, name) in titles.iter().enumerate() {
            sheet.push_str(&literal(&format!("{}1", letter(i)), name, 1))
        }
        sheet.push_str("</row>");
        let mut n = 1;
        for row in self.rows.iter().filter(|r| !r.excluded) {
            n += 1;
            let lines = row
                .raw
                .iter()
                .zip(&widths)
                .map(|(txt, w)| {
                    txt.lines()
                        .map(|s| s.chars().count().div_ceil(w.saturating_sub(5)).max(1))
                        .sum::<usize>()
                })
                .max()
                .unwrap_or(1);
            let h = 8 + lines.clamp(1, 21) * 18;
            sheet.push_str(&format!(r#"<row r="{n}" ht="{h}" customHeight="1">"#));
            for (i, raw) in row.raw.iter().enumerate() {
                let key = format!("{}{n}", letter(i));
                let cell = if self.schema.amount == Some(i) {
                    format!(
                        r#"<c r="{key}" s="3"><v>{}</v></c>"#,
                        decimal(row.kopecks.ok_or(E::Readback)?)
                    )
                } else if self.schema.date == Some(i) {
                    format!(
                        r#"<c r="{key}" s="2"><v>{}</v></c>"#,
                        serial(row.date.as_deref().ok_or(E::Readback)?)?
                    )
                } else {
                    literal(&key, raw, 0)
                };
                sheet.push_str(&cell)
            }
            sheet.push_str(&literal(
                &format!("{}{n}", letter(row.raw.len())),
                &line_label(row),
                0,
            ));
            sheet.push_str("</row>")
        }
        if let (Some(i), Some(total)) = (self.schema.amount, self.total) {
            let at = n + 1;
            let col = letter(i);
            sheet.push_str(&format!(r#"<row r="{at}" ht="27" customHeight="1">"#));
            for k in 0..titles.len() {
                let addr = format!("{}{at}", letter(k));
                if k == i {
                    sheet.push_str(&format!(
                        r#"<c r="{addr}" s="4"><f>SUM({col}2:{col}{n})</f><v>{}</v></c>"#,
                        decimal(total)
                    ))
                } else {
                    sheet.push_str(&literal(
                        &addr,
                        if k == usize::from(i == 0) {
                            "Итого"
                        } else {
                            ""
                        },
                        5,
                    ))
                }
            }
            sheet.push_str("</row>");
        }
        sheet.push_str(r#"</sheetData><pageSetup paperSize="9" orientation="landscape" fitToWidth="1" fitToHeight="0"/></worksheet>"#);
        let bytes = xlsx("Импорт", STYLES.as_bytes(), sheet).ok_or(E::Readback)?;
        self.verify_xlsx(&bytes)?;
        Ok(bytes)
    }
}

impl TypedPreview {
    pub fn verify_xlsx(&self, bytes: &[u8]) -> Result<()> {
        let mut archive = Archive::open(bytes).map_err(|_| E::Readback)?;
        if archive.member("xl/styles.xml").map_err(|_| E::Readback)? != STYLES.as_bytes() {
            return Err(E::Readback);
        }
        let xml = archive
            .member("xl/worksheets/sheet1.xml")
            .map_err(|_| E::Readback)?;
        let root = parse(&xml).map_err(|_| E::Readback)?;
        let data = root.child("sheetData").ok_or(E::Readback)?;
        let source = self.rows.iter().filter(|r| !r.excluded).collect::<Vec<_>>();
        let titles = self.titles();
        if data.kids().count() != source.len() + 1 + usize::from(self.total.is_some())
            || root.all("f").len() != usize::from(self.total.is_some())
        {
            return Err(E::Readback);
        }
        let mut sum = 0i128;
        for (i, row) in data.kids().enumerate() {
            let n = i + 1;
            if row.attr("r") != Some(n.to_string().as_str())
                || row.flag("hidden")
                || row.kids().count() != titles.len()
            {
                return Err(E::Readback);
            }
            for (col, c) in row.kids().enumerate() {
                let key = format!("{}{n}", letter(col));
                if c.attr("r") != Some(key.as_str()) {
                    return Err(E::Readback);
                }
                let text = |s: &str| {
                    c.attr("t") == Some("inlineStr")
                        && c.child("is")
                            .and_then(|v| v.child("t"))
                            .is_some_and(|v| v.text == excel_text(s))
                };
                let numeric = |style: &str| {
                    c.child("v")
                        .filter(|_| c.attr("t").is_none() && c.attr("s") == Some(style))
                        .map(|v| v.text.as_str())
                };
                let matches = if i == 0 {
                    text(&titles[col])
                } else if let Some(r) = source.get(i - 1) {
                    if col == self.headers.len() {
                        text(&line_label(r))
                    } else if self.schema.amount == Some(col) {
                        let v = numeric("3").and_then(money).ok_or(E::Readback)?;
                        sum += i128::from(v);
                        Some(v) == r.kopecks
                    } else if self.schema.date == Some(col) {
                        let date = r.date.as_deref().ok_or(E::Readback)?;
                        numeric("2")
                            .and_then(day)
                            .is_some_and(|v| v.to_string() == date)
                    } else {
                        text(&r.raw[col])
                    }
                } else if self.schema.amount == Some(col) {
                    let letter = letter(col);
                    let formula = format!("SUM({letter}2:{letter}{i})");
                    c.child("f").is_some_and(|f| f.text == formula)
                        && numeric("4")
                            .and_then(money)
                            .is_some_and(|v| Some(v) == self.total && i128::from(v) == sum)
                } else {
                    text(if col == usize::from(self.schema.amount == Some(0)) {
                        "Итого"
                    } else {
                        ""
                    })
                };
                if !matches {
                    return Err(E::Readback);
                }
            }
        }
        Ok(())
    }
}
