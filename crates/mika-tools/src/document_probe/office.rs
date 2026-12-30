//! Conservative text extraction. Only package-internal relationships are
//! followed. Values are never executed and hidden pieces stay out of results.
pub(crate) mod archive;
mod sheet;
pub(crate) mod xml;
use super::*;
use archive::Archive;
use xml::Node;

pub(super) fn parse(kind: Format, bytes: &[u8], limits: Limits) -> Result<Visible, Skip> {
    let mut package = Archive::open(bytes)?;
    let mut out = Visible::default();
    if ["word", "xl", "ppt"]
        .iter()
        .any(|p| package.contains(&format!("{p}/vbaProject.bin")))
    {
        return Err(Skip::NeedsImport);
    }
    match kind {
        Format::Xlsx => sheet::book(&mut package, &mut out, limits)?,
        Format::Docx => word(&mut package, &mut out, limits)?,
        Format::Pptx => slides(&mut package, &mut out, limits)?,
        _ => return Err(Skip::Unsupported),
    }
    Ok(out)
}

fn part(zip: &mut Archive<'_>, name: &str) -> Result<Node, Skip> {
    xml::parse(&zip.member(name)?)
}

fn destination(parent: &str, target: &str) -> Result<String, Skip> {
    if target.contains([':', '\\', '?', '#', '%'])
        || target.starts_with("//")
        || target.split('/').any(|s| matches!(s, ".." | "."))
        || !target.ends_with(".xml")
    {
        return Err(Skip::External);
    }
    let path = target
        .strip_prefix('/')
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{parent}/{target}"));
    if !path.starts_with(&format!("{parent}/")) {
        return Err(Skip::External);
    }
    Ok(path)
}

pub(crate) fn related(root: &Node, id: &str, parent: &str) -> Result<String, Skip> {
    if id.is_empty() {
        return Err(Skip::MissingPart);
    }
    let mut links = root
        .kids()
        .filter(|n| n.is("Relationship") && n.attr("Id") == Some(id));
    let link = links.next().ok_or(Skip::MissingPart)?;
    if links.next().is_some() {
        return Err(Skip::Unreadable);
    }
    if link
        .attr("TargetMode")
        .is_some_and(|s| !s.eq_ignore_ascii_case("Internal"))
    {
        return Err(Skip::External);
    }
    destination(parent, link.attr("Target").ok_or(Skip::MissingPart)?)
}

/// A run may inherit hidden formatting through an arbitrary style chain.
/// Walk the reverse graph once, including cycles, without recursive lookups.
fn hidden_styles(zip: &mut Archive<'_>) -> Result<std::collections::HashSet<String>, Skip> {
    use std::collections::{HashMap, HashSet};
    let mut hidden = HashSet::new();
    if !zip.contains("word/styles.xml") {
        return Ok(hidden);
    }
    let styles = part(zip, "word/styles.xml")?;
    let mut based = HashMap::<&str, Vec<&str>>::new();
    let mut pending = Vec::new();
    let mut defaults = Vec::new();
    if styles
        .child("docDefaults")
        .is_some_and(|d| !d.all("vanish").is_empty() || !d.all("webHidden").is_empty())
    {
        return Err(Skip::Hidden);
    }
    for style in styles.kids().filter(|s| s.is("style")) {
        let Some(id) = style.local_attr("styleId") else {
            continue;
        };
        if style
            .local_attr("default")
            .is_some_and(|v| matches!(v, "1" | "true"))
        {
            defaults.push(id);
        }
        if style
            .child("rPr")
            .is_some_and(|p| p.child("vanish").is_some() || p.child("webHidden").is_some())
        {
            pending.push(id);
        }
        if let Some(parent) = style.child("basedOn").and_then(|s| s.local_attr("val")) {
            based.entry(parent).or_default().push(id);
        }
    }
    while let Some(id) = pending.pop() {
        if hidden.insert(id.to_owned()) {
            if let Some(kids) = based.remove(id) {
                pending.extend(kids);
            }
        }
    }
    if defaults.iter().any(|id| hidden.contains(*id)) {
        return Err(Skip::Hidden);
    }
    Ok(hidden)
}

fn word(zip: &mut Archive<'_>, out: &mut Visible, limits: Limits) -> Result<(), Skip> {
    let doc = part(zip, "word/document.xml")?;
    if !doc.is("document") {
        return Err(Skip::Unreadable);
    }
    if zip.contains("word/settings.xml") {
        let settings = part(zip, "word/settings.xml")?;
        if !settings.all("documentProtection").is_empty() {
            return Err(Skip::Protected);
        }
    }
    if zip.contains("word/_rels/document.xml.rels") {
        let rels = part(zip, "word/_rels/document.xml.rels")?;
        if rels.kids().any(|r| {
            r.attr("TargetMode")
                .is_some_and(|s| s.eq_ignore_ascii_case("External"))
        }) {
            out.skip(Skip::External);
        }
    }
    let styles = hidden_styles(zip)?;
    let body = doc.child("body").ok_or(Skip::Unreadable)?;
    let mut i = 0;
    fn visit(
        n: &Node,
        index: &mut usize,
        out: &mut Visible,
        limits: Limits,
        styles: &std::collections::HashSet<String>,
    ) -> bool {
        if n.is("del") || n.is("moveFrom") || n.is("txbxContent") {
            out.skip(Skip::Hidden);
            return true;
        }
        if n.is("p") {
            *index += 1;
            let mut hidden = false;
            let text = n.styled_text(&mut hidden, styles);
            if hidden {
                out.skip(Skip::Hidden);
            }
            return out.add(format!("абзац {}", *index), text, limits);
        }
        n.kids().all(|kid| visit(kid, index, out, limits, styles))
    }
    visit(body, &mut i, out, limits, &styles);
    out.part("основной текст".into(), 0, None);
    out.page(0, 0, "\n");
    Ok(())
}

fn slides(zip: &mut Archive<'_>, out: &mut Visible, limits: Limits) -> Result<(), Skip> {
    let presentation = part(zip, "ppt/presentation.xml")?;
    let refs = part(zip, "ppt/_rels/presentation.xml.rels")?;
    let list = presentation.child("sldIdLst").ok_or(Skip::Unreadable)?;
    for (i, slide) in list.kids().filter(|n| n.is("sldId")).enumerate() {
        if i >= limits.pages as usize {
            out.skip(Skip::PageLimit);
            break;
        }
        let n = i as u32 + 1;
        let label = format!("слайд {n}");
        let from = out.pieces.len();
        let page = related(&refs, slide.relation().unwrap_or(""), "ppt").and_then(|name| {
            if !name.starts_with("ppt/slides/") {
                return Err(Skip::External);
            }
            part(zip, &name)
        });
        let page = match page {
            Err(reason) => {
                out.part(label, from, Some(reason));
                continue;
            }
            Ok(p) => p,
        };
        if !page.is("sld") {
            out.part(label, from, Some(Skip::Unreadable));
            continue;
        }
        if matches!(page.attr("show"), Some("0" | "false" | "off")) {
            out.part(label, from, Some(Skip::Hidden));
            continue;
        }
        let Some(body) = page.child("cSld") else {
            out.part(label, from, Some(Skip::MissingPart));
            continue;
        };
        // A hidden group also hides all shapes inside it.
        fn visit(node: &Node, label: &str, out: &mut Visible, limits: Limits) -> bool {
            if (node.is("sp") || node.is("grpSp") || node.is("graphicFrame"))
                && node
                    .kids()
                    .any(|p| p.child("cNvPr").is_some_and(|n| n.flag("hidden")))
            {
                out.skip(Skip::Hidden);
                return true;
            }
            if node.is("p") {
                let mut hidden = false;
                let text = node.visible(&mut hidden);
                if hidden {
                    out.skip(Skip::Hidden);
                }
                return out.add(label.to_owned(), text, limits);
            }
            node.kids().all(|child| visit(child, label, out, limits))
        }
        let complete = visit(body, &label, out, limits);
        out.part(
            label,
            from,
            (out.pieces.len() == from).then_some(Skip::NoText),
        );
        out.page(n, from, "\n");
        if !complete {
            break;
        }
    }
    Ok(())
}
