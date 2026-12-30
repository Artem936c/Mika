use super::*;
use crate::{report_content::Sales, word_document::compose_word};
use lopdf::{content::Content, Document};
fn example() -> (Outline, Vec<u8>) {
    let outline = Outline::sales(&Sales::march()).unwrap();
    let doc = compose_word(&outline, None).unwrap();
    (outline, doc)
}
fn changed(bytes: &[u8], transform: impl FnOnce(&mut Document)) -> Vec<u8> {
    let mut doc = Document::load_mem(bytes).unwrap();
    transform(&mut doc);
    let mut out = Vec::new();
    doc.save_to(&mut out).unwrap();
    out
}
#[test]
fn word_export_requires_readable_text_and_all_regions() {
    let (expected, word) = example();
    let data = export_word(&word, &expected).unwrap();
    assert_eq!(data, export_word(&word, &expected).unwrap());
    let result = verify_export(&data, &expected).unwrap();
    assert_eq!(result.pages, 1);
    assert_eq!(result.rows, 5);
    let text = Document::load_mem(&data)
        .unwrap()
        .extract_text(&[1])
        .unwrap()
        .replace('\u{a0}', " ");
    for item in [
        "297 400 ₽",
        "84 900 ₽",
        "32 200 ₽",
        "21.03.2026",
        "Файл 3",
        "Страница 1",
    ] {
        assert!(text.contains(item), "{item}\n{text}")
    }
    let no_line = changed(&data, |doc| {
        let page = doc.get_pages()[&1];
        let mut content = Content::decode(&doc.get_page_content(page)).unwrap();
        let i = content
            .operations
            .iter()
            .position(|op| op.operator == "Tj")
            .unwrap();
        content.operations.remove(i);
        doc.change_page_content(page, content.encode().unwrap())
            .unwrap()
    });
    assert!(verify_export(&no_line, &expected).is_err());
    let other_font = changed(&data, |doc| {
        let page = doc.get_pages()[&1];
        let font = doc
            .get_page_fonts(page)
            .unwrap()
            .get(b"F1".as_slice())
            .unwrap()
            .get(b"DescendantFonts")
            .unwrap()
            .as_array()
            .unwrap()[0]
            .as_reference()
            .unwrap();
        doc.get_dictionary_mut(font)
            .unwrap()
            .set("BaseFont", "Helvetica");
    });
    assert!(verify_export(&other_font, &expected).is_err());
    let mut stale = expected.clone();
    stale.rows[2][2] = "97 500 ₽".into();
    assert!(export_word(&word, &stale).is_err());
    assert!(verify_export(&data, &stale).is_err());
}
#[test]
fn word_pdf_rejects_overflow_and_unavailable_glyphs() {
    let (mut v, _) = example();
    v.rows[2][2] = "1".repeat(99);
    let word = compose_word(&v, None).unwrap();
    assert_eq!(export_word(&word, &v), Err(E::Layout));
    v.rows[2][2] = "🔬".into();
    let word = compose_word(&v, None).unwrap();
    assert_eq!(export_word(&word, &v), Err(E::UnsupportedFont));
}
#[test]
#[ignore = "independent visual check with Poppler"]
fn monthly_pdf_sample() {
    let (expected, word) = example();
    let data = export_word(&word, &expected).unwrap();
    let root = std::path::PathBuf::from(std::env::var_os("MIKA_TEST_EXAMPLES").unwrap());
    std::fs::write(root.join("monthly-local.pdf"), data).unwrap();
}
