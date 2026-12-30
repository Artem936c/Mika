//! Transfer a narrow set of direct run properties. Canonical output does
//! not include any donor namespaces, element names, relationships or styles.
use super::*;
use quick_xml::{events::Event, Reader};
use std::collections::BTreeMap;

#[derive(Clone, Default, PartialEq, Eq, Serialize)]
pub struct Format {
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub half_points: Option<u16>,
}
impl Format {
    pub(super) fn parse(fragment: &[u8]) -> Option<Self> {
        let mut format = Self::default();
        if fragment.is_empty() {
            return Some(format);
        }
        let mut reader = Reader::from_reader(fragment);
        let mut opened = false;
        loop {
            match reader.read_event().ok()? {
                Event::Start(t)
                    if t.name().as_ref() == "w:rPr"
                        && t.attributes().next().is_none()
                        && !opened =>
                {
                    opened = true
                }
                Event::Empty(t)
                    if t.name().as_ref() == "w:rPr"
                        && t.attributes().next().is_none()
                        && !opened =>
                {
                    return Some(format)
                }
                Event::Empty(t) if opened => {
                    let mut attributes = t.attributes();
                    let attribute = attributes.next().transpose().ok()?;
                    if attributes.next().is_some()
                        || attribute
                            .as_ref()
                            .is_some_and(|a| a.key.as_ref() != "w:val")
                    {
                        return None;
                    }
                    let value = attribute.as_ref().map(|a| a.value.as_ref());
                    let flag = || match value? {
                        "true" | "1" | "on" => Some(true),
                        "false" | "0" | "off" => Some(false),
                        _ => None,
                    };
                    match t.name().as_ref() {
                        "w:b" if format.bold.is_none() => {
                            format.bold = Some(if value.is_none() { true } else { flag()? })
                        }
                        "w:i" if format.italic.is_none() => {
                            format.italic = Some(if value.is_none() { true } else { flag()? })
                        }
                        "w:u" if format.underline.is_none() => {
                            format.underline = Some(match value? {
                                "single" => true,
                                "none" => false,
                                _ => return None,
                            })
                        }
                        "w:sz" if format.half_points.is_none() => {
                            let size = value?.parse().ok()?;
                            if !(12..=144).contains(&size) {
                                return None;
                            }
                            format.half_points = Some(size);
                        }
                        _ => return None,
                    }
                }
                Event::Text(t) if t.as_ref().trim().is_empty() => {}
                Event::End(t) if t.name().as_ref() == "w:rPr" && opened => return Some(format),
                _ => return None,
            }
        }
    }
    pub(super) fn xml(&self) -> String {
        let mut props = String::new();
        for (key, value) in [("b", self.bold), ("i", self.italic)] {
            if let Some(on) = value {
                let attr = if on { "" } else { r#" w:val="0""# };
                props.push_str(&format!("<w:{key}{attr}/>"));
            }
        }
        if let Some(size) = self.half_points {
            props.push_str(&format!(r#"<w:sz w:val="{size}"/>"#));
        }
        if let Some(value) = self.underline {
            let kind = if value { "single" } else { "none" };
            props.push_str(&format!(r#"<w:u w:val="{kind}"/>"#));
        }
        if props.is_empty() {
            props
        } else {
            format!("<w:rPr>{props}</w:rPr>")
        }
    }
}
#[derive(Default)]
struct Run {
    properties: Option<Range<usize>>,
    text: Option<Range<usize>>,
    unsupported: bool,
}

/// Derive the insertion point from the containing run, never a substring.
pub(super) fn ranges(body: &[u8]) -> Result<BTreeMap<usize, Range<usize>>> {
    let mut reader = Reader::from_reader(body);
    let mut runs = BTreeMap::new();
    let mut run: Option<Run> = None;
    let mut start = None;
    loop {
        let pos = reader.buffer_position() as usize;
        let event = reader.read_event().map_err(|_| Error::Unsupported)?;
        let end = reader.buffer_position() as usize;
        match event {
            Event::Start(e) if e.name().as_ref() == "w:r" => {
                if run.is_some() {
                    return Err(Error::Unsupported);
                }
                run = Some(Run::default());
                start = None;
            }
            Event::End(e) if e.name().as_ref() == "w:r" => {
                let r = run.take().ok_or(Error::Unsupported)?;
                if let Some(t) = r.text.filter(|_| !r.unsupported) {
                    let p = r.properties.unwrap_or(t.start..t.start);
                    if p.end <= t.start {
                        runs.insert(t.end, p);
                    }
                }
            }
            Event::Start(e) if e.name().as_ref() == "w:rPr" => start = Some(pos),
            Event::End(e) if e.name().as_ref() == "w:rPr" => {
                if let Some(r) = &mut run {
                    let Some(from) = start.take() else {
                        return Err(Error::Unsupported);
                    };
                    r.unsupported |= r.properties.replace(from..end).is_some();
                }
            }
            Event::Empty(e) if e.name().as_ref() == "w:rPr" => {
                if let Some(r) = &mut run {
                    r.unsupported |= r.properties.replace(pos..end).is_some();
                }
            }
            Event::Start(e) if e.name().as_ref() == "w:t" => {
                if let Some(r) = &mut run {
                    r.unsupported |= r.text.replace(pos..end).is_some();
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(runs)
}
