//! Narrow DOCX authoring and single-paragraph edits. Data comes from a
//! reviewed outline. All checks run again on the serialized package.
use crate::{
    document_probe::office::{
        archive::Archive,
        xml::{parse, Node},
    },
    office_package::{self, Parts},
    report_content::{fits, ComposeError as E, Meeting, Result, Sales},
};
use serde::{Deserialize, Serialize};

mod edit;
mod render;
pub(crate) use edit::eligible;
pub use edit::{patch_paragraph, sections, Section, WordPatch};
#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Type {
    Monthly,
    Minutes,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Outline {
    pub kind: Type,
    pub heading: String,
    pub lead: String,
    pub summary: String,
    pub section: String,
    pub rows: Vec<Vec<String>>,
    pub detail_title: String,
    pub detail: String,
    pub footnote: String,
}
/// A date is a deadline only in an explicit final "Срок" field. Reject
/// alternatives, past dates mentioned in the text and invalid calendars.
fn deadline(s: &str) -> Option<&str> {
    let tail = s
        .rsplit_once(". ")
        .map_or(s, |(_, v)| v)
        .trim_end_matches('.');
    if s.to_lowercase()
        .split(|ch: char| !ch.is_alphabetic())
        .filter(|v| *v == "срок")
        .count()
        != 1
    {
        return None;
    }
    let mut words = tail.split_whitespace();
    if words.next()?.trim_end_matches(':').to_lowercase() != "срок" {
        return None;
    }
    let first = words.next()?;
    let at = if first == "до" {
        words.next()?
    } else {
        first
    };
    let d = chrono::NaiveDate::parse_from_str(at, "%d.%m.%Y").ok()?;
    (words.next().is_none() && d.format("%d.%m.%Y").to_string() == at).then_some(at)
}
impl Outline {
    pub fn sales(data: &Sales) -> Result<Self> {
        data.validate()?;
        let v=Self{
            kind:Type::Monthly,heading:format!("Продажи  /  {}",data.period()),
            lead:data.lead(),summary:data.summary()?,
            section:"Выручка по регионам".into(),
            rows:data.rows(),detail_title:if data.exclusions.is_empty(){"Период отчёта"}else{"Замена данных"}.into(),
            detail:data.note(),
            footnote:"Номер файла соответствует порядку выбора. Дата указана в ячейке B4, выручка в C4 листа «Данные».".into(),
        };
        v.check()?;
        Ok(v)
    }
    pub fn minutes(data: &Meeting) -> Result<Self> {
        let mut rows = vec![vec![
            "Строка".into(),
            "Статус".into(),
            "Запись".into(),
            "Срок".into(),
        ]];
        for n in &data.notes {
            rows.push(vec![
                n.line.to_string(),
                n.role.label().into(),
                n.text.clone(),
                deadline(&n.text).unwrap_or("Не указан").into(),
            ])
        }
        let count = |role| data.notes.iter().filter(|v| v.role == role).count();
        use crate::report_content::Role;
        let v=Self{
            kind:Type::Minutes,heading:"Протокол встречи".into(),lead:data.title.clone(),
            summary:format!("Всего записей — {}. Решений — {}, предложений — {}.",data.notes.len(),count(Role::Decision),count(Role::Proposal)),
            section:"Итоги обсуждения".into(),
            rows,detail_title:"Дальнейшие действия".into(),detail:match (data.notes.iter().any(|n|n.role==Role::Decision&&deadline(&n.text).is_none()), count(Role::Proposal)>0){
                (true,true)=>"Уточните сроки для согласованных действий. Предложения требуют отдельного решения.",
                (true,false)=>"Уточните сроки для согласованных действий.",
                (false,true)=>"Предложения требуют отдельного решения.",
                (false,false)=>"Согласуйте протокол с участниками встречи."
            }.into(),
            footnote:"Номера строк относятся к исходным заметкам встречи.".into(),
        };
        v.check()?;
        Ok(v)
    }
    pub(crate) fn check(&self) -> Result<()> {
        if !fits(&self.heading, 90)
            || !fits(&self.lead, 110)
            || !fits(&self.summary, 180)
            || !fits(&self.section, 55)
            || !fits(&self.detail_title, 55)
            || !fits(&self.detail, 240)
            || !fits(&self.footnote, 200)
            || !(2..=13).contains(&self.rows.len())
            || self
                .rows
                .iter()
                .any(|r| r.len() != 4 || r.iter().any(|v| !v.is_empty() && !fits(v, 280)))
        {
            return Err(E::Layout);
        }
        Ok(())
    }
}

pub(crate) const MAIN: &str = "word/document.xml";
pub(super) fn xml(data: &[u8]) -> Result<Node> {
    parse(data).map_err(|_| E::UnsupportedTemplate)
}

pub(crate) fn open(bytes: &[u8]) -> Result<Parts> {
    if bytes.len() > 12_000_000 {
        return Err(E::Layout);
    }
    let mut zip = Archive::open(bytes).map_err(|_| E::UnsupportedTemplate)?;
    let paths = zip.paths().map(str::to_owned).collect::<Vec<_>>();
    if paths.len() > 256 {
        return Err(E::UnsupportedTemplate);
    }
    let mut parts = Parts::new();
    let mut budget = 28_000_000usize;
    for name in paths {
        if !(name.ends_with(".xml") || name.ends_with(".rels"))
            || !matches!(name.as_str(), "_rels/.rels" | "[Content_Types].xml")
                && !name.starts_with("word/")
                && !name.starts_with("docProps/")
        {
            return Err(E::UnsupportedTemplate);
        }
        let data = zip.member(&name).map_err(|_| E::UnsupportedTemplate)?;
        budget = budget.checked_sub(data.len()).ok_or(E::Layout)?;
        let root = xml(&data)?;
        if name.ends_with(".rels") {
            for link in root.kids() {
                let target = link.attr("Target").ok_or(E::UnsupportedTemplate)?;
                if !link.is("Relationship")
                    || link.attr("TargetMode").is_some_and(|v| v != "Internal")
                    || target.contains([':', '\\', '%', '#', '?'])
                    || target.starts_with("//")
                    || target.split('/').any(|s| matches!(s, ".." | "."))
                    || !target.ends_with(".xml")
                    || link.attr("Type").is_none_or(|s| {
                        !matches!(
                            s.rsplit('/').next().unwrap_or(""),
                            "officeDocument"
                                | "header"
                                | "footer"
                                | "fontTable"
                                | "comments"
                                | "footnotes"
                                | "endnotes"
                                | "settings"
                                | "styles"
                                | "stylesWithEffects"
                                | "numbering"
                                | "theme"
                                | "webSettings"
                                | "core-properties"
                                | "extended-properties"
                                | "custom-properties"
                        )
                    })
                {
                    return Err(E::UnsupportedTemplate);
                }
            }
        } else if name == "[Content_Types].xml" {
            if !root.kids().any(|v|v.attr("PartName")==Some("/word/document.xml")
                && v.attr("ContentType")==Some("application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml")) {
                return Err(E::UnsupportedTemplate)
            }
        } else {
            for k in [
                "object",
                "altChunk",
                "oleObject",
                "subDoc",
                "dataBinding",
                "documentProtection",
                "writeProtection",
                "updateFields",
                "attachedTemplate",
                "ins",
                "del",
                "moveFrom",
                "moveTo",
                "fldSimple",
            ] {
                if !root.all(k).is_empty() {
                    return Err(E::UnsupportedTemplate);
                }
            }
            for code in root.all("instrText") {
                match code.text.trim() {
                    "PAGE" | "NUMPAGES" | r#"TOC \o "1-1" \h \z \u"# => {}
                    _ => return Err(E::UnsupportedTemplate),
                }
            }
        }
        parts.insert(name, data);
    }
    if ![
        MAIN,
        "_rels/.rels",
        "[Content_Types].xml",
        "word/_rels/document.xml.rels",
        "word/styles.xml",
    ]
    .iter()
    .all(|k| parts.contains_key(*k))
    {
        return Err(E::UnsupportedTemplate);
    }
    let root = xml(&parts["_rels/.rels"])?;
    let starts = root
        .kids()
        .filter(|x| {
            x.attr("Type")
                .is_some_and(|s| s.ends_with("/officeDocument"))
        })
        .collect::<Vec<_>>();
    if starts.len() != 1
        || !matches!(
            starts[0].attr("Target"),
            Some("word/document.xml" | "/word/document.xml")
        )
    {
        return Err(E::UnsupportedTemplate);
    }
    Ok(parts)
}

pub fn compose_word(outline: &Outline, template: Option<&[u8]>) -> Result<Vec<u8>> {
    outline.check()?;
    let plan = render::parts(outline);
    let parts = match template {
        Some(bytes) => edit::fill(open(bytes)?, &plan)?,
        None => plan,
    };
    let data = office_package::write(&parts).ok_or(E::CheckedCopy)?;
    verify_word(&data, outline)?;
    Ok(data)
}
fn visible(node: &Node) -> Result<String> {
    let mut hidden = false;
    let v = node.visible(&mut hidden);
    if hidden {
        Err(E::CheckedCopy)
    } else {
        Ok(v)
    }
}
/// Read the lead, comparison and table *from Word*. A downstream renderer
/// receives this readback, never a cached copy of the original chapter text.
pub fn verify_word(bytes: &[u8], expected: &Outline) -> Result<Outline> {
    expected.check()?;
    let p = open(bytes)?;
    let root = xml(&p[MAIN])?;
    let body = root.child("body").ok_or(E::CheckedCopy)?;
    let blocks = body
        .kids()
        .filter(|n| n.is("p"))
        .map(visible)
        .collect::<Result<Vec<_>>>()?;
    let toc = usize::from(expected.kind == Type::Minutes);
    if blocks.len() != 5 + toc
        || body.all("tbl").len() != 1
        || !body.kids().next().is_some_and(|n| n.is("p"))
    {
        return Err(E::CheckedCopy);
    }
    let table = body.child("tbl").ok_or(E::CheckedCopy)?;
    let rows = table
        .kids()
        .filter(|n| n.is("tr"))
        .map(|r| {
            r.kids()
                .filter(|n| n.is("tc"))
                .map(visible)
                .collect::<Result<Vec<_>>>()
        })
        .collect::<Result<Vec<_>>>()?;
    let part = |k: &str| p.get(k).ok_or(E::CheckedCopy).and_then(|data| xml(data));
    let head = visible(&part("word/header1.xml")?)?;
    let note = visible(&part("word/footnotes.xml")?)?;
    if head != expected.heading.to_uppercase() {
        return Err(E::CheckedCopy);
    }
    let result = Outline {
        heading: expected.heading.clone(),
        kind: expected.kind,
        lead: blocks[0].clone(),
        summary: blocks[1].clone(),
        section: blocks[2 + toc].clone(),
        rows,
        detail_title: blocks[3 + toc].clone(),
        detail: blocks[4 + toc].clone(),
        footnote: note.trim().into(),
    };
    if result != *expected {
        return Err(E::CheckedCopy);
    }
    let canonical = render::parts(expected);
    if canonical.len() != p.len()
        || canonical
            .iter()
            .any(|(path, data)| path != "word/comments.xml" && p.get(path) != Some(data))
    {
        return Err(E::CheckedCopy);
    }
    Ok(result)
}
