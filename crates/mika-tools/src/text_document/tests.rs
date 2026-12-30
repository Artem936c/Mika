use super::*;
const NOTES:&str="# Сводка\r\n## Результат\r\nПервый абзац.\r\n\r\n[Ссылка](../help.md)\r\n\r\n~~~js\r\n## Результат\r\nстрока();\r\n~~~\r\n\r\n## Результат\r\nВторой абзац.\r\nПодробности.\r\n\r\n    пример кода\r\n";
#[test]
fn only_one_identical_heading_is_edited_preserving_links_fences_and_original_bytes() {
    let data = NOTES.as_bytes();
    let p = preview_text(data, Charset::Utf8, true).unwrap();
    assert_eq!(p.passages.len(), 2);
    assert_eq!(p.passages[0].heading, p.passages[1].heading);
    assert_eq!(p.passages[1].start, 13);
    assert_eq!(p.passages[1].end, 14);
    let checked = p.patch(13, "Новый текст.\nПродолжение.").unwrap();
    let expected = NOTES.replace(
        "Второй абзац.\r\nПодробности.",
        "Новый текст.\r\nПродолжение.",
    );
    assert_eq!(checked, expected.as_bytes());
    for n in [1, 2, 5, 7, 8, 9, 10, 12, 16] {
        assert!(p.patch(n, "Новый текст").is_err(), "{n}");
    }
    assert!(p.patch(13, "# injected").is_err());
    assert!(p.patch(13, "![](https://example.test/image)").is_err());
    assert!(p.patch(13, "```\nrm nothing").is_err());
    assert!(p.patch(13, "").is_err());
}
#[test]
fn windows_1251_and_utf8_bom_roundtrip_with_no_lossy_replacement() {
    for c in [Charset::Windows1251, Charset::Utf8, Charset::Utf16Le] {
        let s = "Линия один\r\nЛиния два\r\n";
        let before = encode(s, c, c != Charset::Windows1251).unwrap();
        let v = preview_text(&before, c, false).unwrap();
        assert_eq!(
            v.patch(2, "Строка").unwrap(),
            encode("Линия один\r\nСтрока\r\n", c, c != Charset::Windows1251).unwrap()
        );
        if c == Charset::Windows1251 {
            assert!(v.patch(2, "🔬").is_err())
        }
    }
    assert!(preview_text(b"\0\0bad", Charset::Utf8, false).is_err());
}

#[test]
fn markdown_only_edits_complete_plain_top_level_paragraphs() {
    let src = "Title\n====\n\nText *with styles*.\n\n> Quoted\n> ~~~\n> let x;\n> ~~~\n\n<a>\nSecret\n</a>\n\n- alpha\n  beta\n\nA [linked\nlabel][some]\n\n[some]: other.md\n\nChoose me!\n";
    let p = preview_text(src.as_bytes(), Charset::Utf8, true).unwrap();
    let choices = p
        .passages
        .iter()
        .map(|v| v.sample.as_str())
        .collect::<Vec<_>>();
    assert_eq!(choices, ["Choose me!"]);
    let i = p.passages[0].start;
    assert!(p.patch(i, "Now *styled*.").is_err());
    assert!(p.patch(i, "2) Item").is_err());
    assert!(p.patch(i, "  \tcode").is_err());
    assert_eq!(
        p.patch(i, "Hello!").unwrap(),
        src.replace("Choose me!", "Hello!").as_bytes()
    );
}
