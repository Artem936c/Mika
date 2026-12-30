use super::*;
use mika_core::{
    document_scope::{DocumentPick, DocumentRole, DocumentSource},
    work_order::{Goal, OrderContext, Scope, WorkOrders},
    EventBus,
};
use std::fs;

fn task() -> OrderContext {
    let orders = WorkOrders::new(EventBus::new(32));
    let id = orders.begin(Goal::new("Сравни выбранные книги"), Scope::default());
    OrderContext {
        stamp: orders.stamp(id).unwrap(),
        orders,
    }
}

fn choose(ctx: &OrderContext, source: DocumentSource) -> DocumentScope {
    DocumentScope::select(
        ctx.clone(),
        vec![DocumentPick {
            source,
            role: DocumentRole::Source,
        }],
    )
    .unwrap()
}

fn workbook() -> Vec<u8> {
    crate::docs::tests::zip_of(&[
        (
            "xl/workbook.xml",
            r#"<workbook><sheets>
         <sheet name="Итоги" r:id="a"/>
         <sheet name="SECRET_TAB" state="veryHidden" r:id="b"/>
         <sheet name="Пропуск" r:id="c"/>
        </sheets></workbook>"#,
        ),
        (
            "xl/_rels/workbook.xml.rels",
            r#"<Relationships>
          <Relationship Id="a" Target="worksheets/a.xml"/>
          <Relationship Id="b" Target="worksheets/b.xml"/>
          <Relationship Id="c" Target="worksheets/missing.xml"/>
        </Relationships>"#,
        ),
        (
            "xl/worksheets/a.xml",
            r#"<worksheet><sheetFormatPr defaultRowHeight="12" zeroHeight="1"/><cols><col min="2" max="2" hidden="1"/></cols><sheetData>
          <row r="3" hidden="0"><c r="A3" t="inlineStr"><is><t>Сумма</t></is></c>
          <c r="B3" t="str"><v>SECRET_COLUMN</v></c><c r="C3"><v>96200</v></c></row>
          <row r="4" hidden="true"><c r="A4" t="str"><v>SECRET_ROW</v></c></row>
          <row r="5" hidden="0"><c r="C5"><f>[1]External!A1</f><v>SECRET_LINK</v></c></row>
          <row r="6"><c r="D6" t="str"><v>SECRET_DEFAULT</v></c></row>
         </sheetData></worksheet>"#,
        ),
        (
            "xl/worksheets/b.xml",
            r#"<worksheet><sheetData><row><c r="A1" t="str"><v>SECRET_SHEET</v></c></row></sheetData></worksheet>"#,
        ),
    ])
}

#[test]
fn document_scope_reports_skips_and_rejects_stale_index() {
    let d = tempfile::tempdir().unwrap();
    let selected = d.path().join("Проект");
    let elsewhere = d.path().join("Личное");
    fs::create_dir_all(&selected).unwrap();
    fs::create_dir_all(&elsewhere).unwrap();
    let file = selected.join("Итоги.xlsx");
    let outside = elsewhere.join("Итоги.xlsx");
    fs::write(&file, workbook()).unwrap();
    fs::write(&outside, b"SECRET_OTHER").unwrap();
    let ctx = task();
    let scope = choose(&ctx, DocumentSource::Folder(selected.clone()));
    let limits = Limits::default();
    let denied = probe_document(&scope, &outside, limits);
    assert_eq!(denied.coverage.skips, vec![Skip::NotSelected]);
    assert!(denied.coverage.bytes.is_none() && denied.coverage.version.is_none());
    let report = probe_document(&scope, &file, limits);
    assert!(report.coverage.partial());
    assert!(report.coverage.skips.contains(&Skip::Hidden));
    assert!(report.coverage.skips.contains(&Skip::MissingPart));
    let safe = report.checked_text(&scope).unwrap();
    assert!(safe.contains("96200"), "{safe}");
    let matches = report.find(&scope, "96200").unwrap();
    assert_eq!(matches[0].locator, "Итоги!C3");
    let (pages, _) = read_selected(&file).unwrap();
    assert!(!pages[0].1.contains("SECRET_"), "{pages:?}");
    assert!(pages[0].1.contains("Итоги!C3\t96200"), "{pages:?}");
    assert!(!safe.contains("SECRET_"));
    let public = serde_json::to_string(&report.coverage).unwrap();
    assert!(!public.contains("SECRET_") && !public.contains("96200"));
    let huge = selected.join("Отчёт.pdf");
    fs::write(&huge, b"%PDF test").unwrap();
    let big = probe_document(&scope, &huge, Limits { bytes: 4, ..limits });
    assert!(big.coverage.skips.contains(&Skip::ByteLimit));
    assert!(big.checked_text(&scope).is_err());

    // Replacement of identical length: a size or date check alone is unsafe.
    fs::write(&file, vec![0; fs::metadata(&file).unwrap().len() as usize]).unwrap();
    assert_eq!(report.checked_text(&scope), Err(Skip::Changed));
    let broken = probe_document(&scope, &file, limits);
    assert!(broken.coverage.skips.contains(&Skip::Unreadable));
    assert!(broken.checked_text(&scope).is_err());
    fs::write(&file, workbook()).unwrap();
    let current = probe_document(&scope, &file, limits);
    assert!(current.checked_text(&scope).is_ok());
    let new = choose(&task(), DocumentSource::File(file.clone()));
    assert_eq!(current.checked_text(&new), Err(Skip::Revoked));
    scope.revoke();
    assert_eq!(current.checked_text(&scope), Err(Skip::Revoked));
    assert_eq!(
        probe_document(&scope, &file, limits).coverage.skips,
        vec![Skip::Revoked]
    );
}

#[test]
fn attachment_and_search_share_a_visible_content_reader() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Отчёт.xlsx");
    fs::write(&path, workbook()).unwrap();
    let root = dir.path().join("attached");
    let kept = crate::attach::from_path(&path, &root, "main").unwrap();
    let body = fs::read_to_string(root.join(&kept.attachment.path)).unwrap();
    assert!(body.contains("96200") && body.contains("Прочитано частично"));
    assert!(!body.contains("SECRET_"));
    assert!(kept.cut);
    let pages = crate::docs::extract(&path).unwrap();
    assert!(!pages.iter().any(|(_, t)| t.contains("SECRET_")));
    let supported = mika_core::document_scope::attachment_filter();
    for ext in ["xlsx", "pptx", "md", "csv", "txt", "pdf", "docx", "jpg"] {
        assert!(supported.contains(&format!("*.{ext}")));
    }
}

#[test]
fn explicit_file_does_not_grant_its_parent_or_symlink() {
    let dir = tempfile::tempdir().unwrap();
    let selected = dir.path().join("one.md");
    let other = dir.path().join("other.md");
    fs::write(&selected, "задача\nрезультат и срок").unwrap();
    fs::write(&other, "SECRET").unwrap();
    let ctx = task();
    let scope = choose(&ctx, DocumentSource::File(selected.clone()));
    let r = probe_document(&scope, &selected, Limits::default());
    assert_eq!(r.find(&scope, "срок").unwrap()[0].locator, "строка 2");
    for file in [other.clone(), dir.path().join("d/../one.md")] {
        let denied = probe_document(&scope, &file, Limits::default());
        assert_eq!(denied.coverage.skips, vec![Skip::NotSelected]);
    }
    #[cfg(unix)]
    {
        std::fs::remove_file(&selected).unwrap();
        std::os::unix::fs::symlink(&other, &selected).unwrap();
        let denied = probe_document(&scope, &selected, Limits::default());
        assert_eq!(denied.coverage.skips, vec![Skip::LinkedPath]);
        assert!(r.checked_text(&scope).is_err());
    }
    ctx.orders.stop_control();
    assert_eq!(r.checked_text(&scope), Err(Skip::Revoked));
}

#[tokio::test]
async fn a_preexisting_index_is_not_a_folder_grant_and_cannot_return_stale_text() {
    use crate::docs::{DocIndex, DocsSearchTool};
    use mika_core::{storage::Db, tools::Tool};
    use serde_json::json;
    use std::{path::PathBuf, sync::Arc};
    use tokio_util::sync::CancellationToken;
    let d = tempfile::tempdir().unwrap();
    let left = d.path().join("А");
    let right = d.path().join("Б");
    for root in [&left, &right] {
        fs::create_dir(root).unwrap();
    }
    let path = left.join("Итоги.txt");
    fs::write(&path, "Релиз SECRET_OLD больше не актуален").unwrap();
    fs::write(
        right.join("Итоги.txt"),
        "Релиз SECRET_OTHER не для этого поручения",
    )
    .unwrap();
    let active = Arc::new(parking_lot::Mutex::new(vec![left.clone(), right.clone()]));
    let read = active.clone();
    let index = DocIndex::new(Arc::new(Db::open_in_memory().unwrap()), None)
        .with_folders(move || read.lock().clone());
    index
        .run(&[left.clone(), right.clone()], &CancellationToken::new())
        .await
        .unwrap();
    let tool = DocsSearchTool(index);
    let args = json!({"query":"Релиз","folder":1});
    let a = tool.assess(&args).unwrap();
    assert!(a.ephemeral);
    assert!(!serde_json::to_string(&a).unwrap().contains("Итоги.txt"));
    let ctx = task();
    let run = || ctx.during(crate::testing::run(&tool, args.clone()));
    assert!(
        run().await.is_err(),
        "an indexed file has no automatic task authority"
    );
    assert!(ctx.allow_document_folder(PathBuf::from(&left)));
    fs::write(&path, b"\x00\x00\x01").unwrap();
    let broken = run().await.unwrap();
    assert!(!broken.text.contains("SECRET_"));
    assert!(
        broken.text.contains("не удалось прочитать"),
        "{}",
        broken.text
    );
    fs::write(&path, "Релиз Принято 96200").unwrap();
    let (live, proofs) = mika_core::document_scope::collect_proofs(run()).await;
    let body = live.unwrap().text;
    assert!(
        body.contains("96200") && body.contains("строка 1") && !body.contains("SECRET_"),
        "{body}"
    );
    assert_eq!(proofs.len(), 1);
    assert!(proofs[0].current());
    active.lock().remove(0);
    assert!(!proofs[0].current());
    assert!(
        run().await.is_err(),
        "a changed folder order cannot rebind a grant"
    );
    active.lock().insert(0, left.clone());
    assert!(
        !proofs[0].current(),
        "restoring the old selection must not reactivate a revoked grant"
    );
    assert!(ctx.document_folder(&left).is_none());
    assert!(ctx.allow_document_folder(left));
    let (_, proofs) = mika_core::document_scope::collect_proofs(run()).await;
    assert!(proofs[0].current());
    fs::write(&path, "замена").unwrap();
    assert!(!proofs[0].current());
    ctx.orders.stop_control();
    assert!(run().await.is_err());
}

#[test]
fn inherited_hidden_styles_and_hidden_formatted_cells_stay_out() {
    use crate::docs::tests::zip_of;
    let tmp = tempfile::tempdir().unwrap();
    let scope = choose(&task(), DocumentSource::Folder(tmp.path().to_owned()));
    let word = tmp.path().join("Act.docx");
    fs::write(&word,zip_of(&[
        ("word/document.xml",r#"<w:document><w:body><w:p><w:r><w:t>Открытый текст</w:t></w:r><w:r><w:rPr><w:rStyle w:val="D"/></w:rPr><w:t>SECRET_INHERITED</w:t></w:r><w:del><w:r><w:t>SECRET_DELETE</w:t></w:r></w:del></w:p><w:p><w:pPr><w:pStyle w:val="H"/></w:pPr><w:r><w:t>SECRET_PARAGRAPH</w:t></w:r></w:p></w:body></w:document>"#),
        ("word/styles.xml",r#"<w:styles><w:style w:styleId="D"><w:basedOn w:val="H"/></w:style><w:style w:styleId="H"><w:rPr><w:vanish/></w:rPr></w:style></w:styles>"#),
        ("word/_rels/document.xml.rels",r#"<Relationships><Relationship Id="e" TargetMode="External" Target="https://test.invalid/"/></Relationships>"#),
    ])).unwrap();
    let r = probe_document(&scope, &word, Limits::default());
    let text = r.checked_text(&scope).unwrap();
    assert!(
        text.contains("Открытый текст") && !text.contains("SECRET_"),
        "{text}"
    );
    assert!(r.coverage.skips.contains(&Skip::External));
    assert!(r.coverage.skips.contains(&Skip::Hidden));
    let x = tmp.path().join("Book.xlsx");
    fs::write(&x,zip_of(&[
        ("xl/workbook.xml",r#"<workbook><sheets><sheet name="Visible" r:id="a"/></sheets></workbook>"#),
        ("xl/_rels/workbook.xml.rels",r#"<Relationships><Relationship Id="a" Target="worksheets/a.xml"/></Relationships>"#),
        ("xl/styles.xml",r#"<styleSheet><numFmts><numFmt numFmtId="170" formatCode=";;;"/></numFmts><cellXfs><xf numFmtId="0"/><xf numFmtId="170"/></cellXfs></styleSheet>"#),
        ("xl/worksheets/a.xml",r#"<worksheet><sheetData><row r="1"><c r="A1" s="1" t="str"><v>SECRET_HIDDEN</v></c><c r="B1"><v>120</v></c></row></sheetData></worksheet>"#)
    ])).unwrap();
    let r = probe_document(&scope, &x, Limits::default());
    let text = r.checked_text(&scope).unwrap();
    assert!(text.contains("120") && !text.contains("SECRET_"), "{text}");
    assert!(r.coverage.skips.contains(&Skip::Hidden));
}

#[test]
fn presentation_order_hidden_groups_and_external_slides_are_respected() {
    let data = crate::docs::tests::zip_of(&[
        (
            "ppt/presentation.xml",
            r#"<p:presentation><p:sldIdLst><p:sldId id="100" r:id="b"/><p:sldId id="101" r:id="a"/><p:sldId id="102" r:id="c"/></p:sldIdLst></p:presentation>"#,
        ),
        (
            "ppt/_rels/presentation.xml.rels",
            r#"<Relationships><Relationship Id="a" Target="slides/slide1.xml"/><Relationship Id="b" Target="slides/slide2.xml"/><Relationship Id="c" TargetMode="External" Target="https://test.invalid/"/></Relationships>"#,
        ),
        (
            "ppt/slides/slide1.xml",
            r#"<p:sld show="0"><p:cSld><a:p><a:r><a:t>SECRET_HIDDEN_SLIDE</a:t></a:r></a:p></p:cSld></p:sld>"#,
        ),
        (
            "ppt/slides/slide2.xml",
            r#"<p:sld><p:cSld><p:spTree><p:sp><a:p><a:r><a:t>Отчёт 22</a:t></a:r></a:p></p:sp><p:grpSp><p:nvGrpSpPr><p:cNvPr hidden="1"/></p:nvGrpSpPr><p:sp><a:p><a:r><a:t>SECRET_GROUP</a:t></a:r></a:p></p:sp></p:grpSp></p:spTree></p:cSld></p:sld>"#,
        ),
        (
            "ppt/notesSlides/notesSlide2.xml",
            "<a:p><a:t>SECRET_NOTE</a:t></a:p>",
        ),
    ]);
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("Пример.pptx");
    fs::write(&file, &data).unwrap();
    let scope = choose(&task(), DocumentSource::File(file.clone()));
    let r = probe_document(&scope, &file, Limits::default());
    assert_eq!(r.find(&scope, "Отчёт").unwrap()[0].locator, "слайд 1");
    assert!(r.coverage.skips.contains(&Skip::External) && r.coverage.skips.contains(&Skip::Hidden));
    assert_eq!(r.coverage.parts.len(), 3);
    assert!(!r.checked_text(&scope).unwrap().contains("SECRET_"));
    let limited = probe_document(
        &scope,
        &file,
        Limits {
            pages: 1,
            ..Limits::default()
        },
    );
    assert!(limited.coverage.skips.contains(&Skip::PageLimit));
}

#[test]
fn invalid_archives_locked_office_files_and_multiple_links_have_no_text() {
    use crate::docs::tests::zip_of;
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("Agreement.docx");
    let scope = choose(&task(), DocumentSource::File(file.clone()));
    let document = (
        "word/document.xml",
        "<w:document><w:body><w:p><w:r><w:t>Demo</w:t></w:r></w:p></w:body></w:document>",
    );
    let mut broken = zip_of(&[document]);
    let offset = broken.windows(4).position(|w| w == b"Demo").unwrap();
    broken[offset] = b'B';
    for (data, why) in [
        (
            zip_of(&[
                document,
                (
                    "word/settings.xml",
                    "<w:settings><w:documentProtection/></w:settings>",
                ),
            ]),
            Skip::Protected,
        ),
        (
            zip_of(&[document, ("word/vbaProject.bin", "nothing")]),
            Skip::NeedsImport,
        ),
        (vec![0xd0, 0xcf, 0x11, 0xe0], Skip::Protected),
        (broken, Skip::Unreadable),
        (zip_of(&[document, document]), Skip::Unreadable),
    ] {
        fs::write(&file, &data).unwrap();
        let r = probe_document(&scope, &file, Limits::default());
        assert_eq!(r.checked_text(&scope), Err(why));
    }
    fs::write(&file, zip_of(&[document])).unwrap();
    fs::hard_link(&file, tmp.path().join("second.docx")).unwrap();
    assert_eq!(
        probe_document(&scope, &file, Limits::default()).checked_text(&scope),
        Err(Skip::LinkedPath)
    );
}

#[test]
fn multipage_scans_are_selected_as_documents_without_losing_frames_to_vision() {
    for name in ["Scan.TIF", "receipt.tiff"] {
        assert_eq!(Format::of(Path::new(name)), Format::Image);
        assert!(!mika_core::attach::is_image_name(name));
    }
    let filter = mika_core::document_scope::attachment_filter();
    assert!(filter.split(';').any(|x| x == "*.tiff"));
    assert!(filter.split(';').any(|x| x == "*.tif"));
}
