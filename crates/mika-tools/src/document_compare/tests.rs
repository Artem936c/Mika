use super::*;
use crate::{
    office_package,
    word_document::{self as word, compose_word, Outline, Type},
};

fn edition(other: bool, style: &str) -> Vec<u8> {
    let brief = Outline {
        kind: Type::Minutes,
        heading: "Договор".into(),
        lead: "1.1 Передача объекта".into(),
        summary: if other {
            "2.1 Срок — 10 календарных дней, до 18.02.2027."
        } else {
            "2.1 Срок — 5 рабочих дней, до 15.02.2027."
        }
        .into(),
        section: "Заказчик".into(),
        rows: vec![vec!["Заголовок".into(); 4], vec!["Данные".into(); 4]],
        detail_title: "Оплата по договору".into(),
        detail: if other {
            "3.2 Сумма — 98 200 ₽."
        } else {
            "3.2 Сумма — 96 200 ₽."
        }
        .into(),
        footnote: "До выставления счёта".into(),
    };
    let mut parts = word::open(&compose_word(&brief, None).unwrap()).unwrap();
    let body = String::from_utf8(parts[word::MAIN].clone()).unwrap();
    let tag = r#"<w:t xml:space="preserve">2.1"#;
    let body = body.replacen(tag, &format!("{style}{tag}"), 1);
    parts.insert(word::MAIN.into(), body.into_bytes());
    office_package::write(&parts).unwrap()
}
const STRONG: &str = r#"<w:rPr><w:b/><w:i/><w:sz w:val="24"/></w:rPr>"#;

#[test]
fn compare_terms_amounts_dates_and_styles_independently() {
    let (a, b) = (edition(false, ""), edition(true, STRONG));
    let pair = Pair::read(&a, &b, Kind::Word).unwrap();
    let diff = pair.review();
    assert_eq!(diff.items.len(), 3);
    assert!(!diff.retained);
    let Detail::Text {
        numbers: Some(numbers),
        dates: Some(dates),
        ..
    } = &diff.items[0].detail
    else {
        panic!()
    };
    assert_eq!(
        (&numbers.before, &numbers.after),
        (&vec!["5".to_string()], &vec!["10".to_string()])
    );
    assert_eq!(dates.after, ["18.02.2027"]);
    let Detail::Style { after, .. } = &diff.items[1].detail else {
        panic!()
    };
    assert_eq!(after.bold, Some(true));
    assert_eq!(after.half_points, Some(24));
    let Detail::Text {
        numbers: Some(sum), ..
    } = &diff.items[2].detail
    else {
        panic!()
    };
    assert_eq!(sum.after, ["98 200"]);
    let only_term = pair.copy(&[0]).unwrap();
    let ready = word::open(&only_term).unwrap();
    let mut expected = word::open(&a).unwrap();
    let body = String::from_utf8(expected.remove(word::MAIN).unwrap())
        .unwrap()
        .replace("5 рабочих дней, до 15.02", "10 календарных дней, до 18.02");
    assert!(body.contains("96 200 ₽") && !body.contains(STRONG));
    expected.insert(word::MAIN.into(), body.into_bytes());
    assert_eq!(ready, expected);
    let with_style = word::open(&pair.copy(&[1, 0]).unwrap()).unwrap();
    let body = std::str::from_utf8(&with_style[word::MAIN]).unwrap();
    assert!(
        body.contains(STRONG) && body.contains("10 календарных дней") && body.contains("96 200 ₽")
    );
    for invalid in [&[][..], &[3], &[1, 1]] {
        assert_eq!(pair.copy(invalid), Err(Error::Choice));
    }
}

#[test]
fn unknown_formatting_and_other_parts_are_never_imported_from_a_donor() {
    let a = edition(false, "");
    let b = edition(true, r#"<w:rPr><w:b/><w:lang w:val="de"/></w:rPr>"#);
    let mut parts = word::open(&b).unwrap();
    parts.insert(
        "word/comments.xml".into(),
        b"<w:comments>private</w:comments>".to_vec(),
    );
    let donor = office_package::write(&parts).unwrap();
    let pair = Pair::read(&a, &donor, Kind::Word).unwrap();
    assert!(pair.review().retained);
    assert_eq!(pair.review().items.len(), 2);
    let out = word::open(&pair.copy(&[0, 1]).unwrap()).unwrap();
    assert_eq!(
        out["word/comments.xml"],
        word::open(&a).unwrap()["word/comments.xml"]
    );
    assert!(!String::from_utf8_lossy(&out[word::MAIN]).contains("w:lang"));
    assert!(Pair::read(&a, &edition(true, "<w:rPr><w:vanish/></w:rPr>"), Kind::Word).is_err());
    assert!(Pair::read(&a, &edition(true, "<w:rPr><w:ins/></w:rPr>"), Kind::Word).is_err());
}

#[test]
fn preserve_bom_and_source_endings_and_reject_ambiguous_alignment() {
    let a = "\u{feff}2.1 В срок\r\n3.2 Я & ты\r\nЗаметка\r\nЗаметка\r\n".as_bytes();
    let b = "2.1 В срок\n3.2 Я < ты\nЗаметка\nДругая заметка".as_bytes();
    let pair = Pair::read(a, b, Kind::Text).unwrap();
    assert_eq!(pair.review().items[1].index, 4);
    assert_eq!(
        pair.copy(&[1]).unwrap(),
        "\u{feff}2.1 В срок\r\n3.2 Я & ты\r\nЗаметка\r\nДругая заметка\r\n".as_bytes()
    );
    assert_eq!(
        pair.copy(&[0]).unwrap(),
        "\u{feff}2.1 В срок\r\n3.2 Я < ты\r\nЗаметка\r\nЗаметка\r\n".as_bytes()
    );
    for mismatch in [
        "2.1 В срок",
        "3.2 Я < ты\n2.1 В срок\nЗаметка\nЗаметка",
        "3.2\n\u{202e}\n2.1\nДругая",
    ] {
        assert!(Pair::read(a, mismatch.as_bytes(), Kind::Text).is_err())
    }
    let lines = "Срок\n".repeat(129);
    assert!(Pair::read(
        lines.as_bytes(),
        lines.replace("Срок", "Итог").as_bytes(),
        Kind::Text
    )
    .is_err());
}

#[test]
#[ignore = "independent python-docx and ZIP readback in a private scratch directory"]
fn export_agreement() {
    let dir = std::path::PathBuf::from(std::env::var_os("MIKA_TEST_AGREEMENT").unwrap());
    let (a, b) = (edition(false, ""), edition(true, STRONG));
    let pair = Pair::read(&a, &b, Kind::Word).unwrap();
    for (name, data) in [
        ("mine", a),
        ("other", b),
        ("term", pair.copy(&[0]).unwrap()),
        ("styled", pair.copy(&[0, 1]).unwrap()),
    ] {
        use std::io::Write;
        std::fs::File::create_new(dir.join(format!("{name}.docx")))
            .unwrap()
            .write_all(&data)
            .unwrap();
    }
}

#[test]
fn an_exact_sentence_moved_to_another_changed_line_is_not_a_replacement() {
    let first = b"Terms\nFirst paragraph\nSecond paragraph\n";
    for other in [
        &b"Terms\nSecond paragraph\nFirst paragraph\n"[..],
        b"Terms\nAdded paragraph\nFirst paragraph\n",
    ] {
        assert!(matches!(
            Pair::read(first, other, Kind::Text),
            Err(Error::Order)
        ));
    }
}

#[test]
fn format_changes_are_bounded_canonical_and_reversible() {
    let b = edition(true, "");
    for property in [
        r#"<w:rPr><w:b w:val="0"/><w:i/><w:sz w:val="19"/><w:u w:val="single"/></w:rPr>"#,
        r#"<w:rPr><w:u w:val="none"/></w:rPr>"#,
    ] {
        let a = edition(true, property);
        let pair = Pair::read(&a, &b, Kind::Word).unwrap();
        assert_eq!(pair.review().items.len(), 1);
        assert_eq!(
            word::open(&pair.copy(&[0]).unwrap()).unwrap(),
            word::open(&b).unwrap()
        );
        let back = Pair::read(&b, &a, Kind::Word).unwrap();
        assert_eq!(
            word::open(&back.copy(&[0]).unwrap()).unwrap(),
            word::open(&a).unwrap()
        );
    }
    for property in [
        r#"<w:rPr><w:b/><w:b/></w:rPr>"#,
        r#"<w:rPr><w:sz w:val="1"/></w:rPr>"#,
        r#"<w:rPr><w:i data="x"/></w:rPr>"#,
        r#"<w:rPr><w:color w:val="FFFFFF"/></w:rPr>"#,
    ] {
        let a = edition(true, property);
        let pair = Pair::read(&b, &a, Kind::Word).unwrap();
        assert!(pair.review().items.is_empty() && pair.review().retained);
        assert!(pair.copy(&[0]).is_err());
    }
}
