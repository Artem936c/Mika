use super::*;
use crate::text_document::Charset;
fn schema() -> Schema {
    Schema {
        key: Some(0),
        date: Some(1),
        amount: Some(2),
        duplicates: Duplicates::Review,
        unit: Unit::Rubles,
        rounding: Rounding::Exact,
    }
}
fn dialect() -> Dialect {
    Dialect {
        delimiter: Delimiter::Semicolon,
        charset: Charset::Utf8,
    }
}
const SOURCE:&str="Код;Дата;Сумма;Название\r\n017;12.03.2026;\"1 234,56 ₽\";\"Заказ \"\"А\"\"\r\nдве строки\"\r\n018;21.03.2026;0,24;=cmd\r\n018;21.03.2026;0,24;=cmd\r\n";
#[test]
fn typed_import_preserves_identity_and_source_lines() {
    let raw = SOURCE.as_bytes();
    let first = preview_import(raw, dialect(), schema()).unwrap();
    assert_eq!(first.rows[0].raw[0], "017");
    assert_eq!(first.rows[0].raw[3], "Заказ \"А\"\r\nдве строки");
    assert_eq!((first.rows[0].start, first.rows[0].end), (2, 3));
    assert_eq!((first.rows[1].start, first.rows[2].start), (4, 5));
    assert_eq!(first.rows[1].active, vec![3]);
    assert_eq!(first.rows[0].kopecks, Some(123456));
    assert_eq!(first.rows[2].duplicate, Some(4));
    assert!(!first.ready() && first.total.is_none());
    let mut spec = schema();
    spec.duplicates = Duplicates::DropIdentical;
    let ok = preview_import(raw, dialect(), spec).unwrap();
    assert_eq!(ok.total, Some(123480));
    assert!(ok.rows[2].excluded);
    let data = ok.xlsx().unwrap();
    ok.verify_xlsx(&data).unwrap();
    let mut zip = crate::document_probe::office::archive::Archive::open(&data).unwrap();
    let xml = String::from_utf8(zip.member("xl/worksheets/sheet1.xml").unwrap()).unwrap();
    assert!(
        xml.contains(">017</t>")
            && xml.contains(">=cmd</t>")
            && xml.contains("SUM(C2:C3)")
            && xml.contains("46102")
    );
    assert_eq!(xml.matches("<f>").count(), 1);
    assert!(xml.contains("<v>1234.56</v>"));
    let bytes = encoding_rs::WINDOWS_1251
        .encode(&SOURCE.replace('₽', "руб."))
        .0
        .into_owned();
    let russian = preview_import(
        &bytes,
        Dialect {
            charset: Charset::Windows1251,
            ..dialect()
        },
        spec,
    )
    .unwrap();
    assert_eq!(russian.total, ok.total);
    assert_eq!(russian.rows[0].raw[3], ok.rows[0].raw[3]);
}
#[test]
fn imported_money_requires_an_explicit_unit_and_rule() {
    let parse = |body: &str, spec| preview_import(body.as_bytes(), dialect(), spec).unwrap();
    let body = "Код;Дата;Выручка\n01;01.03.2026;1,005\n02;21.03.2026;-0,004\n";
    let mut s = schema();
    assert!(!parse(body, s).ready());
    s.rounding = Rounding::Nearest;
    assert_eq!(parse(body, s).total, Some(101));
    s.rounding = Rounding::Truncate;
    assert_eq!(parse(body, s).total, Some(100));
    s.unit = Unit::Thousands;
    s.rounding = Rounding::Exact;
    assert_eq!(parse(body, s).total, Some(100100));
    assert_eq!(parse(&body.replace("1,005", "1,005 ₽"), s).total, None);
    assert_eq!(parse(&body.replace("21.03", "31.02"), s).total, None);
    assert_eq!(parse(&body.replace("1,005", ""), s).total, None);
    assert_eq!(parse(&body.replace("1,005", "=100+2"), s).total, None);
    s.duplicates = Duplicates::DropIdentical;
    let conflict = body.replace("02;", "01;");
    assert!(!parse(&conflict, s).ready());
    s.duplicates = Duplicates::Keep;
    assert_eq!(parse(&conflict, s).total, Some(100100));
}
#[test]
fn ambiguous_inputs_need_a_choice_and_broken_quotes_are_never_silently_repaired() {
    let bytes = b"a,b;c\n1,2;3\n";
    assert_eq!(sniff(bytes).unwrap().options.len(), 2);
    assert!(preview_import(b"a;b\n1;\"open", dialect(), Schema::default()).is_err());
    assert!(preview_import(b"a;b\n1;2;3", dialect(), Schema::default()).is_err());
    assert!(preview_import(b"a;b\n1;2", dialect(), schema()).is_err());
    let invalid = "a;b\nv; \t@sum(x)\n";
    let p = preview_import(invalid.as_bytes(), dialect(), Schema::default()).unwrap();
    assert_eq!(p.rows[0].active, [1]);
    assert!(p.ready());
    assert_eq!(p.total, None);
}

#[test]
#[ignore = "MIKA_TEST_EXAMPLES with the optional March CSV"]
fn typed_import_on_regional_file_and_quoted_identifiers() {
    let dir = std::path::PathBuf::from(std::env::var_os("MIKA_TEST_EXAMPLES").unwrap());
    let raw = std::fs::read(dir.join("01_Вход/Март.csv")).unwrap();
    let src = preview_import(&raw, dialect(), schema()).unwrap();
    assert_eq!(src.total, Some(29_740_000));
    assert_eq!(src.rows[1].date.as_deref(), Some("2026-03-21"));
    std::fs::write(dir.join("regional.xlsx"), src.xlsx().unwrap()).unwrap();
    let identifiers = preview_import(
        SOURCE.as_bytes(),
        dialect(),
        Schema {
            duplicates: Duplicates::DropIdentical,
            ..schema()
        },
    )
    .unwrap();
    assert_eq!(identifiers.total, Some(123480));
    std::fs::write(dir.join("identifiers.xlsx"), identifiers.xlsx().unwrap()).unwrap();
}

#[test]
fn reserved_ooxml_sequences_remain_literal() {
    let raw = "Код;Значение\n001;до_x000D_после\n002;_x005F_x0041_\n";
    let table = preview_import(raw.as_bytes(), dialect(), Schema::default()).unwrap();
    let data = table.xlsx().unwrap();
    let mut zip = crate::document_probe::office::archive::Archive::open(&data).unwrap();
    let xml = String::from_utf8(zip.member("xl/worksheets/sheet1.xml").unwrap()).unwrap();
    assert!(xml.contains("до_x005F_x000D_после"));
    assert!(xml.contains("_x005F_x005F_x005F_x0041_"));
    assert!(!xml.contains("<f>"));
}
