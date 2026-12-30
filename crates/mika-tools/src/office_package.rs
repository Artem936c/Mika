//! Small inert Office packages. Names and relationships are chosen by
//! native writers. Reading always uses the bounded in-memory reader.
use crate::document_probe::office::archive::Archive;
use std::{
    collections::BTreeMap,
    io::{Cursor, Write},
};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

pub(crate) const HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
pub(crate) const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
pub(crate) fn escape(value: &str) -> String {
    quick_xml::escape::escape(value).into_owned()
}
pub(crate) type Parts = BTreeMap<String, Vec<u8>>;

pub(crate) fn write(parts: &Parts) -> Option<Vec<u8>> {
    if parts.is_empty() || parts.len() > 256 {
        return None;
    }
    let mut out = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let mut limit = 32_000_000usize;
    // ODF identifies its media type with the first stored entry.
    let first = parts.iter().filter(|(name, _)| *name == "mimetype");
    for (path, bytes) in first.chain(parts.iter().filter(|(name, _)| *name != "mimetype")) {
        limit = limit.checked_sub(bytes.len())?;
        if path.len() > 240
            || path.contains(['\\', ':', '\0'])
            || path.split('/').any(|v| matches!(v, "" | ".." | "."))
        {
            return None;
        }
        out.start_file(path, options).ok()?;
        out.write_all(bytes).ok()?;
    }
    let bytes = out.finish().ok()?.into_inner();
    let mut archive = Archive::open(&bytes).ok()?;
    for (path, content) in parts {
        if archive.member(path).ok()?.as_slice() != content {
            return None;
        }
    }
    Some(bytes)
}
pub(crate) fn links(targets: &[(&str, &str)]) -> Vec<u8> {
    let mut xml = format!(
        r#"{HEAD}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#
    );
    for (n, (kind, path)) in targets.iter().enumerate() {
        xml.push_str(&format!(
            r#"<Relationship Id="rId{}" Type="{REL}/{kind}" Target="{}"/>"#,
            n + 1,
            escape(path)
        ));
    }
    format!("{xml}</Relationships>").into_bytes()
}
pub(crate) fn package(main: &str, types: &[(&str, &str)]) -> Parts {
    let mut manifest = format!(
        r#"{HEAD}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>"#
    );
    for (path, kind) in types {
        manifest.push_str(&format!(r#"<Override PartName="/{path}" ContentType="application/vnd.openxmlformats-officedocument.{kind}+xml"/>"#));
    }
    BTreeMap::from([
        (
            "[Content_Types].xml".into(),
            format!("{manifest}</Types>").into_bytes(),
        ),
        ("_rels/.rels".into(), links(&[("officeDocument", main)])),
    ])
}

pub(crate) const NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
pub(crate) fn xlsx(title: &str, styles: &[u8], sheet: String) -> Option<Vec<u8>> {
    let safe = escape(title);
    let mut pkg = package(
        "xl/workbook.xml",
        &[
            ("xl/workbook.xml", "spreadsheetml.sheet.main"),
            ("xl/worksheets/sheet1.xml", "spreadsheetml.worksheet"),
            ("xl/styles.xml", "spreadsheetml.styles"),
        ],
    );
    pkg.insert("xl/workbook.xml".into(),format!(r#"{HEAD}<workbook xmlns="{NS}" xmlns:r="{REL}"><sheets><sheet name="{safe}" sheetId="1" r:id="rId1"/></sheets><calcPr calcId="191029" calcMode="auto" fullCalcOnLoad="1"/></workbook>"#).into_bytes());
    pkg.insert(
        "xl/_rels/workbook.xml.rels".into(),
        links(&[
            ("worksheet", "worksheets/sheet1.xml"),
            ("styles", "styles.xml"),
        ]),
    );
    pkg.insert("xl/styles.xml".into(), styles.to_vec());
    pkg.insert("xl/worksheets/sheet1.xml".into(), sheet.into_bytes());
    write(&pkg)
}
