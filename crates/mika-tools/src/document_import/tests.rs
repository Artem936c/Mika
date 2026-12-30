mod controls;
use super::*;
use crate::{document_fidelity::*, office_package};
use std::{fs, path::PathBuf};

fn data(name: &str) -> Vec<u8> {
    let base = PathBuf::from(std::env::var_os("MIKA_IMPORT_CONTROLS").unwrap());
    fs::read(base.join(name)).unwrap()
}

#[test]
fn missing_cannot_read_convert_or_issue_a_file_ticket() {
    for source in Format::ALL {
        assert_eq!(
            source.modern(),
            match source {
                Format::Doc | Format::Odt => "docx",
                Format::Xls | Format::Ods => "xlsx",
                Format::Ppt | Format::Odp => "pptx",
            }
        );
        let result = import_copy(
            Plan {
                source,
                bytes: b"inert",
                pdf: false,
            },
            &Engines::none(),
            || true,
        );
        assert!(matches!(result, Err(Error::ImportUnavailable)));
    }
    for ext in ["docm", "xlsm", "pptm"] {
        assert_eq!(Format::parse(ext), Err(Error::ImportMacro));
    }
}

#[test]
fn active_hidden_protected_and_external_sources_stop_before_conversion() {
    let create = |entry: &str| {
        let mut parts = office_package::Parts::new();
        parts.insert(
            "mimetype".into(),
            b"application/vnd.oasis.opendocument.spreadsheet".to_vec(),
        );
        parts.insert("content.xml".into(), format!(r#"<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"><office:body><office:spreadsheet><table:table table:name="Inventory">{entry}</table:table></office:spreadsheet></office:body></office:document-content>"#).into_bytes());
        office_package::write(&parts).unwrap()
    };
    for (xml,expected) in [
        ("<script:event-listener/>",Error::ImportMacro),
        ("<manifest:encryption-data/>",Error::ImportProtected),
        ("<table:table-source xlink:href='file:///not-selected'/>",Error::ImportExternal),
        ("<draw:object-ole/>",Error::ImportObject),
        ("<table:table-row table:visibility='collapse'/>",Error::ImportHidden),
        ("<table:table-row><table:table-cell office:value-type='float' office:value='4' table:formula='of:=WEBSERVICE(&quot;bad&quot;)'/></table:table-row>",Error::ImportFormula),
    ] {
        let out=import_copy(Plan{source:Format::Ods,bytes:&create(xml),pdf:false}, &Engines::local(), ||true);
        assert_eq!(out.err(),Some(expected),"{xml}");
    }
}

#[test]
#[ignore = "MIKA_IMPORT_CONTROLS with the six synthetic legacy files"]
fn six_originals_have_content_and_spreadsheet_readback_is_independent() {
    for (source, path) in [
        (Format::Doc, "note.doc"),
        (Format::Odt, "note.odt"),
        (Format::Xls, "book.xls"),
        (Format::Ods, "book.ods"),
        (Format::Ppt, "deck.ppt"),
        (Format::Odp, "deck.odp"),
    ] {
        let bytes = data(path);
        let source_document = inspect(source, &bytes).unwrap_or_else(|e| panic!("{path}: {e:?}"));
        match source_document {
            Inventory::Book(book) => {
                assert_eq!(book.sheets.len(), 2);
                let copy = import_copy(
                    Plan {
                        source,
                        bytes: &bytes,
                        pdf: false,
                    },
                    &Engines::local(),
                    || true,
                )
                .unwrap();
                let read = sheet::reopen(&copy.bytes).unwrap();
                assert_eq!(read.sheets[0].name, "Items");
                let first = &read.sheets[0].cells;
                assert_eq!(first.get(&(2, 1)), Some(&sheet::Cell::Text("017".into())));
                assert_eq!(first.get(&(2, 2)), Some(&sheet::Cell::Date(46093)));
                assert!(
                    matches!(first.get(&(4,5)),Some(sheet::Cell::Formula{value:Some(x),..}) if *x==97400.0)
                );
                assert!(copy
                    .checks
                    .iter()
                    .any(|c| c.kind == Aspect::Formulas && c.status == State::Match));
                assert_ne!(copy.summary, Summary::Checked);
                if source == Format::Ods {
                    let pdf = import_copy(
                        Plan {
                            source,
                            bytes: &bytes,
                            pdf: true,
                        },
                        &Engines::local(),
                        || true,
                    )
                    .unwrap();
                    let file = lopdf::Document::load_mem(&pdf.bytes).unwrap();
                    assert_eq!(file.get_pages().len(), 2);
                    assert!(file.extract_text(&[1]).unwrap().contains("97400"));
                }
            }
            Inventory::Pages(pages) => {
                assert!(pages.text.join(" ").contains("017"));
                assert!(pages.text.join(" ").contains("96200"));
                assert_eq!(
                    pages.pictures,
                    Some(if matches!(source, Format::Ppt | Format::Odp) {
                        2
                    } else {
                        1
                    })
                );
            }
        }
        assert_eq!(bytes, data(path));
    }
}

fn odf_fixture(source: Format, content: &str) -> Vec<u8> {
    let kind = match source {
        Format::Odt => "text",
        Format::Ods => "spreadsheet",
        Format::Odp => "presentation",
        _ => unreachable!(),
    };
    let mut pkg = office_package::Parts::new();
    pkg.insert(
        "mimetype".into(),
        format!("application/vnd.oasis.opendocument.{kind}").into_bytes(),
    );
    pkg.insert(
        "content.xml".into(),
        format!("<document-content><body><{kind}>{content}</{kind}></body></document-content>")
            .into_bytes(),
    );
    office_package::write(&pkg).unwrap()
}

#[test]
fn ordered_text_structure_and_results_expose_a_change_at_the_actual_location() {
    let original = odf_fixture(
        Format::Odt,
        "<p>before <span>017</span> after</p><table><p>96200</p></table>",
    );
    let Inventory::Pages(before) = inspect(Format::Odt, &original).unwrap() else {
        panic!()
    };
    assert_eq!(before.text, ["before 017 after", "96200"]);
    let mut parts = office_package::package(
        "word/document.xml",
        &[("word/document.xml", "wordprocessingml.document.main")],
    );
    parts.insert("word/document.xml".into(),b"<document><body><p><r><t>96200</t></r></p><p><r><t>before 017 after</t></r></p></body></document>".to_vec());
    let bytes = office_package::write(&parts).unwrap();
    let (_, after) = package::modern(Format::Doc, &bytes).unwrap();
    let checks = fidelity::structure(&before, &after);
    for (kind, status) in [
        (Aspect::Text, State::Match),
        (Aspect::Order, State::Different),
        (Aspect::Tables, State::Different),
    ] {
        assert!(
            checks.iter().any(|c| c.kind == kind && c.status == status),
            "{kind:?}"
        );
    }

    let source = odf_fixture(
        Format::Ods,
        r#"<table name="Items"><table-row>
        <table-cell value-type="float" value="2"/>
        <table-cell value-type="float" value="48100"/>
        <table-cell value-type="float" value="1" formula="of:=[.A1]*[.B1]"/>
    </table-row></table>"#,
    );
    let report = import_copy(
        Plan {
            source: Format::Ods,
            bytes: &source,
            pdf: false,
        },
        &Engines::local(),
        || true,
    )
    .unwrap();
    let check = report
        .checks
        .iter()
        .find(|c| c.kind == Aspect::Results)
        .unwrap();
    assert_eq!(
        (check.status, check.at.as_deref()),
        (State::Different, Some("Items!C1"))
    );
    assert_eq!(check.sample, Some(["1".to_owned(), "96200".to_owned()]));
    assert_eq!(report.summary, Summary::Changed);
    let cells = sheet::reopen(&report.bytes).unwrap();
    assert!(
        matches!(cells.sheets[0].cells.get(&(1,3)),Some(sheet::Cell::Formula{value:Some(v),..}) if *v==96200.0)
    );
}

#[test]
fn a_changed_font_or_active_action_cannot_pass_the_render_comparison() {
    use crate::page_layout::pdf::tests::sample;
    let bytes = sample(&[b"BT /F 12 Tf (017) Tj ET"]);
    let mut changed = lopdf::Document::load_mem(&bytes).unwrap();
    let font = changed
        .objects
        .values_mut()
        .find_map(|obj| obj.as_dict_mut().ok().filter(|dict| dict.has(b"BaseFont")))
        .unwrap();
    font.set("BaseFont", "Courier");
    let mut copy = Vec::new();
    changed.save_to(&mut copy).unwrap();
    let a = fidelity::Rendered::read(&bytes).unwrap();
    let b = fidelity::Rendered::read(&copy).unwrap();
    assert!(a.compare(&b).iter().any(|c| c.kind == Aspect::Fonts
        && c.status == State::Different
        && c.sample == Some(["Helvetica".into(), "Courier".into()])));
    changed.catalog_mut().unwrap().set("OpenAction",lopdf::dictionary!{"S"=>"URI","URI"=>lopdf::Object::string_literal("https://invalid.example")});
    let mut active = Vec::new();
    changed.save_to(&mut active).unwrap();
    assert!(fidelity::Rendered::read(&active).is_err());
}

#[test]
#[ignore = "only self-generated files in MIKA_IMPORT_CONTROLS and a local isolated office converter"]
fn import_is_a_checked_copy_without_reused_permissions_external_roundtrip() {
    let engines = Engines {
        sheet: true,
        office: Some(office::Office::synthetic().unwrap()),
    };
    let folder = PathBuf::from(std::env::var_os("MIKA_IMPORT_CONTROLS").unwrap()).join("copies");
    fs::create_dir(&folder).unwrap();
    for (source, path) in [
        (Format::Doc, "note.doc"),
        (Format::Odt, "note.odt"),
        (Format::Xls, "book.xls"),
        (Format::Ods, "book.ods"),
        (Format::Ppt, "deck.ppt"),
        (Format::Odp, "deck.odp"),
    ] {
        let bytes = data(path);
        for pdf in [false, true]
            .into_iter()
            .take(if source.odf() { 2 } else { 1 })
        {
            let report = import_copy(
                Plan {
                    source,
                    bytes: &bytes,
                    pdf,
                },
                &engines,
                || true,
            )
            .unwrap_or_else(|e| panic!("{path}, PDF={pdf}: {e:?}"));
            assert_ne!(report.summary, Summary::Checked);
            let file = format!("{path}.{}", report.extension);
            let json = serde_json::to_vec_pretty(&report).unwrap();
            fs::write(folder.join(format!("{file}.json")), json).unwrap();
            fs::write(folder.join(&file), &report.bytes).unwrap();
            if !source.book() {
                assert!(
                    report.checks.iter().any(|c| c.kind == Aspect::Pages
                        && c.before == Some(2)
                        && c.after == Some(2)),
                    "{file}: {:?}",
                    report.checks
                );
                assert!(
                    report
                        .checks
                        .iter()
                        .any(|c| c.kind == Aspect::Text && c.status == State::Match),
                    "{file}: {:?}",
                    report.checks
                );
            }
            assert_eq!(bytes, data(path))
        }
    }
}

#[test]
fn a_missing_relationship_or_passive_but_lost_content_cannot_disappear_silently() {
    for target in ["../../outside.bin", "missing.xml", "media/image1.png#other"] {
        let mut parts = office_package::package(
            "word/document.xml",
            &[("word/document.xml", "wordprocessingml.document.main")],
        );
        parts.insert(
            "word/document.xml".into(),
            b"<document><body><p><t>017</t></p></body></document>".to_vec(),
        );
        parts.insert(
            "word/_rels/document.xml.rels".into(),
            office_package::links(&[("image", target)]),
        );
        let bytes = office_package::write(&parts).unwrap();
        assert_eq!(
            package::modern(Format::Doc, &bytes).unwrap_err(),
            Error::ImportExternal
        );
    }
    let book = odf_fixture(
        Format::Ods,
        r#"<table name="Items">
        <shapes><frame><text-box><p>Caption</p></text-box></frame></shapes>
        <table-row><table-cell value-type="float" value="3"><annotation><p>Note</p></annotation></table-cell></table-row>
    </table>"#,
    );
    let report = import_copy(
        Plan {
            source: Format::Ods,
            bytes: &book,
            pdf: false,
        },
        &Engines::local(),
        || true,
    )
    .unwrap();
    assert!(report.checks.iter().any(|c| c.kind == Aspect::Objects
        && c.before == Some(2)
        && c.after == Some(0)
        && c.status == State::Different));
}
