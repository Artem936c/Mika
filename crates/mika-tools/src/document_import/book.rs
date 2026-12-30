//! Regenerate a neutral workbook from typed values and the parsed formula
//! language. Nothing else from the input package is copied into the XLSX.
use super::*;
use crate::office_package::{self as o, escape, HEAD, NS, REL};
use fidelity::{Aspect, Check, State};
use sheet::{Cell, Workbook};
use std::fmt::Write;
mod pdf;

const STYLES: &str = r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><numFmts count="1"><numFmt numFmtId="164" formatCode="yyyy-mm-dd"/></numFmts><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment wrapText="1"/></xf><xf numFmtId="164" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#;
fn element(cell: &Cell) -> Result<String> {
    Ok(match cell {
        Cell::Text(s) => format!(
            r#" t="inlineStr"><is><t xml:space="preserve">{}</t></is>"#,
            escape(s)
        ),
        Cell::Number(n) => format!("><v>{n}</v>"),
        Cell::Date(v) => format!(r#" s="1"><v>{v}</v>"#),
        Cell::Boolean(v) => format!(r#" t="b"><v>{}</v>"#, u8::from(*v)),
        Cell::Formula {
            expr,
            value: Some(v),
        } => format!("><f>{}</f><v>{v}</v>", expr.text()),
        _ => return Err(Error::ImportFormula),
    })
}
fn generate(book: &Workbook) -> Result<Vec<u8>> {
    let names: Vec<_> = (1..=book.sheets.len())
        .map(|i| format!("xl/worksheets/sheet{i}.xml"))
        .collect();
    let mut types = vec![
        ("xl/workbook.xml", "spreadsheetml.sheet.main"),
        ("xl/styles.xml", "spreadsheetml.styles"),
    ];
    let mut links = Vec::new();
    for name in &names {
        types.push((name.as_str(), "spreadsheetml.worksheet"));
        links.push(("worksheet", &name[3..]));
    }
    links.push(("styles", "styles.xml"));
    let mut parts = o::package("xl/workbook.xml", &types);
    parts.insert("xl/styles.xml".into(), STYLES.as_bytes().to_vec());
    parts.insert("xl/_rels/workbook.xml.rels".into(), o::links(&links));
    let mut body = format!(r#"{HEAD}<workbook xmlns="{NS}" xmlns:r="{REL}"><sheets>"#);
    let bad = |_| Error::ImportCheck;
    for (i, sheet) in book.sheets.iter().enumerate() {
        let id = i + 1;
        write!(
            body,
            r#"<sheet name="{}" sheetId="{id}" r:id="rId{id}"/>"#,
            escape(&sheet.name)
        )
        .map_err(bad)?;
        let mut data = format!(
            r#"{HEAD}<worksheet xmlns="{NS}"><sheetFormatPr defaultColWidth="18" defaultRowHeight="16"/><sheetData>"#
        );
        let mut previous = None;
        for (&key, cell) in &sheet.cells {
            if previous != Some(key.0) {
                if previous.is_some() {
                    data.push_str("</row>")
                }
                write!(data, r#"<row r="{}">"#, key.0).map_err(bad)?;
                previous = Some(key.0);
            }
            write!(
                data,
                r#"<c r="{}"{}</c>"#,
                sheet::label(key),
                element(cell)?
            )
            .map_err(bad)?;
        }
        if previous.is_some() {
            data.push_str("</row>")
        }
        data.push_str("</sheetData></worksheet>");
        parts.insert(names[i].clone(), data.into_bytes());
    }
    body.push_str("</sheets><calcPr calcMode=\"auto\" fullCalcOnLoad=\"1\"/></workbook>");
    parts.insert("xl/workbook.xml".into(), body.into_bytes());
    o::write(&parts).ok_or(Error::ImportCheck)
}
fn checks(original: &Workbook, read: &Workbook) -> Result<Vec<Check>> {
    use Aspect::*;
    let mut count = 0;
    let mut dates = 0;
    let mut formulas = 0;
    let mut cached = 0;
    let mut changed = None;
    let mut absent = None;
    if original.sheets.len() != read.sheets.len() {
        return Err(Error::ImportCheck);
    }
    for (a, b) in original.sheets.iter().zip(&read.sheets) {
        if a.name != b.name || a.cells.len() != b.cells.len() {
            return Err(Error::ImportCheck);
        }
        for (&key, cell) in &a.cells {
            let found = b.cells.get(&key).ok_or(Error::ImportCheck)?;
            count += 1;
            match (cell, found) {
                (
                    Cell::Formula { expr, value: prior },
                    Cell::Formula {
                        expr: after,
                        value: Some(value),
                    },
                ) if expr == after => {
                    formulas += 1;
                    let at = || format!("{}!{}", a.name, sheet::label(key));
                    if let Some(v) = prior {
                        cached += 1;
                        if v != value {
                            changed
                                .get_or_insert_with(|| (at(), [v.to_string(), value.to_string()]));
                        }
                    } else {
                        absent.get_or_insert_with(|| (at(), [String::new(), value.to_string()]));
                    }
                }
                (Cell::Date(_), Cell::Date(_)) if cell == found => dates += 1,
                _ if cell != found => return Err(Error::ImportCheck),
                _ => {}
            }
        }
    }
    let results = Check {
        kind: Results,
        status: if changed.is_some() {
            State::Different
        } else if absent.is_some() {
            State::Unverified
        } else {
            State::Match
        },
        before: Some(cached),
        after: Some(formulas),
        at: changed
            .as_ref()
            .or(absent.as_ref())
            .map(|item| item.0.clone()),
        sample: changed.or(absent).map(|item| item.1),
    };
    Ok(vec![
        Check::compared(Sheets, original.sheets.len(), read.sheets.len(), true),
        Check::compared(Cells, count, count, true),
        Check::compared(Types, count, count, true),
        Check::compared(Dates, dates, dates, true),
        Check::compared(Formulas, formulas, formulas, true),
        results,
        Check::counts(Objects, Some(original.objects), Some(read.objects)),
        Check {
            status: State::Different,
            ..Check::unknown(Styles)
        },
        Check::unknown(Fonts),
        Check::unknown(Layout),
        Check::unknown(Overflow),
    ])
}
pub(super) fn convert(original: Workbook, pdf: bool) -> Result<FidelityReport> {
    let mut calculated = original.clone();
    calculated.calculate()?;
    let bytes = generate(&calculated)?;
    let read = sheet::reopen(&bytes)?;
    if read.sheets != calculated.sheets {
        return Err(Error::ImportCheck);
    }
    let mut checks = checks(&original, &read)?;
    if pdf {
        let (bytes, n) = pdf::write(&read)?;
        for c in checks
            .iter_mut()
            .filter(|c| matches!(c.kind, Aspect::Formulas | Aspect::Types))
        {
            if c.before != Some(0) {
                c.status = State::Different;
                c.after = Some(0)
            }
        }
        checks.push(Check::counts(Aspect::Readback, Some(n), Some(n)));
        Ok(FidelityReport::new("pdf", checks, bytes))
    } else {
        Ok(FidelityReport::new("xlsx", checks, bytes))
    }
}
