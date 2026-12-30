//! Bounded OOXML parts. Namespaces may use different prefixes, attributes
//! stay qualified where needed (presentation slide id vs. relationship id).
use super::Skip;
use quick_xml::{escape::unescape, events::Event, Reader};

#[derive(Default)]
pub(crate) struct Node {
    name: String,
    attrs: Vec<(String, String)>,
    pub text: String,
    // Preserve the order of direct text and child spans in ODF paragraphs.
    pub parent_text_offset: usize,
    children: Vec<Node>,
}

impl Node {
    pub fn attributes(&self) -> impl Iterator<Item = (&str, &str)> {
        self.attrs.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn is(&self, name: &str) -> bool {
        self.name == name
    }
    pub fn attr(&self, key: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
    pub fn local_attr(&self, key: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find_map(|(k, v)| (k.rsplit(':').next() == Some(key)).then_some(v.as_str()))
    }
    pub fn relation(&self) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k.ends_with(":id"))
            .map(|(_, v)| v.as_str())
    }
    pub fn flag(&self, key: &str) -> bool {
        matches!(self.attr(key), Some("true" | "1" | "on" | "yes"))
    }
    pub fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|n| n.is(name))
    }
    pub fn kids(&self) -> impl Iterator<Item = &Node> {
        self.children.iter()
    }
    pub fn all(&self, name: &str) -> Vec<&Node> {
        let mut result = Vec::new();
        self.collect(name, &mut result);
        result
    }
    fn collect<'a>(&'a self, name: &str, out: &mut Vec<&'a Node>) {
        if self.name == name {
            out.push(self);
            return;
        }
        for kid in &self.children {
            kid.collect(name, out);
        }
    }

    /// Render only display text. Never include fields, instructions,
    /// phonetic hints, tracked deletions, hidden runs or speaker notes.
    pub fn visible(&self, hidden: &mut bool) -> String {
        self.styled_text(hidden, &std::collections::HashSet::new())
    }
    pub fn styled_text(
        &self,
        hidden: &mut bool,
        styles: &std::collections::HashSet<String>,
    ) -> String {
        let mut body = String::new();
        self.append(&mut body, hidden, styles);
        body
    }
    fn append(
        &self,
        out: &mut String,
        hidden: &mut bool,
        styles: &std::collections::HashSet<String>,
    ) {
        if [("pPr", "pStyle"), ("rPr", "rStyle")].iter().any(|(p, s)| {
            self.child(p)
                .and_then(|n| n.child(s))
                .and_then(|v| v.local_attr("val"))
                .is_some_and(|id| styles.contains(id))
        }) {
            *hidden = true;
            return;
        }
        match self.name.as_str() {
            "rPh" | "phoneticPr" | "instrText" | "delText" | "extLst" | "pPr" | "rPr" | "notes" => {
                return
            }
            "del" | "moveFrom" | "fldSimple" | "txbxContent" => {
                *hidden = true;
                return;
            }
            "r" if self
                .child("rPr")
                .is_some_and(|r| r.child("vanish").is_some() || r.child("webHidden").is_some()) =>
            {
                *hidden = true;
                return;
            }
            "t" => out.push_str(&self.text),
            "tab" => out.push('\t'),
            "br" | "cr" => out.push('\n'),
            _ => {}
        }
        for kid in &self.children {
            kid.append(out, hidden, styles);
        }
    }
}

pub(crate) fn parse(bytes: &[u8]) -> Result<Node, Skip> {
    let text = std::str::from_utf8(bytes).map_err(|_| Skip::Unreadable)?;
    let mut r = Reader::from_str(text.trim_start_matches('\u{feff}'));
    r.config_mut().expand_empty_elements = true;
    let mut stack = vec![Node::default()];
    let mut count = 0;
    loop {
        match r.read_event().map_err(|_| Skip::Unreadable)? {
            Event::Start(tag) => {
                count += 1;
                if stack.len() > 64 || count > 250_000 {
                    return Err(Skip::UnitLimit);
                }
                let mut node = Node {
                    name: tag.local_name().as_ref().to_owned(),
                    parent_text_offset: stack.last().ok_or(Skip::Unreadable)?.text.len(),
                    ..Node::default()
                };
                for a in tag.attributes() {
                    let a = a.map_err(|_| Skip::Unreadable)?;
                    if node.attrs.len() >= 128 {
                        return Err(Skip::UnitLimit);
                    }
                    let value = unescape(&a.value)
                        .map_err(|_| Skip::Unreadable)?
                        .into_owned();
                    node.attrs.push((a.key.0.to_owned(), value));
                }
                stack.push(node);
            }
            Event::End(_) => {
                let node = stack.pop().ok_or(Skip::Unreadable)?;
                stack
                    .last_mut()
                    .ok_or(Skip::Unreadable)?
                    .children
                    .push(node);
            }
            Event::Text(t) => stack.last_mut().ok_or(Skip::Unreadable)?.text.push_str(&t),
            Event::CData(t) => stack.last_mut().ok_or(Skip::Unreadable)?.text.push_str(&t),
            Event::GeneralRef(reference) => {
                let raw = format!("&{};", &*reference);
                let value = unescape(&raw).map_err(|_| Skip::Unreadable)?;
                stack
                    .last_mut()
                    .ok_or(Skip::Unreadable)?
                    .text
                    .push_str(&value);
            }
            Event::DocType(_) => return Err(Skip::Protected),
            Event::Eof => break,
            _ => {}
        }
    }
    if stack.len() != 1 || stack[0].children.len() != 1 || !stack[0].text.trim().is_empty() {
        return Err(Skip::Unreadable);
    }
    stack[0].children.pop().ok_or(Skip::Unreadable)
}
