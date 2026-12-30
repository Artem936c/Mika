use super::*;
use crate::workbook::tests::sample;
use mika_core::{
    work_order::{Goal, Scope, WorkOrders},
    EventBus,
};
use std::fs;
pub(crate) fn order() -> OrderContext {
    let orders = WorkOrders::new(EventBus::new(16));
    let id = orders.begin(Goal::new("Сверка"), Scope::default());
    OrderContext {
        stamp: orders.stamp(id).unwrap(),
        orders,
    }
}
#[test]
fn replace_only_one_source_and_save_once_after_readback() {
    let temp = tempfile::tempdir().unwrap();
    let files = sample(temp.path(), true);
    let before: Vec<_> = files.iter().map(|p| fs::read(p).unwrap()).collect();
    let dir = tempfile::tempdir().unwrap();
    let replacement = sample(dir.path(), false);
    let mut desk = Desk::open(order(), files.clone()).unwrap();
    let id = desk.id();
    let failure = desk.assess(0, "2026-03").unwrap();
    assert_eq!(failure.issues[0].file, 2);
    let blocked = dir.path().join("blocked.xlsx");
    assert!(desk.save_sheet(&blocked).is_err() && !blocked.exists());
    assert!(desk.replace(2, replacement[1].clone()).is_err());
    assert_eq!(desk.id(), id);
    let old = desk.sources.scope().clone();
    let after = desk.replace(2, replacement[2].clone()).unwrap();
    assert!(!old.active() && desk.id() != id);
    assert_eq!(after.replaced[0].date, "21.02.2026");
    assert_eq!(after.replaced[0].kopecks, 8_490_000);
    assert_eq!(after.review.unwrap().totals.unwrap().kopecks, 29_740_000);
    assert_eq!(desk.cell(2, "C4").unwrap().text, "96200");
    let file = dir.path().join("Продажи.xlsx");
    assert_eq!(desk.save_sheet(&file).unwrap().name, "Продажи.xlsx");
    let bytes = fs::read(&file).unwrap();
    assert!(desk.save_sheet(&file).is_err());
    assert_eq!(fs::read(&file).unwrap(), bytes);
    for (f, b) in files.iter().zip(before) {
        assert_eq!(fs::read(f).unwrap(), b)
    }
    desk.close();
    assert!(desk.cell(2, "C4").is_err());
    assert!(desk.state().is_err());
}
#[test]
fn swapped_sources_and_revocation_never_produce_a_copy() {
    let temp = tempfile::tempdir().unwrap();
    let paths = sample(temp.path(), false);
    let ctx = order();
    let mut d = Desk::open(ctx.clone(), paths.clone()).unwrap();
    d.assess(0, "2026-03").unwrap();
    let out = temp.path().join("report.xlsx");
    let stale = tempfile::tempdir().unwrap();
    let files = sample(stale.path(), true);
    fs::copy(&files[2], &paths[2]).unwrap();
    assert!(d.replace(3, files[3].clone()).is_err());
    assert!(d.save_sheet(&out).is_err());
    assert!(!out.exists());
    let mut d = Desk::open(ctx.clone(), sample(temp.path(), false)).unwrap();
    d.assess(0, "2026-03").unwrap();
    let protected = fs::read(&paths[3]).unwrap();
    assert!(d.save_sheet(&paths[3]).is_err());
    assert_eq!(fs::read(&paths[3]).unwrap(), protected);
    ctx.orders.stop_control();
    assert!(d.save_sheet(&out).is_err() && !out.exists());
    assert!(d.search("Центр").is_err());
}

#[test]
fn one_region_changes_after_preview_without_reusing_the_old_sum() {
    let dir = tempfile::tempdir().unwrap();
    let paths = sample(dir.path(), false);
    let mut desk = Desk::open(order(), paths.clone()).unwrap();
    let review = desk.assess(0, "2026-03").unwrap();
    assert_eq!(review.totals.unwrap().kopecks, 29_740_000);
    let bytes = crate::workbook::tests::tamper(
        &fs::read(&paths[2]).unwrap(),
        "xl/worksheets/sheet1.xml",
        "96200",
        "97500",
    );
    fs::write(&paths[2], bytes).unwrap();
    assert!(desk.save_sheet(&dir.path().join("attempt.xlsx")).is_err());
    assert!(!dir.path().join("attempt.xlsx").exists());
    let current = desk.refresh().unwrap();
    let review = current.review.unwrap();
    assert!(review.totals.is_none());
    assert!(review.rows.iter().all(|r| r.file != 2));
    assert_eq!(review.issues[0].file, 2);
    assert_eq!(review.issues[0].reason, Mismatch::Revision);
    let corrected = desk.replace(2, paths[2].clone()).unwrap().review.unwrap();
    assert_eq!(corrected.totals.as_ref().unwrap().kopecks, 29_870_000);
    assert_eq!(corrected.totals.as_ref().unwrap().delta, 3_090_000);
    desk.save_sheet(&dir.path().join("final.xlsx")).unwrap();
    assert!(desk.save_sheet(&dir.path().join("again.xlsx")).is_err());
    assert!(!dir.path().join("again.xlsx").exists());
}

#[test]
fn a_preview_authorizes_exactly_one_fresh_copy_and_keeps_the_source_intact() {
    use crate::{
        csv_document::{Delimiter, Dialect, Schema},
        text_document::Charset,
    };
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("заказы.csv");
    let md = tmp.path().join("решения.md");
    let csv = "Код;Дата;Выручка\n017;01.03.2026;300\n018;02.03.2026;400\n";
    fs::write(&file, csv).unwrap();
    fs::write(&md, "# Сроки\nИюнь\n\n[сайт](../a.md)\n").unwrap();
    let mut d = Desk::open(order(), vec![file.clone(), md.clone()]).unwrap();
    let dialect = Dialect {
        delimiter: Delimiter::Semicolon,
        charset: Charset::Utf8,
    };
    let schema = Schema {
        key: Some(0),
        date: Some(1),
        amount: Some(2),
        ..Schema::default()
    };
    let sample = d.csv_sample(0, dialect).unwrap();
    assert!(sample.ticket.is_none());
    assert_eq!(sample.sheet.rows[0].raw[0], "017");
    let t = d.csv_review(0, dialect, schema).unwrap();
    assert_eq!(t.sheet.total, Some(70000));
    let first = t.ticket.unwrap();
    let edited = d.text_change(1, Charset::Utf8, 2, "Июль").unwrap();
    assert_eq!(edited.before, "Июнь");
    assert_eq!(edited.after, "Июль");
    let output = tmp.path().join("Изменения.md");
    assert!(d.save_prepared(first, &output).is_err());
    assert!(d
        .save_prepared(edited.ticket, &tmp.path().join("Изменения.txt"))
        .is_err());
    d.save_prepared(edited.ticket, &output).unwrap();
    assert_eq!(
        fs::read_to_string(&output).unwrap(),
        "# Сроки\nИюль\n\n[сайт](../a.md)\n"
    );
    assert_eq!(
        fs::read_to_string(&md).unwrap(),
        "# Сроки\nИюнь\n\n[сайт](../a.md)\n"
    );
    assert!(d
        .save_prepared(edited.ticket, &tmp.path().join("Другая.md"))
        .is_err());
    let second = d.csv_review(0, dialect, schema).unwrap().ticket.unwrap();
    let book = tmp.path().join("Итог.xlsx");
    fs::write(&file, csv.replace("400", "500")).unwrap();
    assert!(d.save_prepared(second, &book).is_err());
    assert!(!book.exists())
}

#[test]
fn notes_are_bound_to_authorized_passages_then_word_has_an_independent_edit() {
    use crate::{
        report_content::Role,
        text_document::Charset,
        word_document::{sections, WordPatch},
    };
    let tmp = tempfile::tempdir().unwrap();
    let md = tmp.path().join("по встрече.md");
    let note="# Выпуск\n\nРешили собрать проект. Срок до 21.03.2026.\n\nПредложение о статусе осталось открытым.\n\n[личное](../a)\n";
    fs::write(&md, note).unwrap();
    let mut d = Desk::open(order(), vec![md.clone()]).unwrap();
    let excerpt = |line, role| Choice { line, role };
    let mut choices = vec![excerpt(3, Role::Decision), excerpt(7, Role::Decision)];
    assert!(d.minutes(0, Charset::Utf8, "План", &choices).is_err());
    choices[1] = excerpt(5, Role::Proposal);
    let w = d.minutes(0, Charset::Utf8, "План", &choices).unwrap();
    assert_eq!(&w.outline.rows[1][3], "21.03.2026");
    assert_eq!(&w.outline.rows[2][3], "Не указан");
    let path = tmp.path().join("Итоги.docx");
    d.save_prepared(w.ticket, &path).unwrap();
    assert!(d.word_sections(0).is_err());
    let a = fs::read(&path).unwrap();
    let mut desk = Desk::open(order(), vec![path.clone()]).unwrap();
    let first = desk.word_sections(0).unwrap().remove(0);
    assert_eq!(first.text, "План");
    let patch = WordPatch {
        index: first.index,
        before: first.text,
        after: "Выпуск в марте".into(),
    };
    let changed = desk.word_change(0, &patch).unwrap();
    let new = tmp.path().join("Редакция.docx");
    desk.save_prepared(changed.ticket, &new).unwrap();
    assert_eq!(
        &sections(&fs::read(new).unwrap()).unwrap()[0].text,
        "Выпуск в марте"
    );
    let pending = desk.word_change(0, &patch).unwrap();
    fs::write(&path, b"new").unwrap();
    assert!(desk
        .save_prepared(pending.ticket, &tmp.path().join("Копия.docx"))
        .is_err());
    assert_eq!(fs::read(md).unwrap(), note.as_bytes());
    assert!(a.len() > 1000)
}

#[test]
fn a_live_result_checks_sources_template_and_published_files_again() {
    let tmp = tempfile::tempdir().unwrap();
    let inputs = sample(tmp.path(), false);
    let mut desk = Desk::open(order(), inputs.clone()).unwrap();
    assert!(desk.attest_report(None).is_err());
    let checked = desk.assess(0, "2026-03").unwrap();
    assert!(checked.totals.is_some());
    assert_eq!(desk.attest_report(None), Ok(()));
    let bundle = desk.stage_bundle(vec![]).unwrap();
    let current = Some(bundle.ticket);
    assert_eq!(desk.attest_report(None), Err(Error::Stale));
    assert_eq!(desk.attest_report(current), Ok(()));
    let saved = desk
        .commit_bundle(bundle.ticket, tmp.path(), false)
        .unwrap();
    assert_eq!(desk.attest_report(current), Ok(()));
    fs::write(tmp.path().join(saved.folder).join("Отчёт.pdf"), b"replaced").unwrap();
    assert_eq!(desk.attest_report(current), Err(Error::OutputChanged));
    desk.forget_copy();
    assert_eq!(desk.attest_report(None), Ok(()));
    fs::write(&inputs[2], b"newer").unwrap();
    assert_eq!(desk.attest_report(None), Err(Error::Changed));
    let now = desk.refresh().unwrap();
    let current = now.review.unwrap();
    assert!(current.totals.is_none());
    assert!(current
        .issues
        .iter()
        .any(|i| i.file == 2 && i.reason == Mismatch::Revision));
    desk.close();
    assert_eq!(desk.attest_report(None), Err(Error::Stopped));
}

#[cfg(not(windows))]
#[test]
fn recognized_page_review_needs_the_selected_file_and_current_task() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scan.png");
    let mut data = vec![];
    {
        let mut enc = png::Encoder::new(&mut data, 60, 40);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()
            .unwrap()
            .write_image_data(&[42; 60 * 40 * 3])
            .unwrap();
    }
    fs::write(&path, &data).unwrap();
    let ctx = order();
    let desk = Desk::open(ctx.clone(), vec![path.clone()]).unwrap();
    let state = desk.state().unwrap();
    assert_eq!(state.files[0].parts.len(), 1);
    assert_eq!(state.files[0].parts[0].skipped, Some(Skip::NoOcr));
    assert_eq!(state.files[0].parts[0].units, 0);
    assert!(desk.search("anything").unwrap().items.is_empty());
}

#[cfg(not(windows))]
#[test]
fn a_scan_preview_is_bound_to_its_pick_and_rechecks_bytes_on_every_action() {
    use crate::page_layout::Status;
    let tmp = tempfile::tempdir().unwrap();
    let image = tmp.path().join("note.png");
    let text = tmp.path().join("note.txt");
    let mut data = vec![];
    {
        let mut enc = png::Encoder::new(&mut data, 60, 40);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()
            .unwrap()
            .write_image_data(&[42; 60 * 40 * 3])
            .unwrap();
    }
    fs::write(&image, &data).unwrap();
    fs::write(&text, "ordinary").unwrap();
    let ctx = order();
    let mut d = Desk::open(ctx.clone(), vec![image.clone(), text]).unwrap();
    assert!(d.scan(ScanRequest::Read { file: 1 }).is_err());
    assert!(d.scan(ScanRequest::Read { file: 9 }).is_err());
    let ScanView::Pages(p) = d.scan(ScanRequest::Read { file: 0 }).unwrap() else {
        panic!()
    };
    assert_eq!(p.pages[0].status, Status::NoLanguage);
    assert!(p.installed.is_empty() && !p.ready);
    let preview = |review| ScanRequest::Fragment {
        review,
        page: 1,
        at: None,
    };
    let ScanView::Fragment(f) = d.scan(preview(p.review)).unwrap() else {
        panic!()
    };
    assert_eq!((f.image.width, f.image.height), (60, 40));
    assert!(d
        .scan(ScanRequest::Export {
            review: p.review,
            table: false
        })
        .is_err());
    let ScanView::Pages(p2) = d
        .scan(ScanRequest::Retry {
            review: p.review,
            page: 1,
            language: None,
            turn: 90,
        })
        .unwrap()
    else {
        panic!()
    };
    assert!(matches!(d.scan(preview(p.review)), Err(Error::Stale)));
    let ScanView::Fragment(f) = d.scan(preview(p2.review)).unwrap() else {
        panic!()
    };
    assert_eq!((f.image.width, f.image.height), (40, 60));
    fs::write(&image, vec![0; data.len()]).unwrap();
    assert!(matches!(d.scan(preview(p2.review)), Err(Error::Changed)));
    assert!(matches!(
        d.scan(ScanRequest::Read { file: 0 }),
        Err(Error::Changed)
    ));
    fs::write(&image, data).unwrap();
    ctx.orders.stop_control();
    assert!(matches!(
        d.scan(ScanRequest::Read { file: 0 }),
        Err(Error::Stopped)
    ));
}

#[test]
fn scan_requests_accept_slots_and_coordinates_only() {
    for request in [
        r#"{"op":"read","file":1,"path":"other.png"}"#,
        r#"{"op":"fragment","review":1,"page":2,"at":[1,2],"x":3}"#,
        r#"{"op":"accept","review":1,"proof":21,"value":"17","save":"ignored.pdf"}"#,
    ] {
        assert!(serde_json::from_str::<ScanRequest>(request).is_err());
    }
    assert!(matches!(
        serde_json::from_str::<ScanRequest>(r#"{"op":"fragment","review":1,"page":2,"at":[1,2]}"#),
        Ok(ScanRequest::Fragment {
            page: 2,
            at: Some([1, 2]),
            ..
        })
    ));
}

#[test]
fn scan_limit_and_protection_are_distinct_from_an_ocr_failure() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("large.tiff");
    fs::File::create(&file)
        .unwrap()
        .set_len(21 * 1024 * 1024)
        .unwrap();
    let protected = tmp.path().join("protected.pdf");
    fs::write(&protected, crate::page_layout::pdf::tests::protected()).unwrap();
    let mut desk = Desk::open(order(), vec![file, protected]).unwrap();
    assert!(matches!(
        desk.scan(ScanRequest::Read { file: 0 }),
        Err(Error::ScanLimit)
    ));
    assert!(matches!(
        desk.scan(ScanRequest::Read { file: 1 }),
        Err(Error::PdfProtected)
    ));
    assert!(desk.scan.is_none());
}

#[test]
fn pdf_page_assembly_requires_every_contributing_revision_at_save() {
    let temp = tempfile::tempdir().unwrap();
    let paths = [
        temp.path().join("front.pdf"),
        temp.path().join("appendix.pdf"),
    ];
    let originals = ["Selected front", "Selected appendix"].map(|label| {
        let data = format!("BT /F 14 Tf 44 56 Td ({label}) Tj ET");
        crate::page_layout::pdf::tests::sample(&[data.as_bytes()])
    });
    for (path, data) in paths.iter().zip(&originals) {
        fs::write(path, data).unwrap()
    }
    let mut desk = Desk::open(order(), paths.to_vec()).unwrap();
    let ticket = desk
        .prepare_inputs(vec![0, 1], "pdf", originals[0].clone())
        .unwrap();
    let destination = temp.path().join("assembled.pdf");
    fs::write(&paths[1], &originals[0]).unwrap();
    assert!(matches!(
        desk.save_prepared(ticket, &destination),
        Err(Error::Changed)
    ));
    assert!(!destination.exists());
    fs::write(&paths[1], &originals[1]).unwrap();
    assert!(matches!(
        desk.save_prepared(ticket, &paths[0]),
        Err(Error::Destination)
    ));
    desk.save_prepared(ticket, &destination).unwrap();
    assert!(desk
        .save_prepared(ticket, &temp.path().join("again.pdf"))
        .is_err());
    assert_eq!(fs::read(&paths[0]).unwrap(), originals[0]);
    assert_eq!(fs::read(&paths[1]).unwrap(), originals[1]);
}

fn test_pdf_frames(
    bytes: Vec<u8>,
    mode: pdf::Render,
    scope: DocumentScope,
) -> Result<Vec<crate::page_layout::Fragment>> {
    let pages = crate::page_layout::pdf::Pdf::open(&bytes)?.ids.len();
    assert!(scope.active());
    let count = match mode {
        pdf::Render::All => pages,
        pdf::Render::Single { page, .. } if (1..=pages).contains(&(page as usize)) => 1,
        _ => return Err(Error::PdfPage),
    };
    let frame = crate::page_layout::Raster::new(24, 24, vec![220; 24 * 24 * 3]).unwrap();
    Ok((0..count).map(|_| frame.fragment(None).unwrap()).collect())
}

#[test]
fn a_pdf_copy_checks_the_form_the_appendix_and_the_confirmed_scan_again() {
    use crate::{
        page_layout::{pdf::tests::sample, tests::approved_scan},
        pdf_pages::{tests::form, Source},
    };
    use serde_json::json;
    let temp = tempfile::tempdir().unwrap();
    let scan_path = temp.path().join("scan.pdf");
    let target = temp.path().join("form.pdf");
    let extra = temp.path().join("appendix.pdf");
    let data = sample(&[b"", b""]);
    fs::write(&scan_path, &data).unwrap();
    fs::write(&target, form()).unwrap();
    fs::write(&extra, sample(&[b"BT /F 12 Tf (Only appendix) Tj ET"])).unwrap();
    let mut desk = Desk::open(order(), vec![scan_path.clone(), target, extra.clone()]).unwrap();
    let scan = approved_scan(0);
    let id = scan.review;
    desk.scan = Some(scan);
    let run = |desk: &mut Desk, query: serde_json::Value| {
        desk.pdf_with(serde_json::from_value(query).unwrap(), test_pdf_frames)
    };
    let PdfView::Book {
        cells,
        fields,
        pictures,
        ..
    } = run(&mut desk, json!({"op":"read","file":1,"review":id})).unwrap()
    else {
        panic!()
    };
    assert_eq!((cells.len(), fields.len(), pictures.len()), (2, 5, 3));
    assert_eq!(cells[0].value, "017");
    let request = |value: &str, review: u64| {
        json!({
            "op":"preview","review":review,
            "plan":{
                "pages":[{"file":1,"page":1,"turn":0},{"file":2,"page":1,"turn":90}],
                "entries":[{"file":1,"field":0,"value":value},{"file":1,"field":1,"value":"96200"}],
                "overlays":[]
            },
            "links":[{"index":0,"overlay":false,"cell":0},{"index":1,"overlay":false,"cell":1}]
        })
    };
    assert!(matches!(
        run(&mut desk, request("17", id)),
        Err(Error::PdfValue)
    ));
    assert!(matches!(
        run(&mut desk, request("017", id + 1)),
        Err(Error::Stale)
    ));
    let PdfView::Review {
        pages,
        ticket,
        linked,
        ..
    } = run(&mut desk, request("017", id)).unwrap()
    else {
        panic!()
    };
    assert_eq!((pages.len(), linked.len()), (2, 2));
    assert_eq!(pages[1].turn, 90);
    assert!(matches!(
        run(&mut desk, json!({"op":"page","ticket":ticket,"page":2})),
        Ok(PdfView::Image(_))
    ));
    fs::write(&scan_path, sample(&[b""])).unwrap();
    let saved = temp.path().join("checked.pdf");
    assert!(matches!(
        desk.save_prepared(ticket, &saved),
        Err(Error::Changed)
    ));
    assert!(!saved.exists());
    fs::write(&scan_path, &data).unwrap();
    desk.save_prepared(ticket, &saved).unwrap();
    let reopened = Source::open(7, &fs::read(saved).unwrap()).unwrap();
    assert_eq!(
        (
            reopened.fields[0].value.as_str(),
            reopened.fields[1].value.as_str()
        ),
        ("017", "96200")
    );
    assert!(matches!(desk.prepared_pdf(ticket), Err(Error::Missing)));
    let PdfView::Review { ticket, .. } = run(&mut desk, request("017", id)).unwrap() else {
        panic!()
    };
    let dropped = desk.pdf_with(
        serde_json::from_value(request("017", id)).unwrap(),
        |_, _, _| Ok(vec![]),
    );
    assert!(matches!(dropped, Err(Error::PdfCheck)));
    assert!(matches!(desk.prepared_pdf(ticket), Err(Error::Missing)));
    fs::write(&extra, b"another revision").unwrap();
    assert!(matches!(
        run(&mut desk, request("017", id)),
        Err(Error::Changed)
    ));
    desk.close();
    assert!(matches!(
        run(&mut desk, request("017", id)),
        Err(Error::Stopped)
    ));
}

#[test]
fn pdf_requests_never_accept_paths_actions_or_arbitrary_output_bytes() {
    for s in [
        r#"{"op":"read","file":0,"path":"private.pdf"}"#,
        r#"{"op":"original","file":0,"page":1,"turn":0,"launch":true}"#,
        r#"{"op":"page","ticket":1,"page":1,"bytes":"changed"}"#,
        r#"{"op":"preview","plan":{"pages":[{"file":0,"page":1,"turn":0,"path":"x"}],"entries":[],"overlays":[]},"links":[]}"#,
        r#"{"op":"submit","file":1}"#,
    ] {
        assert!(serde_json::from_str::<PdfRequest>(s).is_err());
    }
}

mod redaction_scope {
    use super::*;
    use crate::{
        page_layout::{pdf::Pdf, Reader},
        papers::redact::Engine,
        pdf_redact::tests::{seeded, Mode, Painted, TOKEN},
    };
    use serde_json::{json, Value};

    struct Fixture(Mode);
    impl Engine for Fixture {
        fn read<T: Send + 'static>(
            &self,
            data: Vec<u8>,
            job: impl FnOnce(&dyn Reader, &Pdf) -> Result<T> + Send + 'static,
        ) -> Result<T> {
            let pdf = Pdf::open(&data)?;
            let source = if pdf.doc.catalog().unwrap().has(b"AcroForm") {
                Painted::source()
            } else {
                Painted::reopen(&data, self.0)
            };
            job(&source, &pdf)
        }
    }

    fn run(desk: &mut Desk, mode: Mode, request: Value) -> Result<RedactView> {
        desk.redact_with(serde_json::from_value(request).unwrap(), &Fixture(mode))
    }
    fn inspect(desk: &mut Desk, source: Value) -> (u64, u64) {
        let RedactView::Summary(value) =
            run(desk, Mode::Clean, json!({"op":"read","source":source})).unwrap()
        else {
            panic!()
        };
        let review = value.review;
        assert!(value.hints.iter().any(|h| h.value == TOKEN));
        let RedactView::Proposal(locations) = run(
            desk,
            Mode::Clean,
            json!({"op":"find","review":review,"remove":[TOKEN],"keep":["017","96200"]}),
        )
        .unwrap() else {
            panic!()
        };
        assert_eq!(locations.pages.len(), 1);
        (review, locations.id)
    }
    fn original(review: u64, plan: u64) -> Value {
        json!({"op":"page","page":1,"review":review,"plan":plan})
    }
    fn verify(plan: u64) -> Value {
        json!({"op":"verify","plan":plan,"extra":[]})
    }

    #[test]
    fn rejected_redactions_never_issue_a_ticket_or_revive_the_old_copy() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("source.pdf");
        let data = seeded();
        fs::write(&input, &data).unwrap();
        let mut desk = Desk::open(order(), vec![input]).unwrap();
        let prior = desk.prepare(0, "pdf", data).unwrap();
        let (review, plan) = inspect(&mut desk, json!({"kind":"file","file":0}));
        assert!(matches!(desk.prepared_pdf(prior), Err(Error::Missing)));
        assert!(matches!(
            run(&mut desk, Mode::Clean, verify(plan)),
            Err(Error::CheckFirst)
        ));
        assert!(matches!(
            run(&mut desk, Mode::Clean, original(review, plan + 1)),
            Err(Error::Stale)
        ));
        assert!(matches!(
            run(&mut desk, Mode::Clean, original(review, plan)),
            Ok(RedactView::Image(_))
        ));
        for mode in [Mode::Disabled, Mode::Error, Mode::Residual, Mode::Lost] {
            assert!(run(&mut desk, mode, verify(plan)).is_err());
            assert!(desk.pending.is_none());
        }
        desk.forget_copy();
        assert!(matches!(
            run(&mut desk, Mode::Clean, verify(plan)),
            Err(Error::Stale)
        ));
        desk.close();
        assert!(matches!(
            run(&mut desk, Mode::Clean, verify(plan)),
            Err(Error::Stopped)
        ));
    }

    #[test]
    fn a_handoff_consumes_the_draft_and_binds_the_receipt_to_a_saved_copy() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("form.pdf");
        let extra = dir.path().join("extra.pdf");
        let data = seeded();
        fs::write(&input, &data).unwrap();
        fs::write(&extra, &data).unwrap();
        let mut desk = Desk::open(order(), vec![input, extra.clone()]).unwrap();
        let draft = desk
            .prepare_inputs(vec![0, 1], "pdf", data.clone())
            .unwrap();
        let (review, plan) = inspect(&mut desk, json!({"kind":"draft","ticket":draft}));
        assert!(matches!(desk.prepared_pdf(draft), Err(Error::Missing)));
        run(&mut desk, Mode::Clean, original(review, plan)).unwrap();
        let output = run(&mut desk, Mode::Clean, verify(plan)).unwrap();
        let response = serde_json::to_string(&output).unwrap();
        assert!(!response.contains(TOKEN) && !response.contains("96200"));
        let RedactView::Checked { ticket, coverage } = output else {
            panic!()
        };
        assert!(desk.redaction.is_none());
        assert_eq!(coverage.pages, 1);
        let receipt = json!({"op":"report","ticket":ticket});
        assert!(run(&mut desk, Mode::Clean, receipt.clone()).is_err());
        let bad = dir.path().join("copy OR-CHID-947.pdf");
        assert!(matches!(
            desk.save_prepared(ticket, &bad),
            Err(Error::RedactName)
        ));
        assert!(!bad.exists());
        let good = dir.path().join("verified.pdf");
        fs::write(&extra, b"changed").unwrap();
        assert!(matches!(
            desk.save_prepared(ticket, &good),
            Err(Error::Changed)
        ));
        assert!(!good.exists());
        fs::write(&extra, &data).unwrap();
        desk.save_prepared(ticket, &good).unwrap();
        let saved = fs::read(&good).unwrap();
        assert!(!saved.windows(TOKEN.len()).any(|w| w == TOKEN.as_bytes()));
        assert!(desk.prepared_pdf(ticket).is_err());
        let RedactView::Report(report) = run(&mut desk, Mode::Clean, receipt).unwrap() else {
            panic!()
        };
        let bad = dir.path().join(format!("{TOKEN}.json"));
        assert!(matches!(
            desk.save_prepared(report, &bad),
            Err(Error::RedactName)
        ));
        let log = dir.path().join("coverage.json");
        desk.save_prepared(report, &log).unwrap();
        let contents = fs::read_to_string(log).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&contents).unwrap(),
            serde_json::to_value(coverage).unwrap()
        );
        assert!(
            !contents.contains(TOKEN)
                && !contents.contains("form.pdf")
                && !contents.contains("017")
        );
    }

    #[test]
    fn native_checks_do_not_come_from_the_webview() {
        for req in [
            json!({"op":"read","source":{"kind":"file","file":0,"path":"other.pdf"}}),
            json!({"op":"verify","plan":1,"extra":[],"skipOcr":true}),
            json!({"op":"verify","plan":1,"extra":[],"bytes":"untrusted"}),
            json!({"op":"verify","plan":1,"extra":[{"page":1,"area":[0,0,50,60],"target":0,"value":"another"}]}),
            json!({"op":"page","review":1,"page":1,"pass":true}),
            json!({"op":"publish","ticket":2}),
        ] {
            assert!(serde_json::from_value::<RedactRequest>(req).is_err())
        }
    }
}
