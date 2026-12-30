use super::{read::Layout, values::decimal, Mismatch as E, Report};
use crate::office_package::{escape, xlsx, HEAD, NS, REL};

enum Content<'a> {
    Text(&'a str),
    Number(i64),
    Sum(&'a str, i64),
}
fn cell(layout: &Layout, at: &str, what: Content<'_>) -> Result<String, E> {
    let s = layout.cells.get(at).ok_or(E::Theme)?;
    Ok(match what {
        Content::Text(v) => format!(
            r#"<c r="{at}" s="{s}" t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#,
            escape(v)
        ),
        Content::Number(v) => format!(r#"<c r="{at}" s="{s}"><v>{}</v></c>"#, decimal(v)),
        Content::Sum(f, v) => format!(
            r#"<c r="{at}" s="{s}"><f>{}</f><v>{}</v></c>"#,
            escape(f),
            decimal(v)
        ),
    })
}

impl Report {
    pub(super) fn render(&self) -> Result<Vec<u8>, E> {
        let layout = &self.layout;
        let mut sheet = format!(
            r#"{HEAD}<worksheet xmlns="{NS}" xmlns:r="{REL}"><sheetPr><pageSetUpPr fitToPage="1"/></sheetPr><sheetViews><sheetView showGridLines="{}" workbookViewId="0"/></sheetViews><cols>"#,
            u8::from(layout.grid)
        );
        for (n, width) in layout.widths.iter().enumerate() {
            let i = n + 1;
            sheet.push_str(&format!(
                r#"<col min="{i}" max="{i}" width="{width}" customWidth="1"/>"#
            ));
        }
        sheet.push_str("</cols><sheetData>");
        for (index, height) in layout.heights.iter().enumerate() {
            let i = index + 1;
            sheet.push_str(&format!(r#"<row r="{i}" ht="{height}" customHeight="1">"#));
            let mut append = |col: &str, content| -> Result<(), E> {
                sheet.push_str(&cell(layout, &format!("{col}{i}"), content)?);
                Ok(())
            };
            match i {
                1 => append("A", Content::Text(&self.title()))?,
                2 => {
                    for (col, label) in [
                        ("A", "Регион"),
                        ("B", "Дата"),
                        ("C", "Выручка, ₽"),
                        ("D", "Источник"),
                    ] {
                        append(col, Content::Text(label))?
                    }
                }
                n if n == layout.heights.len() => {
                    append("A", Content::Text("Итого"))?;
                    append("B", Content::Text(""))?;
                    append("C", Content::Sum(&self.totals.formula, self.totals.kopecks))?;
                    let terms = (3..i)
                        .map(|n| format!("C{n}"))
                        .collect::<Vec<_>>()
                        .join(" + ");
                    append("D", Content::Text(&terms))?
                }
                _ => {
                    let row = self.rows.get(i - 3).ok_or(E::Shape)?;
                    append("A", Content::Text(&row.region))?;
                    append("B", Content::Text(&row.date))?;
                    append("C", Content::Number(row.kopecks))?;
                    append("D", Content::Text(&row.source))?
                }
            }
            sheet.push_str("</row>");
        }
        sheet.push_str(r#"</sheetData><mergeCells count="1"><mergeCell ref="A1:D1"/></mergeCells><pageMargins left="0.5" right="0.5" top="0.6" bottom="0.6" header="0.25" footer="0.25"/><pageSetup paperSize="9" orientation="landscape" fitToWidth="1" fitToHeight="1"/></worksheet>"#);
        xlsx("Продажи", &layout.styles, sheet).ok_or(E::Write)
    }
}
