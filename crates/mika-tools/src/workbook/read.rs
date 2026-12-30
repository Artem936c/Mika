use super::{day, money, Mismatch as E};
use crate::document_probe::{
    office::{
        archive::Archive,
        related,
        xml::{parse, Node},
    },
    Skip,
};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Layout {
    pub styles: Vec<u8>,
    pub widths: [String; 4],
    pub heights: Vec<String>,
    pub cells: BTreeMap<String, usize>,
    pub formats: Vec<u32>,
    pub grid: bool,
}
#[derive(Debug)]
pub(super) struct Cell {
    pub value: String,
    pub formula: Option<String>,
    pub number: bool,
}
#[derive(Debug)]
pub struct BookReadback {
    pub(super) cells: BTreeMap<String, Cell>,
    pub(super) sheet: String,
    pub(super) layout: Layout,
}
type Checked<T> = Result<T, E>;
impl From<Skip> for E {
    fn from(e: Skip) -> Self {
        match e {
            Skip::Changed | Skip::Revoked | Skip::NotSelected => E::Revision,
            Skip::External | Skip::Protected | Skip::Hidden => E::Unsafe,
            _ => E::Unreadable,
        }
    }
}
fn one<'a>(n: &'a Node, name: &str) -> Checked<&'a Node> {
    let mut nodes = n.kids().filter(|e| e.is(name));
    let first = nodes.next().ok_or(E::Shape)?;
    if nodes.next().is_some() {
        return Err(E::Shape);
    }
    Ok(first)
}
fn size(s: Option<&str>, fallback: &str) -> Checked<String> {
    let value = s.unwrap_or(fallback);
    if !(1..=10).contains(&value.len())
        || !value.bytes().all(|v| v.is_ascii_digit() || v == b'.')
        || !value
            .parse::<f32>()
            .is_ok_and(|v| (1.0..=409.0).contains(&v))
    {
        return Err(E::Unsafe);
    }
    Ok(value.into())
}
fn styles(data: &[u8]) -> Checked<Vec<u32>> {
    if data.len() > 256_000 {
        return Err(E::Shape);
    }
    let root = parse(data)?;
    // Styles are the only original XML retained in the new package. Accept
    // only declarative formats and no custom code, extensions or references.
    if !root.is("styleSheet")
        || root.kids().any(|n| {
            !matches!(
                n.name(),
                "fonts"
                    | "fills"
                    | "borders"
                    | "cellStyleXfs"
                    | "cellXfs"
                    | "cellStyles"
                    | "numFmts"
                    | "dxfs"
                    | "tableStyles"
                    | "colors"
            )
        })
        || !root.all("extLst").is_empty()
    {
        return Err(E::Unsafe);
    }
    let mut formats = Vec::new();
    for xf in one(&root, "cellXfs")?.kids() {
        if !xf.is("xf") || xf.child("protection").is_some_and(|n| n.flag("hidden")) {
            return Err(E::Unsafe);
        }
        let id = xf
            .attr("numFmtId")
            .unwrap_or("0")
            .parse()
            .map_err(|_| E::Shape)?;
        formats.push(id);
    }
    Ok(formats)
}
fn value(cell: &Node, shared: &[String]) -> Checked<Cell> {
    let number = matches!(cell.attr("t"), None | Some("n"));
    let formula = cell.child("f").map(|v| v.text.clone());
    if cell.kids().any(|n| !matches!(n.name(), "f" | "v" | "is"))
        || cell.kids().filter(|n| n.is("f")).count() > 1
        || cell.attr("cm").is_some()
        || cell.attr("vm").is_some()
    {
        return Err(E::Shape);
    }
    if formula.is_some()
        && (!number
            || cell
                .child("f")
                .unwrap()
                .attr("t")
                .is_some_and(|v| v != "normal"))
    {
        return Err(E::UnknownFormula);
    }
    let text = match cell.attr("t") {
        Some("s") => {
            let i = one(cell, "v")?
                .text
                .parse::<usize>()
                .map_err(|_| E::Shape)?;
            shared.get(i).ok_or(E::Shape)?.clone()
        }
        Some("inlineStr") => one(cell, "is")?.visible(&mut false),
        Some("n" | "str" | "d") | None => {
            if cell.child("v").is_none() && formula.is_some() {
                return Err(E::Cache);
            }
            if cell.child("v").is_none() {
                String::new()
            } else {
                one(cell, "v")?.text.clone()
            }
        }
        _ => return Err(E::Value),
    };
    if text.len() > 1024 || text.chars().any(char::is_control) {
        return Err(E::Shape);
    }
    Ok(Cell {
        value: text,
        number,
        formula,
    })
}
impl BookReadback {
    pub fn read(bytes: &[u8]) -> Checked<Self> {
        let mut zip = Archive::open(bytes)?;
        if zip.paths().any(|path| {
            path.ends_with(".bin")
                || path.starts_with("xl/externalLinks/")
                || path.contains("embeddings/")
                || path.ends_with("/connections.xml")
                || path.ends_with("vmlDrawing1.vml")
        }) {
            return Err(E::Unsafe);
        }
        let book = parse(&zip.member("xl/workbook.xml")?)?;
        let rels = parse(&zip.member("xl/_rels/workbook.xml.rels")?)?;
        let entry = one(one(&book, "sheets")?, "sheet")?;
        if entry.attr("state").is_some_and(|s| s != "visible")
            || book.child("workbookPr").is_some_and(|n| n.flag("date1904"))
            || book.child("workbookProtection").is_some()
            || book.child("externalReferences").is_some()
            || rels
                .kids()
                .any(|v| v.attr("TargetMode").is_some_and(|m| m != "Internal"))
        {
            return Err(E::Unsafe);
        }
        let sheet = entry.attr("name").ok_or(E::Shape)?.to_string();
        let path = related(&rels, entry.relation().ok_or(E::Shape)?, "xl")?;
        if !path.starts_with("xl/worksheets/") {
            return Err(E::Unsafe);
        }
        let shared = if zip.contains("xl/sharedStrings.xml") {
            parse(&zip.member("xl/sharedStrings.xml")?)?
                .kids()
                .filter(|n| n.is("si"))
                .map(|n| n.visible(&mut false))
                .collect::<Vec<_>>()
        } else {
            vec![]
        };
        let body = parse(&zip.member(&path)?)?;
        let content = one(&body, "sheetData")?;
        if !body.is("worksheet")
            || body
                .child("sheetFormatPr")
                .is_some_and(|s| s.flag("zeroHeight"))
            || body.kids().any(|n| {
                matches!(
                    n.name(),
                    "sheetProtection"
                        | "hyperlinks"
                        | "conditionalFormatting"
                        | "drawing"
                        | "oleObjects"
                        | "extLst"
                        | "legacyDrawing"
                )
            })
        {
            return Err(E::Unsafe);
        }
        let style_bytes = zip.member("xl/styles.xml")?;
        let formats = styles(&style_bytes)?;
        let mut layout = Layout {
            styles: style_bytes,
            widths: ["22", "21", "24", "32"].map(str::to_string),
            heights: vec![],
            cells: BTreeMap::new(),
            formats,
            grid: body
                .child("sheetViews")
                .and_then(|n| n.child("sheetView"))
                .and_then(|n| n.attr("showGridLines"))
                .is_none_or(|v| v != "0" && v != "false"),
        };
        for col in body.all("col") {
            if col.flag("hidden") {
                return Err(E::Unsafe);
            }
            let first = col
                .attr("min")
                .and_then(|a| a.parse::<usize>().ok())
                .ok_or(E::Shape)?;
            let last = col
                .attr("max")
                .and_then(|a| a.parse::<usize>().ok())
                .ok_or(E::Shape)?;
            if first == 0 || last < first || last > 4 {
                return Err(E::Shape);
            }
            layout.widths[first - 1..last].fill(size(col.attr("width"), "22")?);
        }
        let mut cells = BTreeMap::new();
        for row in content.kids() {
            if !row.is("row") || row.flag("hidden") {
                return Err(E::Unsafe);
            }
            let r = row
                .attr("r")
                .and_then(|v| v.parse::<usize>().ok())
                .ok_or(E::Shape)?;
            if r <= layout.heights.len() || r > 14 {
                return Err(E::Shape);
            }
            layout.heights.resize(r - 1, "27".into());
            layout.heights.push(size(row.attr("ht"), "27")?);
            for node in row.kids() {
                let a = node.attr("r").ok_or(E::Shape)?;
                if !node.is("c")
                    || !matches!(a.as_bytes().first(), Some(b'A'..=b'D'))
                    || a[1..] != r.to_string()
                {
                    return Err(E::Shape);
                }
                let s = node
                    .attr("s")
                    .unwrap_or("0")
                    .parse()
                    .map_err(|_| E::Shape)?;
                if s >= layout.formats.len() || layout.formats[s] >= 164 {
                    return Err(E::Unsafe);
                }
                layout.cells.insert(a.to_string(), s);
                if cells.insert(a.to_string(), value(node, &shared)?).is_some() {
                    return Err(E::Shape);
                }
            }
        }
        if body
            .all("mergeCell")
            .iter()
            .any(|n| n.attr("ref") != Some("A1:D1"))
        {
            return Err(E::Shape);
        }
        Ok(Self {
            sheet,
            cells,
            layout,
        })
    }
    pub(super) fn cell(&self, key: &str) -> Checked<&Cell> {
        self.cells.get(key).ok_or(E::Shape)
    }
    pub(super) fn text(&self, key: &str) -> Checked<&str> {
        let c = self.cell(key)?;
        if c.formula.is_some() {
            return Err(E::UnknownFormula);
        }
        Ok(&c.value)
    }
    pub(crate) fn amount(&self, key: &str) -> Checked<i64> {
        if !self.cell(key)?.number {
            return Err(E::Value);
        }
        money(self.text(key)?).ok_or(E::Value)
    }
    pub(super) fn date(&self, key: &str) -> Checked<chrono::NaiveDate> {
        let v = self.text(key)?;
        if v.bytes().all(|b| b.is_ascii_digit()) && !self.cell(key)?.number {
            return Err(E::Date);
        }
        day(v).ok_or(E::Date)
    }
    pub(super) fn heading(&self, r: usize) -> Checked<()> {
        for (k, v) in [("A", "Регион"), ("B", "Дата"), ("D", "Источник")] {
            if self.text(&format!("{k}{r}"))? != v {
                return Err(E::Shape);
            }
        }
        if self.text(&format!("C{r}"))? != "Выручка, ₽" {
            return Err(E::Unit);
        }
        Ok(())
    }
}

impl Layout {
    pub(super) fn displays_money(&self, key: &str, cents: i64) -> bool {
        let Some(&format) = self.cells.get(key).and_then(|i| self.formats.get(*i)) else {
            return false;
        };
        match format {
            0 | 2 | 4 => true,
            1 | 3 => cents % 100 == 0,
            _ => false,
        }
    }
}

impl BookReadback {
    pub(super) fn template(&self) -> Checked<Vec<String>> {
        let stop = self.layout.heights.len();
        if self.sheet != "Продажи"
            || !(5..=14).contains(&stop)
            || self.text("A1")?.is_empty()
            || self.text(&format!("A{stop}"))? != "Итого"
        {
            return Err(E::Shape);
        }
        self.heading(2)?;
        let key = format!("C{stop}");
        if self
            .cells
            .iter()
            .any(|(name, c)| name != &key && c.formula.is_some())
        {
            return Err(E::UnknownFormula);
        }
        let mut keys = Vec::new();
        let mut sum = 0i64;
        for i in 3..stop {
            let name = self.text(&format!("A{i}"))?;
            if !super::safe_name(name, 24) {
                return Err(E::Region);
            }
            keys.push(name.to_owned());
            self.date(&format!("B{i}"))?;
            let addr = format!("C{i}");
            let value = self.amount(&addr)?;
            if !self.layout.displays_money(&addr, value) {
                return Err(E::Theme);
            }
            sum += value;
            self.text(&format!("D{i}"))?;
        }
        if keys
            .iter()
            .map(|v| v.to_lowercase())
            .collect::<super::BTreeSet<_>>()
            .len()
            != keys.len()
        {
            return Err(E::Duplicate);
        }
        let cell = self.cell(&key)?;
        let f = cell.formula.as_deref().ok_or(E::Range)?;
        if !f.starts_with("SUM(") {
            return Err(E::UnknownFormula);
        }
        if f != format!("SUM(C3:C{})", stop - 1) {
            return Err(E::Range);
        }
        if money(&cell.value) != Some(sum) {
            return Err(E::Cache);
        }
        if !self.layout.displays_money(&key, sum) {
            return Err(E::Theme);
        }
        self.text(&format!("B{stop}"))?;
        self.text(&format!("D{stop}"))?;
        Ok(keys)
    }
}
