use super::*;
use crate::{
    document_probe::office::{archive::Archive, xml::parse},
    office_package,
    report_content::{Meeting, Note, Role, Sales},
};

fn check_parts(bytes: &[u8]) -> office_package::Parts {
    let mut arch = Archive::open(bytes).unwrap();
    let names = arch.paths().map(str::to_owned).collect::<Vec<_>>();
    names
        .into_iter()
        .map(|name| {
            let data = arch.member(&name).unwrap();
            parse(&data).unwrap();
            (name, data)
        })
        .collect()
}
fn meeting() -> Meeting {
    Meeting::from_notes(
        "Подготовка к выпуску",
        &[
            Note {
                line: 3,
                role: Role::Decision,
                text: "Собрать комплект примеров.".into(),
            },
            Note {
                line: 5,
                role: Role::Proposal,
                text: "Проверить озвучку на встрече.".into(),
            },
            Note {
                line: 9,
                role: Role::Decision,
                text: "Собрать комплект примеров.".into(),
            },
        ],
    )
    .unwrap()
}
#[test]
fn word_template_preserves_untouched_parts() {
    let brief = meeting();
    let outline = Outline::minutes(&brief).unwrap();
    let a = compose_word(&outline, None).unwrap();
    let result = verify_word(&a, &outline).unwrap();
    assert!(result.rows[1].iter().any(|s| s == "Не указан"));
    assert!(result.rows[2].iter().any(|s| s == "Предложение"));
    assert!(!result.rows[2].iter().any(|s| s == "Решение"));
    let parts = check_parts(&a);
    for n in [
        "word/header1.xml",
        "word/footer1.xml",
        "word/styles.xml",
        "word/footnotes.xml",
        "word/comments.xml",
    ] {
        assert!(parts.contains_key(n), "{n}");
    }
    let main = &parts["word/document.xml"];
    let xml = String::from_utf8_lossy(main);
    assert!(
        xml.contains("TOC ")
            && xml.contains("footnoteReference")
            && xml.contains("commentReference")
    );
    let item = sections(&a)
        .unwrap()
        .into_iter()
        .find(|v| v.text == outline.summary)
        .unwrap();
    let order = WordPatch {
        index: item.index,
        before: item.text.clone(),
        after: "Рабочая встреча команды.".into(),
    };
    let b = patch_paragraph(&a, &order).unwrap();
    let next = check_parts(&b);
    for (name, blob) in &parts {
        if name != "word/document.xml" {
            assert_eq!(&next[name], blob, "{name}")
        }
    }
    let edited = String::from_utf8_lossy(&next["word/document.xml"]);
    assert_eq!(edited, xml.replacen(&order.before, &order.after, 1));
    assert!(patch_paragraph(&b, &order).is_err());
    assert!(verify_word(&b, &outline).is_err());
    assert!(patch_paragraph(
        &a,
        &WordPatch {
            after: " \n".into(),
            ..order
        }
    )
    .is_err());
}

#[test]
fn monthly_word_preserves_totals_dates_history_and_boundaries() {
    let sales = Sales::march();
    let outline = Outline::sales(&sales).unwrap();
    let a = compose_word(&outline, None).unwrap();
    let read = verify_word(&a, &outline).unwrap();
    assert!(read.lead.contains("297\u{a0}400\u{a0}₽"));
    assert!(read.summary.contains("32 200 ₽"));
    assert!(read.detail.contains("21.02.2026") && read.detail.contains("84 900 ₽"));
    assert_eq!(read.rows.last().unwrap()[2], "297 400 ₽");
    assert!(!read.rows.iter().flatten().any(|s| s.contains("84 900")));
    let mut changed = sales.clone();
    changed.lines[1].kopecks = 9_750_000;
    assert!(Outline::sales(&changed).is_err());
    changed.total = 29_870_000;
    changed.delta = 3_090_000;
    let next = Outline::sales(&changed).unwrap();
    let rebuilt = compose_word(&next, Some(&a)).unwrap();
    verify_word(&rebuilt, &next).unwrap();
    assert!(verify_word(&rebuilt, &outline).is_err());
    let p = check_parts(&a);
    let p2 = check_parts(&rebuilt);
    for (name, blob) in p {
        if name != "word/document.xml" {
            assert_eq!(blob, p2[&name])
        }
    }
    changed.lines[1].name = "Западное отделение с чрезвычайно длинным названием".into();
    assert!(Outline::sales(&changed).is_err());
}

#[test]
fn word_rejects_ambiguous_edits_and_unsafe_templates() {
    let outline = Outline::minutes(&meeting()).unwrap();
    let word = compose_word(&outline, None).unwrap();
    let a = sections(&word)
        .unwrap()
        .into_iter()
        .find(|s| s.text == outline.summary)
        .unwrap();
    let patch = WordPatch {
        index: a.index,
        before: a.text.clone(),
        after: "Сверили текст и позиции.".into(),
    };
    for bad in ["word/vbaProject.bin", "word/embeddings/oleObject1.bin"] {
        let mut p = check_parts(&word);
        p.insert(bad.into(), b"bytes".to_vec());
        let bytes = office_package::write(&p).unwrap();
        assert!(patch_paragraph(&bytes, &patch).is_err());
        assert!(compose_word(&outline, Some(&bytes)).is_err())
    }
    let alter = |key: &str, before: &str, after: &str| {
        let mut p = check_parts(&word);
        let xml = String::from_utf8_lossy(&p[key]).replacen(before, after, 1);
        p.insert(key.into(), xml.into_bytes());
        office_package::write(&p).unwrap()
    };
    let bad = alter(
        "word/_rels/document.xml.rels",
        "styles.xml",
        "https://outside.invalid/file.xml",
    );
    assert!(patch_paragraph(&bad, &patch).is_err());
    let moved = alter("word/document.xml", &a.text, "Changed");
    assert!(patch_paragraph(&moved, &patch).is_err());
    let hidden = alter(
        "word/document.xml",
        &a.text,
        "</w:t></w:r><w:r><w:rPr><w:vanish/></w:rPr><w:t>Hidden",
    );
    assert!(patch_paragraph(&hidden, &patch).is_err());
}

#[test]
#[ignore = "writes local synthetic samples for independent layout QA"]
fn word_layout_examples() {
    let root = std::path::PathBuf::from(std::env::var_os("MIKA_TEST_EXAMPLES").unwrap());
    for (n, spec) in [
        ("monthly", Outline::sales(&Sales::march()).unwrap()),
        ("minutes", Outline::minutes(&meeting()).unwrap()),
    ] {
        std::fs::write(
            root.join(format!("{n}.docx")),
            compose_word(&spec, None).unwrap(),
        )
        .unwrap();
    }
}

#[test]
fn same_text_in_two_sections_is_replaced_by_position_not_by_search() {
    let mut outline = Outline::minutes(&meeting()).unwrap();
    outline.detail = outline.summary.clone();
    let bytes = compose_word(&outline, None).unwrap();
    let repeated = sections(&bytes)
        .unwrap()
        .into_iter()
        .filter(|s| s.text == outline.summary)
        .collect::<Vec<_>>();
    assert_eq!(repeated.len(), 2);
    let change = WordPatch {
        index: repeated[1].index,
        before: repeated[1].text.clone(),
        after: "Обновили только второй абзац & текст.".into(),
    };
    let new = patch_paragraph(&bytes, &change).unwrap();
    let data = sections(&new).unwrap();
    assert!(data
        .iter()
        .any(|s| s.text == outline.summary && s.index == repeated[0].index));
    assert!(data
        .iter()
        .any(|s| s.text == change.after && s.index == change.index));
}

#[test]
fn explicit_deadline_is_distinct_from_dates_mentioned_in_notes() {
    assert_eq!(deadline("Срок до 21.03.2026."), Some("21.03.2026"));
    assert_eq!(
        deadline("Сделать к встрече. Срок: 01.04.2026"),
        Some("01.04.2026")
    );
    assert_eq!(deadline("Встреча 21.03.2026."), None);
    assert_eq!(deadline("Срок: 21.02.2026 или 21.03.2026."), None);
    assert_eq!(deadline("Срок: 31.02.2026."), None);
    assert_eq!(deadline("Срок 01.02.2026. Срок 03.02.2026."), None);
    assert_eq!(deadline("Срок перенесён, было 01.02.2026"), None);
}
