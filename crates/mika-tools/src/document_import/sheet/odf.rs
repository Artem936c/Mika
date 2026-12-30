use super::*;
use crate::document_probe::office::xml::Node;
const BAD: Error = Error::ImportLayout;

fn repeat(node: &Node, key: &str) -> Result<u32> {
    node.local_attr(key)
        .unwrap_or("1")
        .parse()
        .ok()
        .filter(|v| *v > 0)
        .ok_or(BAD)
}
fn text(cell: &Node) -> Result<String> {
    if let Some(value) = cell.local_attr("string-value") {
        return Ok(value.into());
    }
    fn append(n: &Node, out: &mut String) -> Result<()> {
        if n.kids().next().is_some() && !n.text.is_empty() {
            return Err(BAD);
        }
        out.push_str(&n.text);
        for c in n.kids() {
            match c.name() {
                "span" => append(c, out)?,
                "tab" => out.push('\t'),
                "line-break" => out.push('\n'),
                "s" => {
                    let count = repeat(c, "c")?;
                    if count > 256 {
                        return Err(BAD);
                    }
                    out.push_str(&" ".repeat(count as usize));
                }
                _ => return Err(BAD),
            }
            if out.len() > 8192 {
                return Err(Error::ImportLimit);
            }
        }
        Ok(())
    }
    let mut value = String::new();
    for (i, p) in cell.kids().enumerate() {
        if !p.is("p") {
            return Err(BAD);
        }
        if i > 0 {
            value.push('\n')
        }
        append(p, &mut value)?;
    }
    Ok(value)
}
fn value(n: &Node) -> Result<Option<Cell>> {
    let number = || safe_number(n.local_attr("value").ok_or(BAD)?.parse().map_err(|_| BAD)?);
    let kind = n.local_attr("value-type");
    if let Some(expr) = n.local_attr("formula") {
        if !matches!(kind, Some("float") | None) {
            return Err(Error::ImportFormula);
        }
        return Ok(Some(Cell::Formula {
            expr: Formula::from_text(expr, true)?,
            value: n.local_attr("value").map(|_| number()).transpose()?,
        }));
    }
    Ok(Some(match kind {
        Some("string") => Cell::Text(text(n)?),
        Some("float") => Cell::Number(number()?),
        Some("date") => Cell::Date(parse_date(n.local_attr("date-value").ok_or(BAD)?)?),
        Some("boolean") => Cell::Boolean(
            n.local_attr("boolean-value")
                .ok_or(BAD)?
                .parse()
                .map_err(|_| BAD)?,
        ),
        None if n.kids().next().is_none() && n.text.trim().is_empty() => return Ok(None),
        _ => return Err(BAD),
    }))
}
pub(in crate::document_import) fn odf(body: &Node) -> Result<Workbook> {
    let mut book = Workbook::default();
    if !body.all("named-expressions").is_empty() || !body.all("database-ranges").is_empty() {
        return Err(BAD);
    }
    let mut remaining = CELLS;
    for table in body.kids().filter(|n| n.is("table")) {
        if book.sheets.len() >= SHEETS {
            return Err(Error::ImportLimit);
        }
        let mut sheet = Sheet::new(table.local_attr("name").ok_or(BAD)?)?;
        if !table.all("covered-table-cell").is_empty()
            || !table.all("table-row-group").is_empty()
            || !table.all("table-column-group").is_empty()
        {
            return Err(BAD);
        }
        let mut r = 1u32;
        for row in table.all("table-row") {
            let height = repeat(row, "number-rows-repeated")?;
            let mut c = 1u32;
            for n in row.kids() {
                if !n.is("table-cell")
                    || n.local_attr("number-rows-spanned").is_some()
                    || n.local_attr("number-columns-spanned").is_some()
                {
                    return Err(BAD);
                }
                let width = repeat(n, "number-columns-repeated")?;
                if let Some(item) = value(n)? {
                    if height != 1 || width != 1 {
                        return Err(BAD);
                    }
                    remaining = remaining.checked_sub(1).ok_or(Error::ImportLimit)?;
                    sheet.push((r, c), item)?;
                }
                c = c
                    .checked_add(width)
                    .filter(|n| *n <= 16_385)
                    .ok_or(Error::ImportLimit)?;
            }
            r = r
                .checked_add(height)
                .filter(|n| *n <= 1_048_577)
                .ok_or(Error::ImportLimit)?;
        }
        // Only typed values are regenerated. Show the loss of comments
        // and shapes separately from the workbook's formatting.
        book.objects += table.all("annotation").len();
        for shapes in table.all("shapes") {
            book.objects += shapes.kids().count()
        }
        for row in table.all("table-row") {
            book.objects += row.all("frame").len()
        }
        book.sheets.push(sheet);
    }
    if body.all("table").len() != book.sheets.len() {
        return Err(BAD);
    }
    book.check()?;
    Ok(book)
}
