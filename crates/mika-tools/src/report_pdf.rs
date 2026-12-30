//! Local export of the supported one-page Word report. Only the DOCX
//! readback is used to lay out the PDF. The parser is never given arbitrary
//! PDF input here, only the bounded bytes of the file just produced.
use crate::{
    report_content::{ComposeError as E, Result},
    word_document::{verify_word, Outline},
};
use lopdf::{
    content::{Content, Operation},
    dictionary, Document, Object, Stream, StringFormat,
};
use serde::Serialize;
mod layout;
mod typeface;
use layout::{Item, Page, HEIGHT};
pub(crate) use typeface::Typeface;
#[cfg(test)]
mod tests;

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Export {
    pub pages: usize,
    pub rows: usize,
}

fn generate(page: &mut Page) -> Result<Vec<u8>> {
    let mut doc = Document::with_version("1.7");
    let tree = doc.new_object_id();
    let mut operations = Vec::new();
    let mut op = |name, params| operations.push(Operation::new(name, params));
    for item in &page.items {
        let (Item::Box { color, .. } | Item::Text { color, .. }) = item;
        op(
            "rg",
            color
                .iter()
                .map(|n| Object::Real(f64::from(*n) / 255.))
                .collect(),
        );
        match item {
            Item::Box { x, y, w, h, .. } => {
                op(
                    "re",
                    vec![
                        (*x).into(),
                        (HEIGHT - y - h).into(),
                        (*w).into(),
                        (*h).into(),
                    ],
                );
                op("f", vec![])
            }
            Item::Text {
                words,
                x,
                y,
                size,
                bold,
                ..
            } => {
                let chars = page.fonts[usize::from(*bold)].encode(words)?;
                op("BT", vec![]);
                op(
                    "Tf",
                    vec![if *bold { "F2" } else { "F1" }.into(), (*size).into()],
                );
                op(
                    "Tm",
                    vec![
                        1.into(),
                        0.into(),
                        0.into(),
                        1.into(),
                        (*x).into(),
                        (HEIGHT - y).into(),
                    ],
                );
                op("Tj", vec![Object::String(chars, StringFormat::Hexadecimal)]);
                op("ET", vec![]);
            }
        }
    }
    let base = page.fonts[0].install(&mut doc);
    let bold = page.fonts[1].install(&mut doc);
    let resources = doc.add_object(dictionary! {"Font"=>dictionary!{"F1"=>base,"F2"=>bold}});
    let content = Content { operations }
        .encode()
        .map_err(|_| E::PdfVerification)?;
    let stream = doc.add_object(Stream::new(dictionary! {}, content));
    let page_id = doc.add_object(dictionary! {
        "Type"=>"Page","Parent"=>tree,"MediaBox"=>vec![0.into(),0.into(),595.into(),842.into()],
        "Contents"=>stream,"Resources"=>resources
    });
    doc.set_object(
        tree,
        dictionary! {"Type"=>"Pages","Kids"=>vec![Object::Reference(page_id)],"Count"=>1},
    );
    let catalog = doc.add_object(
        dictionary! {"Type"=>"Catalog","Pages"=>tree,"Lang"=>Object::string_literal("ru-RU")},
    );
    doc.trailer.set("Root", catalog);
    let mut data = Vec::new();
    doc.save_to(&mut data).map_err(|_| E::PdfVerification)?;
    Ok(data)
}

fn verify(data: &[u8], page: &Page, n: usize) -> Result<Export> {
    let bad = E::PdfVerification;
    let doc = Document::load_mem(data).map_err(|_| bad)?;
    let pages = doc.get_pages();
    if pages.len() != 1 {
        return Err(bad);
    }
    let id = *pages.get(&1).ok_or(bad)?;
    let content = Content::decode(&doc.get_page_content(id)).map_err(|_| bad)?;
    let lines = page
        .items
        .iter()
        .filter_map(|v| {
            if let Item::Text { words, .. } = v {
                Some(words.as_str())
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    if doc.get_page_fonts(id).map_err(|_| bad)?.len() != 2
        || content
            .operations
            .iter()
            .filter(|op| op.operator == "Tj")
            .count()
            != lines.len()
    {
        return Err(bad);
    }
    let body = doc.extract_text(&[1]).map_err(|_| bad)?;
    let without_whitespace = |v: &str| v.split_whitespace().collect::<String>();
    if without_whitespace(&body) != without_whitespace(&lines.join("")) {
        return Err(bad);
    }
    Ok(Export { pages: 1, rows: n })
}

pub fn export_word(word: &[u8], expected: &Outline) -> Result<Vec<u8>> {
    let read = verify_word(word, expected)?;
    let mut page = Page::prepare(&read)?;
    let data = generate(&mut page)?;
    verify(&data, &page, read.rows.len())?;
    Ok(data)
}
pub fn verify_export(data: &[u8], expected: &Outline) -> Result<Export> {
    let mut page = Page::prepare(expected)?;
    // Compare the entire deterministic layout, embedded fonts and annotations
    // before decoding even a byte from a file that may have changed on disk.
    if data.len() > 2_500_000 || data != generate(&mut page)? {
        return Err(E::PdfVerification);
    }
    verify(data, &page, expected.rows.len())
}
