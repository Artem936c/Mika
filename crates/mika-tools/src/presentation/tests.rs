use super::*;
use crate::{
    document_probe::office::xml::parse,
    office_package,
    report_content::Sales,
    report_pdf,
    word_document::{compose_word, Outline},
};

fn sample() -> (Sales, [String; 2]) {
    (
        Sales::march(),
        [
            "Начать с общей выручки.".into(),
            "Сверить даты. Это авторская заметка.".into(),
        ],
    )
}
fn modify(bytes: &[u8], path: &str, a: &str, b: &str) -> Vec<u8> {
    let mut p = unpack(bytes).unwrap();
    let xml = String::from_utf8_lossy(&p[path]);
    assert!(xml.contains(a), "{path} missing {a}");
    p.insert(path.to_string(), xml.replacen(a, b, 1).into_bytes());
    office_package::write(&p).unwrap()
}

#[test]
fn slide_claims_and_pdf_layout_are_read_back() {
    let (data, notes) = sample();
    let ppt = build_slides(&data, &notes).unwrap();
    let doc = Outline::sales(&data).unwrap();
    let word = compose_word(&doc, None).unwrap();
    let pdf = report_pdf::export_word(&word, &doc).unwrap();
    assert_eq!(
        report_pdf::verify_export(&pdf, &doc).unwrap().rows,
        data.rows().len()
    );
    let view = read_slides(&ppt, &data).unwrap();
    assert!(view.correction.is_none());
    assert_eq!(view.notes, notes);
    assert_eq!(&view.theme, "Mika");
    assert_eq!(&view.cover, "297 400 ₽");
    assert!(view.comparison.contains("32 200 ₽"));
    assert_eq!(view.rows, data.rows());
    let unpacked = unpack(&ppt).unwrap();
    let table = parse(&unpacked[SECOND]).unwrap();
    assert_eq!(table.all("tbl").len(), 1);
    assert_eq!(table.all("tc").len(), 20);
    assert!(table.all("pic").is_empty());
    assert_eq!(parse(&unpacked[FIRST]).unwrap().all("chart").len(), 1);
    assert!(unpacked.contains_key("ppt/embeddings/values.xlsx"));
    let stale = modify(&ppt, FIRST, "297 400 ₽", "297 040 ₽");
    let preview = read_slides(&stale, &data).unwrap();
    let offer = preview.correction.unwrap();
    assert_eq!(&offer.from, "297 040 ₽");
    assert_eq!(&offer.to, "297 400 ₽");
    assert!(verify_slides(&stale, &data).is_err());
    let fixed = fix_cover(&stale, &data, &offer).unwrap();
    assert_eq!(fixed, ppt);
    assert!(fix_cover(&fixed, &data, &offer).is_err());
    let again = verify_slides(&fixed, &data).unwrap();
    assert_eq!(again.notes, notes);
    let normal = unpack(&stale).unwrap();
    let repaired = unpack(&fixed).unwrap();
    for (k, v) in &normal {
        if k != FIRST {
            assert_eq!(&repaired[k], v)
        }
    }
}
#[test]
fn no_fix_for_changed_theme_table_font_chart_or_page_order() {
    let (sales, notes) = sample();
    let deck = build_slides(&sales, &notes).unwrap();
    for (p, a, b) in [
        (SECOND, "96 200 ₽", "95 500 ₽"),
        (FIRST, "32 200 ₽", "37 600 ₽"),
        (
            "ppt/theme/theme1.xml",
            r#"name="Mika""#,
            r#"name="Replacement""#,
        ),
        (FIRST, "Arial", "Unknown"),
        ("ppt/presentation.xml", r#"r:id="rId2""#, r#"r:id="rId3""#),
        ("ppt/charts/chart1.xml", "128400", "122200"),
        (SECOND, r#"cx="12192000""#, r#"cx="99999999""#),
    ] {
        assert!(
            read_slides(&modify(&deck, p, a, b), &sales).is_err(),
            "{p} {a}"
        );
    }
    let mut long = sales.clone();
    long.lines[1].name = "Ш".repeat(24);
    assert!(build_slides(&long, &notes).is_err());
}
#[test]
#[ignore = "render with external viewer"]
fn sample_editable_presentation() {
    let (data, notes) = sample();
    let bytes = build_slides(&data, &notes).unwrap();
    let root = std::path::PathBuf::from(std::env::var_os("MIKA_TEST_EXAMPLES").unwrap());
    std::fs::write(root.join("sales.pptx"), &bytes).unwrap();
    std::fs::write(
        root.join("stale.pptx"),
        modify(&bytes, FIRST, "297 400 ₽", "297 040 ₽"),
    )
    .unwrap()
}
