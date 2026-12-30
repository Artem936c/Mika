use super::{fits, open, xml, Parts, Result, E, MAIN};
use crate::office_package::{escape, write};
use quick_xml::{events::Event, Reader};
use serde::{Deserialize, Serialize};
use std::ops::Range;

#[derive(Debug, Serialize, Clone, PartialEq, Eq)]
pub struct Section {
    pub index: usize,
    pub text: String,
    #[serde(skip)]
    pub(crate) range: Range<usize>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WordPatch {
    pub index: usize,
    pub before: String,
    pub after: String,
}

fn ranges(bytes: &[u8]) -> Result<Vec<Range<usize>>> {
    let mut reader = Reader::from_reader(bytes);
    let mut start = None;
    let mut spans = Vec::new();
    loop {
        let i = reader.buffer_position() as usize;
        match reader.read_event().map_err(|_| E::UnsupportedTemplate)? {
            Event::Start(t) if t.name().as_ref() == "w:t" => {
                start = Some(reader.buffer_position() as usize)
            }
            Event::End(t) if t.name().as_ref() == "w:t" => {
                let a = start.take().ok_or(E::UnsupportedTemplate)?;
                if a > i {
                    return Err(E::UnsupportedTemplate);
                }
                spans.push(a..i)
            }
            Event::Eof => break,
            Event::Text(_) | Event::GeneralRef(_) => {}
            _ if start.is_some() => return Err(E::UnsupportedTemplate),
            _ => {}
        }
    }
    Ok(spans)
}

/// A report template is accepted only when all markup between slots matches
/// and the unchanged package parts are the same. Preserve personal comments.
pub(super) fn fill(mut template: Parts, new: &Parts) -> Result<Parts> {
    if template.keys().ne(new.keys())
        || template
            .iter()
            .any(|(k, v)| k != MAIN && k != "word/comments.xml" && v != &new[k])
    {
        return Err(E::UnsupportedTemplate);
    }
    let base = &template[MAIN];
    let next = &new[MAIN];
    let (old, replacements) = (ranges(base)?, ranges(next)?);
    if old.len() != replacements.len() {
        return Err(E::UnsupportedTemplate);
    }
    let mut bytes = Vec::new();
    let mut from = 0;
    for (range, replace) in old.into_iter().zip(replacements) {
        bytes.extend_from_slice(&base[from..range.start]);
        bytes.extend_from_slice(&next[replace]);
        from = range.end;
    }
    bytes.extend_from_slice(&base[from..]);
    if &bytes != next {
        return Err(E::UnsupportedTemplate);
    }
    template.insert(MAIN.into(), bytes);
    Ok(template)
}

pub(crate) fn eligible(parts: &Parts) -> Result<Vec<Section>> {
    let main = &parts[MAIN];
    let root = xml(main)?;
    let styles = xml(&parts["word/styles.xml"])?;
    if ["vanish", "webHidden", "specVanish"]
        .iter()
        .any(|s| !styles.all(s).is_empty())
    {
        return Err(E::UnsupportedTemplate);
    }
    let body = root.child("body").ok_or(E::UnavailablePart)?;
    let slots = ranges(main)?;
    if !root.is("document")
        || slots.len() != root.all("t").len()
        || slots.len() != body.all("t").len()
    {
        return Err(E::UnsupportedTemplate);
    }
    let mut index = 0;
    let mut offset = 0;
    let mut choices = Vec::new();
    for p in body.kids() {
        let cursor = offset;
        let count = p.all("t").len();
        offset += count;
        if !p.is("p") {
            continue;
        }
        index += 1;
        if count != 1
            || p.kids().any(|c| !matches!(c.name(), "pPr" | "r"))
            || p.kids().filter(|v| v.is("r")).count() != 1
        {
            continue;
        }
        let Some(run) = p.child("r") else { continue };
        if run.kids().any(|v| !matches!(v.name(), "rPr" | "t"))
            || run.child("t").is_none()
            || [
                "specVanish",
                "webHidden",
                "vanish",
                "framePr",
                "pPrChange",
                "rPrChange",
            ]
            .iter()
            .any(|s| !p.all(s).is_empty())
        {
            continue;
        }
        let mut hidden = false;
        let text = p.visible(&mut hidden);
        if !hidden && fits(&text, 4000) {
            choices.push(Section {
                index,
                text,
                range: slots.get(cursor).ok_or(E::UnavailablePart)?.clone(),
            })
        }
        if choices.len() > 2400 {
            return Err(E::Layout);
        }
    }
    if offset != slots.len() {
        return Err(E::UnsupportedTemplate);
    }
    Ok(choices)
}
pub fn sections(bytes: &[u8]) -> Result<Vec<Section>> {
    eligible(&open(bytes)?)
}

pub fn patch_paragraph(bytes: &[u8], patch: &WordPatch) -> Result<Vec<u8>> {
    let mut parts = open(bytes)?;
    let before = eligible(&parts)?;
    let selected = before
        .iter()
        .find(|v| v.index == patch.index && v.text == patch.before)
        .ok_or(E::InvalidPatch)?;
    if !fits(&patch.after, 4000) || patch.before == patch.after {
        return Err(E::InvalidPatch);
    }
    let main = parts.get_mut(MAIN).ok_or(E::UnsupportedTemplate)?;
    main.splice(selected.range.clone(), escape(&patch.after).bytes());
    let output = write(&parts).ok_or(E::CheckedCopy)?;
    let fresh = open(&output)?;
    if fresh != parts {
        return Err(E::CheckedCopy);
    }
    let after = eligible(&fresh)?;
    if after.len() != before.len()
        || before.iter().zip(&after).any(|(a, b)| {
            a.index != b.index
                || b.text
                    != if a.index == patch.index {
                        &patch.after
                    } else {
                        &a.text
                    }
                    .as_str()
        })
    {
        return Err(E::CheckedCopy);
    }
    Ok(output)
}
