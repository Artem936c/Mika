//! Reopen the generated workbook independently of BIFF and ODF parsing.
//! Follow the workbook relationships rather than assuming worksheet order.
use super::*;
use crate::document_probe::office::{
    archive::Archive,
    xml::{parse, Node},
};
use std::collections::BTreeSet;
const BAD: Error = Error::ImportCheck;
fn one<'a>(node: &'a Node, tag: &str) -> Result<&'a Node> {
    let mut kids = node.kids().filter(|c| c.is(tag));
    let found = kids.next().ok_or(BAD)?;
    if kids.next().is_some() {
        return Err(BAD);
    }
    Ok(found)
}
fn cell(node: &Node) -> Result<Cell> {
    let num = || safe_number(one(node, "v")?.text.parse().map_err(|_| BAD)?);
    if node.child("f").is_some() {
        return Ok(Cell::Formula {
            expr: Formula::from_text(&one(node, "f")?.text, false)?,
            value: Some(num()?),
        });
    }
    Ok(match node.attr("t").unwrap_or("n") {
        "inlineStr" => Cell::Text(one(one(node, "is")?, "t")?.text.clone()),
        "n" if node.attr("s") == Some("1") => Cell::Date(date(num()?)?),
        "n" => Cell::Number(num()?),
        "b" => Cell::Boolean(match one(node, "v")?.text.as_str() {
            "1" => true,
            "0" => false,
            _ => return Err(BAD),
        }),
        _ => return Err(BAD),
    })
}
pub(in crate::document_import) fn reopen(bytes: &[u8]) -> Result<Workbook> {
    let mut zip = Archive::open(bytes)?;
    let sheets = parse(&zip.member("xl/workbook.xml")?)?;
    let links = parse(&zip.member("xl/_rels/workbook.xml.rels")?)?;
    let styles = parse(&zip.member("xl/styles.xml")?)?;
    if !styles
        .all("numFmt")
        .iter()
        .any(|n| n.attr("numFmtId") == Some("164") && n.attr("formatCode") == Some("yyyy-mm-dd"))
        || one(&styles, "cellXfs")?
            .kids()
            .nth(1)
            .and_then(|n| n.attr("numFmtId"))
            != Some("164")
    {
        return Err(BAD);
    }
    let mut files = BTreeSet::new();
    let mut book = Workbook::default();
    for sheet in one(&sheets, "sheets")?.kids() {
        if !sheet.is("sheet") || sheet.attr("state").is_some() {
            return Err(BAD);
        }
        let id = sheet.relation().ok_or(BAD)?;
        let mut matching = links.kids().filter(|e| e.attr("Id") == Some(id));
        let link = matching.next().ok_or(BAD)?;
        if matching.next().is_some() || link.attr("TargetMode").is_some() {
            return Err(BAD);
        }
        let target = link
            .attr("Target")
            .filter(|s| s.starts_with("worksheets/sheet") && s.ends_with(".xml"))
            .ok_or(BAD)?;
        if !files.insert(target) {
            return Err(BAD);
        }
        let root = parse(&zip.member(&format!("xl/{target}"))?)?;
        let mut data = Sheet::new(sheet.attr("name").ok_or(BAD)?)?;
        for row in one(&root, "sheetData")?.kids() {
            let r: u32 = row.attr("r").ok_or(BAD)?.parse().map_err(|_| BAD)?;
            if !row.is("row") || row.flag("hidden") {
                return Err(BAD);
            }
            for entry in row.kids() {
                let key = Ref::parse(entry.attr("r").ok_or(BAD)?)?.key;
                if !entry.is("c") || key.0 != r {
                    return Err(BAD);
                }
                data.push(key, cell(entry)?)?;
            }
        }
        book.sheets.push(data);
    }
    if zip.paths().count() != 5 + files.len() {
        return Err(BAD);
    }
    book.check()?;
    Ok(book)
}
