//! Use visible values only. Never calculate formulas or access a linked file.
use super::*;

fn value(cell: &Node, shared: &[String]) -> Result<String, Skip> {
    let raw = cell.child("v").map(|v| v.text.as_str()).unwrap_or("");
    if let Some(formula) = cell.child("f") {
        if formula.text.contains('[') || formula.text.contains("://") || formula.text.contains('|')
        {
            return Err(Skip::External);
        }
        // A formula result can expose a hidden cell or a different file.
        return Err(Skip::NotEvaluated);
    }
    Ok(match cell.attr("t") {
        Some("s") => shared
            .get(raw.trim().parse::<usize>().map_err(|_| Skip::Unreadable)?)
            .cloned()
            .ok_or(Skip::MissingPart)?,
        Some("inlineStr") => cell.visible(&mut false),
        Some("b") if raw.trim() == "1" => "TRUE".into(),
        Some("b") => "FALSE".into(),
        Some("e") => return Err(Skip::NotEvaluated),
        _ => raw.to_string(),
    })
}

/// Custom formats may suppress a value even when its row and column
/// are visible. Treat empty format sections conservatively.
fn hidden_formats(zip: &mut Archive<'_>) -> Result<std::collections::HashSet<usize>, Skip> {
    use std::collections::HashSet;
    if !zip.contains("xl/styles.xml") {
        return Ok(HashSet::new());
    }
    let root = part(zip, "xl/styles.xml")?;
    let formats: HashSet<&str> = root
        .all("numFmt")
        .into_iter()
        .filter_map(|fmt| {
            let code = fmt.attr("formatCode")?;
            code.split(';')
                .any(|s| s.trim().trim_matches('"').is_empty())
                .then(|| fmt.attr("numFmtId"))
                .flatten()
        })
        .collect();
    let Some(xfs) = root.child("cellXfs") else {
        return Ok(HashSet::new());
    };
    Ok(xfs
        .kids()
        .filter(|n| n.is("xf"))
        .enumerate()
        .filter_map(|(idx, xf)| {
            xf.attr("numFmtId")
                .is_some_and(|id| formats.contains(id))
                .then_some(idx)
        })
        .collect())
}

pub(super) fn book(zip: &mut Archive<'_>, out: &mut Visible, limits: Limits) -> Result<(), Skip> {
    let workbook = part(zip, "xl/workbook.xml")?;
    if !workbook.is("workbook") {
        return Err(Skip::Unreadable);
    }
    let list = workbook.child("sheets").ok_or(Skip::Unreadable)?;
    let refs = part(zip, "xl/_rels/workbook.xml.rels")?;
    if workbook.child("externalReferences").is_some() {
        out.skip(Skip::External);
    }
    if workbook.child("workbookProtection").is_some() {
        return Err(Skip::Protected);
    }
    let masked = hidden_formats(zip)?;
    let masked_style = |style: Option<&str>| {
        style.is_some_and(|s| s.parse::<usize>().map_or(true, |i| masked.contains(&i)))
    };
    let shared = if zip.contains("xl/sharedStrings.xml") {
        part(zip, "xl/sharedStrings.xml")?
            .kids()
            .filter(|n| n.is("si"))
            .map(|n| n.visible(&mut false))
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let mut text = String::new();
    for (i, entry) in list.kids().filter(|n| n.is("sheet")).enumerate() {
        if i >= 50 || i >= limits.pages as usize {
            out.skip(Skip::PageLimit);
            break;
        }
        let fallback = format!("лист {}", i + 1);
        let before = out.pieces.len();
        if entry.attr("state").is_some_and(|v| v != "visible") {
            out.part(fallback, before, Some(Skip::Hidden));
            continue;
        }
        let name = entry.attr("name").unwrap_or(&fallback);
        if name.chars().count() > 64 || name.chars().any(char::is_control) {
            out.part(fallback, before, Some(Skip::Unreadable));
            continue;
        }
        let worksheet = related(&refs, entry.relation().unwrap_or(""), "xl").and_then(|path| {
            if !path.starts_with("xl/worksheets/") {
                return Err(Skip::External);
            }
            part(zip, &path)
        });
        let sheet = match worksheet {
            Ok(s) => s,
            Err(why) => {
                out.part(name.to_owned(), before, Some(why));
                continue;
            }
        };
        if !sheet.is("worksheet") {
            out.part(name.to_owned(), before, Some(Skip::Unreadable));
            continue;
        }
        if sheet.child("sheetProtection").is_some() {
            out.part(name.to_owned(), before, Some(Skip::Protected));
            continue;
        }
        let Some(data) = sheet.child("sheetData") else {
            out.part(name.to_owned(), before, Some(Skip::MissingPart));
            continue;
        };
        let hidden_by_default = sheet.child("sheetFormatPr").is_some_and(|format| {
            format.flag("zeroHeight")
                || format
                    .attr("defaultRowHeight")
                    .and_then(|n| n.parse::<f32>().ok())
                    == Some(0.0)
        });
        let mut hidden = [false; 16_384];
        for col in sheet.all("col") {
            if col.flag("hidden")
                || col.attr("width").and_then(|n| n.parse::<f32>().ok()) == Some(0.0)
                || masked_style(col.attr("style"))
            {
                let from = col
                    .attr("min")
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(1);
                let to = col
                    .attr("max")
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(hidden.len());
                if from == 0 || from > to || to > hidden.len() {
                    return Err(Skip::Unreadable);
                }
                hidden[from - 1..to].fill(true);
                out.skip(Skip::Hidden);
            }
        }
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&format!("## {name}\n"));
        for line in data.kids().filter(|n| n.is("row")) {
            if line.flag("hidden")
                || (hidden_by_default && !matches!(line.attr("hidden"), Some("0" | "false")))
                || line.attr("ht").and_then(|n| n.parse::<f32>().ok()) == Some(0.0)
                || masked_style(line.attr("s"))
            {
                out.skip(Skip::Hidden);
                continue;
            }
            let mut row = Vec::<String>::new();
            for cell in line.kids().filter(|n| n.is("c")) {
                let reference = cell.attr("r").unwrap_or_default();
                let Some(col) = crate::docs::column_of(reference) else {
                    out.skip(Skip::MissingPart);
                    continue;
                };
                let number = reference.trim_start_matches(|x: char| x.is_ascii_alphabetic());
                if col >= hidden.len()
                    || !number
                        .parse::<u32>()
                        .is_ok_and(|n| (1..=1_048_576).contains(&n))
                    || line.attr("r").is_some_and(|r| r != number)
                {
                    out.skip(Skip::Unreadable);
                    continue;
                }
                if hidden[col] || masked_style(Some(cell.attr("s").unwrap_or("0"))) {
                    out.skip(Skip::Hidden);
                    continue;
                }
                let data = match value(cell, &shared) {
                    Ok(s) => s.replace(['\t', '\r', '\n'], " "),
                    Err(reason) => {
                        out.skip(reason);
                        continue;
                    }
                };
                if data.is_empty() {
                    continue;
                }
                if !out.add(format!("{name}!{reference}"), data.clone(), limits) {
                    out.part(
                        name.into(),
                        before,
                        Some(if out.skips.contains(&Skip::TextLimit) {
                            Skip::TextLimit
                        } else {
                            Skip::UnitLimit
                        }),
                    );
                    out.pages.push((0, text));
                    return Ok(());
                }
                let idx = col.min(row.len() + 50);
                if idx >= row.len() {
                    row.resize(idx + 1, String::new());
                }
                row[idx] = data;
            }
            if !row.is_empty() {
                text.push_str(&row.join("\t"));
                text.push('\n');
            }
        }
        out.part(
            name.into(),
            before,
            (out.pieces.len() == before).then_some(Skip::NoText),
        );
    }
    if !out.pieces.is_empty() {
        out.pages.push((0, text));
    }
    Ok(())
}
