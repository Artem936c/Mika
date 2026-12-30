//! Small parser controls without a local installation or bundled binaries.
//! Full application-generated samples run separately with the same readers.
use super::*;
use std::io::{Cursor, Write};

fn compound(parts: &[(&str, &[u8])]) -> Vec<u8> {
    let mut file = cfb::CompoundFile::create(Cursor::new(Vec::new())).unwrap();
    for (part, bytes) in parts {
        file.create_stream(part).unwrap().write_all(bytes).unwrap();
    }
    file.flush().unwrap();
    file.into_inner().into_inner()
}
fn word(flags: u16) -> Vec<u8> {
    let mut data = vec![0u8; 512];
    for (i, n) in [
        (0usize, 0xa5ecu16),
        (2, 0xc1),
        (10, flags),
        (32, 14),
        (62, 22),
        (152, 34),
    ] {
        data[i..i + 2].copy_from_slice(&n.to_le_bytes());
    }
    let text = "017\r\u{1}96200\r";
    let units = text.encode_utf16().count() as u32;
    data[76..80].copy_from_slice(&units.to_le_bytes());
    data[422..426].copy_from_slice(&21u32.to_le_bytes());
    data.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    let mut table = vec![2, 16, 0, 0, 0, 0, 0, 0, 0];
    table.extend(units.to_le_bytes());
    table.extend([0, 0, 0, 2, 0, 0, 0, 0]);
    compound(&[("WordDocument", &data), ("0Table", &table)])
}

fn deck(macro_flag: bool) -> Vec<u8> {
    let record = |kind: u16, flags: u16, p: &[u8]| {
        let mut data = flags.to_le_bytes().to_vec();
        data.extend(kind.to_le_bytes());
        data.extend((p.len() as u32).to_le_bytes());
        data.extend(p);
        data
    };
    let mut slide = record(4008, 0, b"017\r96200");
    slide.extend(record(0xf00a, 75 << 4, &[0; 8]));
    let mut parts = record(1006, 15, &slide);
    parts.extend(record(
        1024,
        0,
        &[0, 0, 0, 0, u8::from(macro_flag), 0, 0, 0],
    ));
    parts.extend(record(4085, 0, &[0; 24]));
    compound(&[("Current User", &[0; 16]), ("PowerPoint Document", &parts)])
}
fn book(visibility: u8, op: u8) -> Vec<u8> {
    let mut bytes = vec![];
    let write = |b: &mut Vec<u8>, tag: u16, p: &[u8]| {
        b.extend(tag.to_le_bytes());
        b.extend((p.len() as u16).to_le_bytes());
        b.extend(p)
    };
    write(&mut bytes, 0x0809, &[0, 6, 5, 0]);
    write(&mut bytes, 0x00e0, &[0; 6]);
    let start = bytes.len() + 4;
    write(&mut bytes, 0x0085, &[0, 0, 0, 0, visibility, 0, 1, 0, b'A']);
    write(&mut bytes, 0x000a, &[]);
    let offset = bytes.len() as u32;
    bytes[start..start + 4].copy_from_slice(&offset.to_le_bytes());
    write(&mut bytes, 0x0809, &[0, 6, 0x10, 0]);
    for (column, n) in [(0, 2.0f64), (1, 48100.0)] {
        let mut value = vec![0, 0, column, 0, 0, 0];
        value.extend(n.to_le_bytes());
        write(&mut bytes, 0x0203, &value);
    }
    let mut formula = vec![0, 0, 2, 0, 0, 0];
    formula.extend(96200.0f64.to_le_bytes());
    formula.extend([0; 6]);
    formula.extend([11, 0, 0x44, 0, 0, 0, 0xc0, 0x44, 0, 0, 1, 0xc0, op]);
    write(&mut bytes, 6, &formula);
    write(&mut bytes, 0x000a, &[]);
    compound(&[("Workbook", &bytes)])
}

#[test]
fn import_is_a_checked_copy_without_reused_permissions() {
    let office = "<p>017</p><image/><p>96200</p>";
    let sheet = r#"<table name="Visible"><table-row><table-cell value-type="float" value="2"/>
      <table-cell value-type="float" value="48100"/>
      <table-cell value-type="float" value="96200" formula="of:=[.A1]*[.B1]"/></table-row></table>"#;
    let samples = [
        (Format::Doc, word(0)),
        (Format::Ppt, deck(false)),
        (Format::Xls, book(0, 5)),
        (Format::Odt, odf_fixture(Format::Odt, office)),
        (
            Format::Odp,
            odf_fixture(Format::Odp, &format!("<page>{office}</page>")),
        ),
        (Format::Ods, odf_fixture(Format::Ods, sheet)),
    ];
    for (source, bytes) in samples {
        let no_engine = Engines::none();
        assert!(!no_engine.capabilities(source).available);
        let plan = || Plan {
            source,
            bytes: &bytes,
            pdf: false,
        };
        assert_eq!(
            import_copy(plan(), &no_engine, || true).unwrap_err(),
            Error::ImportUnavailable
        );
        assert_eq!(
            import_copy(plan(), &Engines::local(), || false).unwrap_err(),
            Error::Stopped
        );
        match inspect(source, &bytes).unwrap_or_else(|e| panic!("{source:?}: {e:?}")) {
            Inventory::Book(_) => {
                let report = import_copy(plan(), &Engines::local(), || true).unwrap();
                assert_eq!(report.extension, "xlsx");
                let read = sheet::reopen(&report.bytes).unwrap();
                assert!(
                    matches!(read.sheets[0].cells.get(&(1,3)),Some(sheet::Cell::Formula{value:Some(v),..})if *v==96200.0)
                );
                assert!(report
                    .checks
                    .iter()
                    .any(|c| c.kind == Aspect::Results && c.status == State::Match));
            }
            Inventory::Pages(pages) => {
                assert_eq!(pages.text, ["017", "96200"]);
                assert_eq!(pages.pictures, Some(1));
            }
        }
    }
}
#[test]
fn refuse_hidden_and_macro_streams_non_local_formulas_and_late_results() {
    for (source, bytes, expected) in [
        (Format::Xls, book(1, 5), Error::ImportHidden),
        (Format::Xls, book(2, 5), Error::ImportHidden),
        (Format::Xls, book(0, 0x39), Error::ImportFormula),
        (Format::Ppt, deck(true), Error::ImportMacro),
        (Format::Doc, word(0x0100), Error::ImportProtected),
        (
            Format::Doc,
            compound(&[("VBA", &[0; 10])]),
            Error::ImportMacro,
        ),
        (
            Format::Ods,
            odf_fixture(Format::Ods, "<table name='Private' display='false'/>"),
            Error::ImportHidden,
        ),
    ] {
        assert_eq!(inspect(source, &bytes).err(), Some(expected));
    }
    let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let active = move || calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) < 2;
    let check = import_copy(
        Plan {
            source: Format::Xls,
            bytes: &book(0, 5),
            pdf: false,
        },
        &Engines::local(),
        active,
    );
    assert_eq!(check.err(), Some(Error::Stopped));
}
