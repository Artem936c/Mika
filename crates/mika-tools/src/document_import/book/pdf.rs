//! A bounded, static ODS table printout. Use just the independently reopened
//! workbook. Keep the sheet and row/column addresses on every page.
use super::*;
use crate::report_pdf::Typeface;
use lopdf::{
    content::{Content, Operation},
    dictionary, Document, Object, Stream, StringFormat,
};

const BAD: Error = Error::ImportCheck;
const FORMAT: Error = Error::ImportLayout;
const PER_PAGE: u32 = 22;
const TABLE: f64 = 736.0;
fn show(cell: &Cell) -> Result<String> {
    let text = match cell {
        Cell::Text(v) => v.clone(),
        Cell::Date(v) => chrono::NaiveDate::from_ymd_opt(1899, 12, 30)
            .and_then(|n| n.checked_add_days(chrono::Days::new(u64::from(*v))))
            .ok_or(FORMAT)?
            .to_string(),
        Cell::Number(n) | Cell::Formula { value: Some(n), .. } => n.to_string(),
        Cell::Boolean(v) => v.to_string().to_uppercase(),
        _ => return Err(FORMAT),
    };
    if text.contains(['\n', '\t']) {
        return Err(FORMAT);
    }
    Ok(text)
}
#[derive(Default)]
struct Page {
    commands: Vec<Operation>,
    expected: String,
}
impl Page {
    fn text(&mut self, font: &mut Typeface, s: &str, size: f64, x: f64, y: f64) -> Result<()> {
        if s.is_empty() {
            return Ok(());
        }
        if x + font.width(s, size).map_err(|_| FORMAT)? > 815.0 || y < 20.0 {
            return Err(FORMAT);
        }
        let encoded = font.encode(s).map_err(|_| FORMAT)?;
        self.commands.extend([
            Operation::new("BT", vec![]),
            Operation::new("Tf", vec!["F1".into(), size.into()]),
            Operation::new("Td", vec![x.into(), y.into()]),
            Operation::new(
                "Tj",
                vec![Object::String(encoded, StringFormat::Hexadecimal)],
            ),
            Operation::new("ET", vec![]),
        ]);
        self.expected.push_str(s);
        Ok(())
    }
    fn band(&mut self, y: f64) {
        self.commands.extend([
            Operation::new("rg", vec![0.92.into(), 0.94.into(), 0.98.into()]),
            Operation::new(
                "re",
                vec![29.into(), (y - 5.).into(), 784.into(), 21.into()],
            ),
            Operation::new("f", vec![]),
            Operation::new("rg", vec![0.08.into(), 0.12.into(), 0.24.into()]),
        ]);
    }
}

fn widths(data: &sheet::Sheet, font: &Typeface) -> Result<(f64, Vec<f64>)> {
    let cols = data.cells.keys().map(|key| key.1).max().unwrap_or(1) as usize;
    if cols > 16 {
        return Err(FORMAT);
    }
    for size in [11., 10., 9., 8.] {
        let mut widths = vec![26.0f64; cols];
        for (&(_, c), value) in &data.cells {
            let width = font.width(&show(value)?, size).map_err(|_| FORMAT)? + 12.0;
            let slot = &mut widths[c as usize - 1];
            *slot = slot.max(width);
        }
        let total = widths.iter().sum::<f64>();
        if total <= TABLE {
            for width in &mut widths {
                *width += (TABLE - total) / cols as f64
            }
            return Ok((size, widths));
        }
    }
    Err(FORMAT)
}
fn pages(book: &Workbook, font: &mut Typeface) -> Result<Vec<Page>> {
    let mut pages = Vec::new();
    for data in &book.sheets {
        let rows = data.cells.keys().map(|key| key.0).max().unwrap_or(1);
        let (size, widths) = widths(data, font)?;
        for start in (1..=rows).step_by(PER_PAGE as usize) {
            if pages.len() >= 32 {
                return Err(Error::ImportLimit);
            }
            let mut page = Page::default();
            page.text(font, &data.name, 17., 35., 555.)?;
            page.band(520.);
            let mut x = 72.;
            for (i, width) in widths.iter().enumerate() {
                let header = sheet::label((1, i as u32 + 1));
                page.text(font, &header[..header.len() - 1], 10., x, 520.)?;
                x += width;
            }
            for row in start..=rows.min(start + PER_PAGE - 1) {
                let y = 520. - 21. * f64::from(row - start + 1);
                if row.is_multiple_of(2) {
                    page.band(y)
                }
                page.text(font, &row.to_string(), 9., 35., y)?;
                let mut x = 72.;
                for (i, width) in widths.iter().enumerate() {
                    if let Some(cell) = data.cells.get(&(row, i as u32 + 1)) {
                        page.text(font, &show(cell)?, size, x, y)?;
                    }
                    x += width;
                }
            }
            pages.push(page)
        }
    }
    Ok(pages)
}
fn compact(s: &str) -> String {
    s.split_whitespace().collect()
}
pub(super) fn write(book: &Workbook) -> Result<(Vec<u8>, usize)> {
    let mut font = Typeface::new(false).map_err(|_| FORMAT)?;
    let pages = pages(book, &mut font)?;
    let mut doc = Document::with_version("1.7");
    let root = doc.new_object_id();
    let face = font.install(&mut doc);
    let resources = doc.add_object(dictionary! {"Font"=>dictionary!{"F1"=>face}});
    let mut kids = Vec::new();
    let mut expected = Vec::new();
    for Page {
        commands,
        expected: words,
    } in pages
    {
        let stream = Content {
            operations: commands,
        }
        .encode()
        .map_err(|_| BAD)?;
        let contents = doc.add_object(Stream::new(dictionary! {}, stream));
        let id = doc.add_object(dictionary! {
            "Type"=>"Page","Parent"=>root,"Resources"=>resources,"Contents"=>contents,
            "MediaBox"=>vec![0.into(),0.into(),842.into(),595.into()]
        });
        kids.push(Object::Reference(id));
        expected.push(words);
    }
    let count = kids.len();
    doc.set_object(
        root,
        dictionary! {"Type"=>"Pages","Count"=>count as i64,"Kids"=>kids},
    );
    let catalog = doc.add_object(dictionary! {"Type"=>"Catalog","Pages"=>root});
    doc.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).map_err(|_| BAD)?;
    let fresh = Document::load_mem(&bytes).map_err(|_| BAD)?;
    if fresh.get_pages().len() != count {
        return Err(BAD);
    }
    for (i, words) in expected.into_iter().enumerate() {
        let read = fresh.extract_text(&[i as u32 + 1]).map_err(|_| BAD)?;
        if compact(&read) != compact(&words) {
            return Err(BAD);
        }
    }
    Ok((bytes, count))
}
