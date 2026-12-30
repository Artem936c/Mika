use super::*;
use crate::document_probe::Limits;
use mika_core::{
    document_scope::{DocumentPick, DocumentScope},
    work_order::{Goal, OrderContext, Scope, WorkOrders},
    EventBus,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn selected(paths: &[PathBuf]) -> Sources {
    let orders = WorkOrders::new(EventBus::new(16));
    let id = orders.begin(Goal::new("Сверка"), Scope::default());
    let task = OrderContext {
        stamp: orders.stamp(id).unwrap(),
        orders,
    };
    let picks = paths.iter().cloned().map(DocumentPick::file).collect();
    Sources::open(
        DocumentScope::select(task, picks).unwrap(),
        Limits::default(),
    )
    .unwrap()
}
fn inputs(base: &Path, replaced: bool) -> Vec<PathBuf> {
    ["Образец", "Юг", "Центр", "Север"]
        .iter()
        .map(|n| {
            base.join(if replaced && *n == "Центр" {
                "02_Замена"
            } else {
                "01_Вход"
            })
            .join(format!("{n}.xlsx"))
        })
        .collect()
}
fn march() -> Period {
    Period::parse("2026-03").unwrap()
}

#[test]
#[ignore = "MIKA_TEST_EXAMPLES, four input files only"]
fn march_stops_at_b4_before_replacement() {
    let base = PathBuf::from(std::env::var_os("MIKA_TEST_EXAMPLES").unwrap());
    let sources = selected(&inputs(&base, false));
    let review = assess(&sources, 0, march()).unwrap();
    assert_eq!(
        review.issues,
        vec![Issue {
            file: 2,
            at: "Данные!B4".into(),
            reason: Mismatch::Period
        }]
    );
    assert_eq!(
        review.rows.iter().find(|r| r.file == 2).unwrap().date,
        "21.02.2026"
    );
    assert!(review.totals.is_none());
    assert!(Report::build(&sources, 0, march()).is_err());
    println!(
        "blocked on {} at {}",
        review.rows.iter().find(|r| r.file == 2).unwrap().date,
        review.issues[0].at
    );
}

#[test]
#[ignore = "MIKA_TEST_EXAMPLES, separate replacement"]
fn march_workbook_on_chosen_examples() {
    let base = PathBuf::from(std::env::var_os("MIKA_TEST_EXAMPLES").unwrap());
    let files = inputs(&base, true);
    let originals: Vec<_> = files.iter().map(|file| fs::read(file).unwrap()).collect();
    let sources = selected(&files);
    let report = Report::build(&sources, 0, march()).unwrap();
    let bytes = report.xlsx(&sources).unwrap();
    let check = report.verify_xlsx(&sources, &bytes).unwrap();
    assert_eq!(check.kopecks, 29_740_000);
    assert_eq!(check.delta, 3_220_000);
    assert_eq!(check.sum.sources().len(), 3);
    assert_eq!(
        sources.reveal(&check.sum.sources()[1]).unwrap().text,
        "96200"
    );
    fs::write(base.join("actual.xlsx"), bytes).unwrap();
    for (file, before) in files.iter().zip(originals) {
        assert_eq!(before, fs::read(file).unwrap())
    }
}
#[test]
fn dates_and_money_use_the_declared_grain() {
    for (s, v) in [
        ("0", 0),
        ("-2.01", -201),
        ("24.9", 2490),
        ("300.1200", 30012),
    ] {
        assert_eq!(money(s), Some(v))
    }
    for s in [
        "1.009",
        "-",
        "12.",
        "2e10",
        "3,25",
        "0.1005",
        "",
        "100000000000000",
        "NaN",
    ] {
        assert_eq!(money(s), None)
    }
    assert_eq!(day("46102").unwrap().to_string(), "2026-03-21");
    for s in [
        "60",
        "0",
        "21/03/2026",
        "31.02.2026",
        "46102.25",
        "2026-13-14",
    ] {
        assert!(day(s).is_none())
    }
    for s in ["2026-03-21", "21.03.2026", "46102"] {
        assert_eq!(day(s).unwrap().to_string(), "2026-03-21")
    }
    for m in [
        "2026",
        "2026-3",
        "26-03",
        "2026-00",
        "2026-13",
        "сегодня",
        "????",
        "а-а",
    ] {
        assert!(Period::parse(m).is_none())
    }
}

pub(crate) fn fixture(sheet: &str, rows: &str) -> Vec<u8> {
    crate::docs::tests::zip_of(&[
        (
            "xl/workbook.xml",
            &format!(r#"<workbook><sheets><sheet name="{sheet}" r:id="s"/></sheets></workbook>"#),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            r#"<Relationships><Relationship Id="s" Target="worksheets/sheet1.xml"/></Relationships>"#,
        ),
        (
            "xl/styles.xml",
            r#"<styleSheet><cellXfs count="1"><xf numFmtId="0"/></cellXfs></styleSheet>"#,
        ),
        (
            "xl/worksheets/sheet1.xml",
            &format!(
                r#"<worksheet><sheetData>{rows}</sheetData><mergeCells count="1"><mergeCell ref="A1:D1"/></mergeCells></worksheet>"#
            ),
        ),
    ])
}
fn header(row: u8) -> String {
    format!(
        r#"<row r="{row}"><c r="A{row}" t="str"><v>Регион</v></c><c r="B{row}" t="str"><v>Дата</v></c><c r="C{row}" t="str"><v>Выручка, ₽</v></c><c r="D{row}" t="str"><v>Источник</v></c></row>"#
    )
}
fn line(row: u8, region: &str, date: &str, amount: &str) -> String {
    format!(
        r#"<row r="{row}"><c r="A{row}" t="str"><v>{region}</v></c><c r="B{row}" t="str"><v>{date}</v></c><c r="C{row}"><v>{amount}</v></c><c r="D{row}" t="str"><v>{region}.xlsx</v></c></row>"#
    )
}
pub(crate) fn sample(temp: &Path, stale: bool) -> Vec<PathBuf> {
    let title = r#"<row r="1"><c r="A1" t="str"><v>Регионы</v></c></row>"#;
    let mut paths = vec![temp.join("Книга.xlsx")];
    let mut main = title.to_string() + &header(2);
    for (i, (name, amount)) in [("Север", "128400"), ("Центр", "96200"), ("Юг", "72800")]
        .iter()
        .enumerate()
    {
        main += &line(i as u8 + 3, name, "02.02.2026", "21");
        let path = temp.join(format!("{name}.xlsx"));
        let row = if i == 1 && stale {
            line(4, name, "21.02.2026", "84900")
        } else {
            line(4, name, "21.03.2026", amount)
        };
        fs::write(
            &path,
            fixture("Данные", &(title.to_string() + &header(3) + &row)),
        )
        .unwrap();
        paths.push(path);
    }
    main += r#"<row r="6"><c r="A6" t="str"><v>Итого</v></c><c r="B6"/><c r="C6"><f>SUM(C3:C5)</f><v>63</v></c><c r="D6"/></row>"#;
    fs::write(&paths[0], fixture("Продажи", &main)).unwrap();
    paths
}
pub(crate) fn tamper(bytes: &[u8], path: &str, a: &str, b: &str) -> Vec<u8> {
    use crate::document_probe::office::archive::Archive;
    let mut zip = Archive::open(bytes).unwrap();
    let names: Vec<_> = zip.paths().map(String::from).collect();
    let mut parts = crate::office_package::Parts::new();
    for p in names {
        let body = zip.member(&p).unwrap();
        parts.insert(p, body);
    }
    let old = String::from_utf8(parts[path].clone()).unwrap();
    assert!(old.contains(a));
    parts.insert(path.into(), old.replacen(a, b, 1).into_bytes());
    crate::office_package::write(&parts).unwrap()
}

#[test]
fn stale_period_or_formula_blocks_report() {
    let dir = tempfile::tempdir().unwrap();
    let paths = sample(dir.path(), true);
    let original = fs::read(&paths[2]).unwrap();
    let first = selected(&paths);
    let bad = assess(&first, 0, march()).unwrap();
    assert_eq!(
        bad.issues,
        vec![Issue {
            file: 2,
            at: "Данные!B4".into(),
            reason: Mismatch::Period
        }]
    );
    assert!(bad.totals.is_none());
    let fix = tempfile::tempdir().unwrap();
    let mut replaced = paths.clone();
    replaced[2] = sample(fix.path(), false)[2].clone();
    let sources = selected(&replaced);
    let report = Report::build(&sources, 0, march()).unwrap();
    let bytes = report.xlsx(&sources).unwrap();
    let ok = report.verify_xlsx(&sources, &bytes).unwrap();
    assert_eq!(ok.kopecks, 29_740_000);
    assert_eq!(ok.delta, 3_220_000);
    assert_eq!(sources.reveal(&ok.sum.sources()[1]).unwrap().text, "96200");
    assert_eq!(
        report.verify_xlsx(&first, &bytes).unwrap_err(),
        Mismatch::Revision
    );
    for (from, to, error) in [
        ("SUM(C3:C5)", "SUM(C3:C4)", Mismatch::Range),
        ("SUM(C3:C5)", "OTHER(C3:C5)", Mismatch::UnknownFormula),
        ("<v>297400</v>", "<v>297040</v>", Mismatch::Cache),
        ("<f>SUM(C3:C5)</f>", "", Mismatch::Range),
        ("21.03.2026", "21.02.2026", Mismatch::Period),
        (
            "<row r=\"4\"",
            "<row r=\"4\" hidden=\"1\"",
            Mismatch::Unsafe,
        ),
        ("width=\"22\"", "width=\"23\"", Mismatch::Theme),
    ] {
        let wrong = tamper(&bytes, "xl/worksheets/sheet1.xml", from, to);
        assert_eq!(
            report.verify_xlsx(&sources, &wrong).unwrap_err(),
            error,
            "{from}"
        );
    }
    assert_eq!(fs::read(&paths[2]).unwrap(), original);
    fs::write(&replaced[2], fs::read(&paths[2]).unwrap()).unwrap();
    assert_eq!(
        report.verify_xlsx(&sources, &bytes).unwrap_err(),
        Mismatch::Revision
    );
}
