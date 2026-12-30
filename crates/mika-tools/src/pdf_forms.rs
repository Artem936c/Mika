//! A field holds a value. A widget puts that field on a particular page.
//! A flat label is page content and never enters the field tree.
use crate::{
    page_layout::pdf::Pdf,
    papers::Error,
    pdf_pages::{Bounds, Result, Sheet},
};
use lopdf::{decode_text_string, Dictionary, Document, Object, ObjectId};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

mod appearance;
mod write;
pub(crate) use appearance::{verify_appearances, Ink};
pub(crate) use write::write;
mod read;
pub(crate) use read::{for_removal, read};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Text,
    Check,
    Radio,
    Choice,
}
impl Kind {
    pub fn button(self) -> bool {
        matches!(self, Self::Check | Self::Radio)
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OptionValue {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Widget {
    #[serde(skip)]
    id: ObjectId,
    pub page: u32,
    pub area: [u16; 4],
    #[serde(skip)]
    pub(crate) rect: Bounds,
    #[serde(skip)]
    state: String,
}

// A fresh copy has new object identifiers and page references.
impl PartialEq for Widget {
    fn eq(&self, other: &Self) -> bool {
        self.page == other.page
            && self.area == other.area
            && self.rect == other.rect
            && self.state == other.state
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Field {
    pub name: String,
    pub kind: Kind,
    pub required: bool,
    pub readonly: bool,
    pub limit: usize,
    pub value: String,
    pub options: Vec<OptionValue>,
    pub widgets: Vec<Widget>,
    #[serde(skip)]
    path: Vec<String>,
    #[serde(skip)]
    flags: i64,
}

/// Single-line controls only. Directional override characters would make
/// the value seen in a prompt differ from its stored sequence.
pub(super) fn plain(s: &str, max: usize) -> bool {
    s.chars().count() <= max
        && !s.chars().any(|c| {
            c.is_control()
                || matches!(c,'\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{fffd}')
        })
}
impl Field {
    pub(crate) fn set(&mut self, value: &str) -> Result<()> {
        if !plain(value, self.limit) || self.readonly && value != self.value {
            return Err(Error::PdfValue);
        }
        self.value = value.to_owned();
        Ok(())
    }
    fn valid_value(&self) -> bool {
        if !plain(&self.value, self.limit) {
            return false;
        }
        match self.kind {
            Kind::Text => true,
            Kind::Check | Kind::Radio if self.value == "Off" => true,
            Kind::Choice if self.value.is_empty() => true,
            _ => self.options.iter().any(|o| o.value == self.value),
        }
    }
    pub(crate) fn validate(&self) -> Result<()> {
        if self.required
            && (self.value.trim().is_empty() || self.kind.button() && self.value == "Off")
        {
            return Err(Error::PdfRequired);
        }
        self.valid_value().then_some(()).ok_or(Error::PdfValue)
    }
    pub(crate) fn label(&self) -> &str {
        self.options
            .iter()
            .find(|option| option.value == self.value)
            .map_or(&self.value, |o| &o.label)
    }
}

/// Both a single input and the combined result have one budget. Repeating
/// an indirect /Opt array must not multiply a tiny input into a huge view.
#[derive(Default)]
pub(crate) struct Inventory {
    names: BTreeSet<String>,
    groups: BTreeSet<String>,
    options: usize,
    widgets: usize,
    bytes: usize,
}
impl Inventory {
    pub(crate) fn include(&mut self, field: &Field) -> Result<()> {
        let key = field.name.to_lowercase();
        if self.groups.contains(&key) || !self.names.insert(key.clone()) {
            return Err(Error::PdfCollision);
        }
        for (end, _) in key.match_indices('.') {
            if self.names.contains(&key[..end]) {
                return Err(Error::PdfCollision);
            }
            self.groups.insert(key[..end].to_owned());
        }
        self.widgets += field.widgets.len();
        self.options += field.options.len();
        self.bytes += field.name.len() + field.value.len();
        for item in &field.options {
            self.bytes += item.label.len() + item.value.len();
        }
        if self.widgets > 512 || self.options > 1024 || self.bytes > 512 * 1024 {
            return Err(Error::PdfLimit);
        }
        Ok(())
    }
}
