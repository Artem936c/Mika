//! Inspect every XML member and relationship before any external conversion.
//! No unresolved link, executable object or protected stream is passed on.
use super::*;
use crate::document_probe::office::{
    archive::Archive,
    xml::{self, Node},
};
use crate::office_package::Parts;
use std::collections::{BTreeMap, BTreeSet};

fn protected(s: &str) -> bool {
    matches!(s, "true" | "1" | "yes" | "on")
}
fn safe_node(node: &Node, paths: &BTreeSet<String>, format: Format) -> Result<()> {
    use Error::*;
    let tag = node.name();
    match tag {
        "event-listener" | "event-listeners" | "script" | "macro" | "execution" | "macroName" => {
            return Err(ImportMacro)
        }
        "encryption-data" | "signature" | "Signature" | "documentProtection"
        | "writeProtection" | "sheetProtection" | "workbookProtection" => {
            return Err(ImportProtected)
        }
        "object-ole" | "object" | "oleObject" | "OLEObject" | "applet" | "plugin" | "control"
        | "activeX" | "altChunk" => return Err(ImportObject),
        "dde-link" | "dde-connection" | "dde-source" | "table-source" | "section-source"
        | "externalReference" | "externalLink" | "connection" | "attachedTemplate"
        | "linkedStyleSheet" | "connection-file" | "external-data" | "mail-merge" | "mailMerge"
        | "movie" | "video" | "audio" | "package" | "include" | "frame-source" => {
            return Err(ImportExternal)
        }
        "instrText" | "fldSimple" | "fldData" | "delInstrText" | "hlinkClick" | "hlinkHover" => {
            return Err(ImportExternal)
        }
        _ => {}
    }
    for (key, value) in node.attributes() {
        let local = key.rsplit(':').next().unwrap_or_default();
        match local {
            "macro-name" | "macro" | "script-code" if !value.is_empty() => return Err(ImportMacro),
            "protected" | "protection-key" | "protection-key-digest-algorithm"
                if !matches!(value, "false" | "0" | "") =>
            {
                return Err(ImportProtected)
            }
            "hidden" if protected(value) => return Err(ImportHidden),
            "show" if tag == "sld" && matches!(value, "false" | "0" | "off") => {
                return Err(ImportHidden)
            }
            "link" if !value.is_empty() => return Err(ImportExternal),
            "visibility" if matches!(value, "collapse" | "filter" | "hidden") => {
                return Err(ImportHidden)
            }
            "display" if matches!(value, "false" | "none") => return Err(ImportHidden),
            "TargetMode" if !value.eq_ignore_ascii_case("Internal") => return Err(ImportExternal),
            "Target" if value.contains([':', '\\', '%', '?']) || value.starts_with("//") => {
                return Err(ImportExternal)
            }
            "href" if tag == "template" && value.is_empty() => {}
            "href" => {
                let path = value.strip_prefix("./").unwrap_or(value);
                if tag != "image"
                    || !path.starts_with("Pictures/")
                    || !paths.contains(path)
                    || path.contains(['%', '?', '#'])
                {
                    return Err(ImportExternal);
                }
            }
            "formula"
                if tag == "equation"
                    && value.len() <= 128
                    && value
                        .replace("logwidth", "1")
                        .replace("logheight", "1")
                        .chars()
                        .all(|c| c.is_ascii_digit() || "+-*/ .()".contains(c)) => {}
            "formula" => {
                if format != Format::Ods || !node.is("table-cell") {
                    return Err(ImportFormula);
                }
                sheet::Formula::from_text(value, true)?;
            }
            "ContentType" if value.to_ascii_lowercase().contains("macroenabled") => {
                return Err(ImportMacro)
            }
            _ => {}
        }
    }
    for c in node.kids() {
        safe_node(c, paths, format)?
    }
    Ok(())
}
/// Resolve each package-relative target from its owner. A relationship
/// without TargetMode can still be absolute, dangling, or escape the ZIP.
fn relationships(name: &str, root: &Node, paths: &BTreeSet<String>) -> Result<()> {
    let bad = Error::ImportExternal;
    if !root.is("Relationships") {
        return Err(bad);
    }
    let owner = if name == "_rels/.rels" {
        ""
    } else {
        name.rsplit_once("/_rels/").ok_or(bad)?.0
    };
    let mut seen = BTreeSet::new();
    for item in root.kids() {
        if seen.len() >= 4096
            || !item.is("Relationship")
            || !seen.insert(item.attr("Id").ok_or(bad)?)
        {
            return Err(bad);
        }
        let kind = item
            .attr("Type")
            .and_then(|t| t.rsplit('/').next())
            .ok_or(bad)?;
        if !matches!(
            kind,
            "officeDocument"
                | "image"
                | "settings"
                | "styles"
                | "numbering"
                | "fontTable"
                | "theme"
                | "themeOverride"
                | "extended-properties"
                | "custom-properties"
                | "core-properties"
                | "thumbnail"
                | "webSettings"
                | "footnotes"
                | "endnotes"
                | "header"
                | "footer"
                | "comments"
                | "commentsExtended"
                | "people"
                | "stylesWithEffects"
                | "slideMaster"
                | "slideLayout"
                | "slide"
                | "notesSlide"
                | "notesMaster"
                | "handoutMaster"
                | "viewProps"
                | "presProps"
                | "tableStyles"
                | "commentAuthors"
                | "tags"
        ) {
            return Err(bad);
        }
        let target = item.attr("Target").ok_or(bad)?;
        if target.len() > 240 || target.contains('#') || target.chars().any(char::is_control) {
            return Err(bad);
        }
        let mut pieces = if owner.is_empty() || target.starts_with('/') {
            Vec::new()
        } else {
            owner.split('/').collect::<Vec<_>>()
        };
        for part in target.strip_prefix('/').unwrap_or(target).split('/') {
            match part {
                "" | "." => return Err(bad),
                ".." => {
                    pieces.pop().ok_or(bad)?;
                }
                other => pieces.push(other),
            }
        }
        if !paths.contains(&pieces.join("/")) {
            return Err(bad);
        }
    }
    Ok(())
}
pub(super) struct Package {
    pub files: Parts,
}
impl Package {
    pub fn open(bytes: &[u8], source: Format) -> Result<Self> {
        use Error::*;
        let mut zip = Archive::open(bytes)?;
        let paths: BTreeSet<_> = zip.paths().map(str::to_string).collect();
        if paths.len() > 256 {
            return Err(ImportLimit);
        }
        let mut insensitive = BTreeSet::new();
        let mut files = BTreeMap::new();
        let mut budget = MAX_OUTPUT;
        for name in &paths {
            let lower = name.to_ascii_lowercase();
            if name.len() > 200
                || name.chars().any(char::is_control)
                || name.split('/').any(|v| v == ".")
                || !insensitive.insert(lower.clone())
            {
                return Err(ImportUnreadable);
            }
            if [
                "basic/",
                "scripts/",
                "macros/",
                "vba",
                "activex/",
                "xl/macrosheets/",
            ]
            .iter()
            .any(|v| lower.contains(v))
            {
                return Err(ImportMacro);
            }
            if lower.contains("signature") || lower.contains("encryptedpackage") {
                return Err(ImportProtected);
            }
            if lower.contains("externallinks") || lower.contains("connections.") {
                return Err(ImportExternal);
            }
            if lower.starts_with("object ")
                || lower.contains("embeddings/")
                || lower.ends_with(".bin")
            {
                return Err(ImportObject);
            }
            if name.ends_with('/') {
                continue;
            }
            let data = zip.member(name)?;
            budget = budget.checked_sub(data.len()).ok_or(ImportLimit)?;
            if lower.ends_with(".xml") || lower.ends_with(".rels") || lower.ends_with(".rdf") {
                // The XML reader intentionally ignores processing instructions.
                // Never pass an ignored stylesheet to an independent converter.
                let xml_data = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&data);
                let ignored = if xml_data.starts_with(b"<?xml ") {
                    1
                } else {
                    0
                };
                if xml_data.windows(2).skip(ignored).any(|v| v == b"<?") {
                    return Err(ImportObject);
                }
                let node = xml::parse(&data)?;
                safe_node(&node, &paths, source)?;
                if lower.ends_with(".rels") {
                    relationships(name, &node, &paths)?
                }
            } else if name != "mimetype"
                && ![
                    ".png", ".jpg", ".jpeg", ".gif", ".bmp", ".tif", ".tiff", ".wmf", ".emf",
                ]
                .iter()
                .any(|ext| lower.ends_with(ext))
            {
                return Err(ImportObject);
            }
            files.insert(name.clone(), data);
        }
        Ok(Self { files })
    }
    pub fn xml(&self, name: &str) -> Result<Node> {
        Ok(xml::parse(
            self.files.get(name).ok_or(Error::ImportUnreadable)?,
        )?)
    }
}

fn extract(node: &Node, modern: bool, output: &mut Vec<String>) {
    if matches!(
        node.name(),
        "annotation" | "notes" | "note-body" | "note-citation" | "del"
    ) {
        return;
    }
    if node.is("p") || !modern && node.is("h") {
        fn flatten(n: &Node, modern: bool, out: &mut String) {
            if matches!(
                n.name(),
                "annotation" | "notes" | "note-body" | "note-citation" | "del"
            ) {
                return;
            }
            if modern {
                if n.is("t") {
                    out.push_str(&n.text)
                }
                for c in n.kids() {
                    flatten(c, true, out)
                }
            } else {
                if matches!(n.name(), "s" | "tab" | "line-break") {
                    out.push(' ')
                }
                let mut at = 0;
                for c in n.kids() {
                    out.push_str(&n.text[at..c.parent_text_offset]);
                    flatten(c, false, out);
                    at = c.parent_text_offset;
                }
                out.push_str(&n.text[at..]);
            }
        }
        let mut text = String::new();
        flatten(node, modern, &mut text);
        if !text.trim().is_empty() {
            output.push(text)
        }
        return;
    }
    for child in node.kids() {
        extract(child, modern, output)
    }
}
pub(super) fn odf(source: Format, bytes: &[u8]) -> Result<Inventory> {
    let package = Package::open(bytes, source)?;
    let kind = match source {
        Format::Odt => "text",
        Format::Ods => "spreadsheet",
        Format::Odp => "presentation",
        _ => return Err(Error::ImportUnreadable),
    };
    let mime = format!("application/vnd.oasis.opendocument.{kind}");
    if package.files.get("mimetype").map(Vec::as_slice) != Some(mime.as_bytes()) {
        return Err(Error::ImportUnreadable);
    }
    let content = package.xml("content.xml")?;
    if !content.is("document-content") {
        return Err(Error::ImportUnreadable);
    }
    let body = content
        .child("body")
        .and_then(|b| b.child(kind))
        .ok_or(Error::ImportUnreadable)?;
    if source.book() {
        return Ok(Inventory::Book(sheet::odf(body)?));
    }
    let slides = (source == Format::Odp).then(|| body.kids().filter(|n| n.is("page")).count());
    let mut text = Vec::new();
    extract(body, false, &mut text);
    if text.iter().map(String::len).sum::<usize>() > MAX_TEXT
        || slides.is_some_and(|n| !(1..=32).contains(&n))
    {
        return Err(Error::ImportLimit);
    }
    let page_hint = if !package.files.contains_key("meta.xml") {
        slides
    } else {
        slides.or_else(|| {
            package
                .xml("meta.xml")
                .ok()?
                .all("document-statistic")
                .first()?
                .local_attr("page-count")?
                .parse()
                .ok()
        })
    };
    Ok(Inventory::Pages(Pages {
        text,
        slides,
        page_hint,
        tables: Some(body.all("table").len()),
        pictures: Some(body.all("image").len()),
        footnotes: (source == Format::Odt).then(|| body.all("note").len()),
    }))
}

/// Read XML and relationships from the actual product, then emit a clean
/// single-directory archive. The converter's ZIP envelope is never kept.
pub(super) fn canonical(bytes: &[u8], source: Format) -> Result<Vec<u8>> {
    let parts = Package::open(bytes, source)?.files;
    crate::office_package::write(&parts).ok_or(Error::ImportCheck)
}
fn root_target(pkg: &Package, main: &str) -> Result<()> {
    let bad = Error::ImportCheck;
    let rel = pkg.xml("_rels/.rels")?;
    let mut targets = rel.kids().filter(|n| {
        n.attr("Type")
            .is_some_and(|t| t.ends_with("/officeDocument"))
    });
    let name = targets.next().and_then(|n| n.attr("Target")).ok_or(bad)?;
    if name.trim_start_matches('/') != main || targets.next().is_some() {
        return Err(bad);
    }
    let manifest = pkg.xml("[Content_Types].xml")?;
    if manifest
        .kids()
        .filter(|n| {
            n.attr("PartName")
                .is_some_and(|s| s.strip_prefix('/') == Some(main))
        })
        .count()
        != 1
    {
        return Err(bad);
    }
    Ok(())
}
fn text_document(pkg: &Package) -> Result<Pages> {
    root_target(pkg, "word/document.xml")?;
    let root = pkg.xml("word/document.xml")?;
    let body = root.child("body").ok_or(Error::ImportCheck)?;
    let mut text = Vec::new();
    extract(body, true, &mut text);
    let footnotes = if pkg.files.contains_key("word/footnotes.xml") {
        pkg.xml("word/footnotes.xml")?
            .all("footnote")
            .into_iter()
            .filter(|n| n.local_attr("type").is_none_or(|t| t == "normal"))
            .count()
    } else {
        0
    };
    Ok(Pages {
        text,
        footnotes: Some(footnotes),
        slides: None,
        page_hint: None,
        tables: Some(body.all("tbl").len()),
        pictures: Some(body.all("pic").len()),
    })
}
fn presentation(pkg: &Package) -> Result<Pages> {
    use Error::ImportCheck as bad;
    root_target(pkg, "ppt/presentation.xml")?;
    let deck = pkg.xml("ppt/presentation.xml")?;
    let links = pkg.xml("ppt/_rels/presentation.xml.rels")?;
    let mut names = BTreeSet::new();
    let mut text = Vec::new();
    let (mut tables, mut pictures) = (0, 0);
    for id in deck.child("sldIdLst").ok_or(bad)?.kids() {
        if !id.is("sldId") || names.len() >= 32 {
            return Err(bad);
        }
        let value = id.relation().ok_or(bad)?;
        let mut matches = links.kids().filter(|n| n.attr("Id") == Some(value));
        let item = matches.next().ok_or(bad)?;
        if matches.next().is_some() || !item.attr("Type").is_some_and(|s| s.ends_with("/slide")) {
            return Err(bad);
        }
        let target = item.attr("Target").ok_or(bad)?;
        let number = target
            .strip_prefix("slides/slide")
            .and_then(|v| v.strip_suffix(".xml"))
            .ok_or(bad)?;
        if number.is_empty() || !number.bytes().all(|v| v.is_ascii_digit()) || !names.insert(target)
        {
            return Err(bad);
        }
        let slide = pkg.xml(&format!("ppt/{target}"))?;
        let body = slide
            .child("cSld")
            .and_then(|n| n.child("spTree"))
            .ok_or(bad)?;
        tables += body.all("tbl").len();
        pictures += body.all("pic").len();
        extract(body, true, &mut text);
    }
    if names.is_empty()
        || names.len()
            != pkg
                .files
                .keys()
                .filter(|k| k.starts_with("ppt/slides/slide") && k.ends_with(".xml"))
                .count()
    {
        return Err(bad);
    }
    Ok(Pages {
        text,
        slides: Some(names.len()),
        tables: Some(tables),
        pictures: Some(pictures),
        footnotes: None,
        page_hint: None,
    })
}
pub(super) fn modern(source: Format, bytes: &[u8]) -> Result<(Vec<u8>, Pages)> {
    let pkg = Package::open(bytes, source)?;
    let pages = match source {
        Format::Doc | Format::Odt => text_document(&pkg)?,
        Format::Ppt | Format::Odp => presentation(&pkg)?,
        _ => return Err(Error::ImportCheck),
    };
    if pages.text.iter().map(String::len).sum::<usize>() > MAX_TEXT {
        return Err(Error::ImportLimit);
    }
    let bytes = crate::office_package::write(&pkg.files).ok_or(Error::ImportCheck)?;
    Ok((bytes, pages))
}
