//! The library holds a declarative design, never a window, an executable
//! instruction, or an observation. Only the current job owns its bindings.
use super::*;
use crate::desktop_widget::KEYS;
use crate::widget_rules::{Reaction, Rule, When};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Error {
    Invalid,
    Conflict,
    Missing,
    Storage,
    Blocked,
    Limit,
    Unknown,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    Percent,
    Stage,
    Time,
    Number,
    Cpu,
    Memory,
    Disk,
    Gpu,
    Headline,
    Details,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Profile {
    Work,
    Play,
    Call,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Button {
    None,
    Journal,
    Source,
    Trial,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Line,
    Gauge,
    Card,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Design {
    pub source: String,
    pub name: String,
    pub fields: BTreeSet<Field>,
    pub display: u8,
    pub pinned: bool,
    pub size: String,
    pub format: Format,
    pub rule: Option<Rule>,
    pub button: Button,
    pub collapse: bool,
}
pub fn allowed(source: &str) -> &'static [Field] {
    use Field::*;
    match source {
        "region" => &[Percent, Stage, Time, Number],
        "load" => &[Cpu, Memory, Disk, Gpu],
        "runs" => &[Headline, Details, Percent, Stage],
        _ => &[Headline, Details],
    }
}
impl Design {
    pub fn new(source: &str, name: &str) -> Result<Self, Error> {
        let fields = match source {
            "region" => [Field::Percent, Field::Stage, Field::Time].into(),
            "load" => [Field::Cpu, Field::Memory].into(),
            _ => allowed(source).iter().copied().collect(),
        };
        let rule = match source {
            "region" | "runs" => Some(Rule::new(When::Error)),
            "load" => Some(Rule {
                metric: Field::Cpu,
                hold: 120,
                ..Rule::new(When::Above)
            }),
            _ => None,
        }
        .map(|r| Rule {
            enabled: false,
            ..r
        });
        Self {
            source: source.into(),
            name: name.trim().into(),
            fields,
            display: 1,
            pinned: false,
            size: "M".into(),
            format: Format::Card,
            rule,
            button: Button::None,
            collapse: false,
        }
        .validate()
    }
    pub fn renamed(&self, name: &str) -> Result<Self, Error> {
        Self {
            name: name.trim().to_owned(),
            ..self.clone()
        }
        .validate()
    }
    pub fn valid(&self) -> bool {
        let source = &*self.source;
        KEYS.contains(&source)
            && !self.name.trim().is_empty()
            && self.name.trim() == self.name
            && self.name.chars().count() <= 48
            && self
                .name
                .chars()
                .all(|c| c.is_alphanumeric() || " +-_,.()&/·—–№%#".contains(c))
            && matches!(self.size.as_str(), "S" | "M" | "L")
            && (1..=64).contains(&self.display)
            && !self.fields.is_empty()
            && self.fields.iter().all(|f| allowed(source).contains(f))
            && (self.button != Button::Trial || self.rule.is_some())
            && (!self.collapse || matches!(source, "runs" | "region"))
            && (self.format != Format::Gauge
                || self
                    .fields
                    .iter()
                    .any(|v| !matches!(v, Field::Headline | Field::Details | Field::Stage)))
            && match &self.rule {
                Some(r) => {
                    r.valid()
                        && matches!(source, "region" | "runs" | "load")
                        && (source != "load" || matches!(r.when, When::Missing | When::Above))
                        && (r.when != When::Above || allowed(source).contains(&r.metric))
                }
                None => !matches!(source, "region" | "runs" | "load"),
            }
    }
    pub fn validate(self) -> Result<Self, Error> {
        if self.valid() {
            Ok(self)
        } else {
            Err(Error::Invalid)
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Patch {
    pub name: Option<String>,
    pub fields: Option<BTreeSet<Field>>,
    pub add: BTreeSet<Field>,
    pub remove: BTreeSet<Field>,
    pub display: Option<u8>,
    pub pinned: Option<bool>,
    pub size: Option<String>,
    pub format: Option<Format>,
    pub button: Option<Button>,
    pub collapse: Option<bool>,
    pub rule: Option<Rule>,
    pub copy: Option<Profile>,
}
impl Patch {
    pub fn observed(field: Field) -> Self {
        Self {
            add: [field].into(),
            ..Self::default()
        }
    }
}
#[derive(Debug, Clone, Serialize)]
pub struct Draft {
    pub design: Design,
    pub changed: Vec<&'static str>,
    pub copy: Option<Profile>,
}
pub fn apply_widget_edit(base: &Design, patch: Patch) -> Result<Draft, Error> {
    let mut d = base.clone();
    let mut changed = vec![];
    if !patch.add.is_disjoint(&patch.remove) {
        return Err(Error::Invalid);
    }
    if let Some(fields) = patch.fields {
        d.fields = fields
    }
    d.fields.extend(patch.add);
    d.fields.retain(|f| !patch.remove.contains(f));
    if d.fields != base.fields {
        changed.push("fields")
    }
    macro_rules! change{
        ($($k:ident),+)=>{$(
            if let Some(v)=patch.$k{
                d.$k=v;
                if d.$k!=base.$k{changed.push(stringify!($k))}
            }
        )+};
    }
    change!(name, display, pinned, size, format, button, collapse);
    if let Some(rule) = patch.rule {
        if Some(rule) != base.rule {
            changed.push("rule")
        }
        d.rule = Some(rule)
    }
    if patch.copy.is_some() {
        changed.push("profile")
    }
    Ok(Draft {
        design: d.validate()?,
        changed,
        copy: patch.copy,
    })
}

/// Restricted vocabulary of complete clauses, interpreted only inside the
/// editor. There is no fallback to the assistant's general action router.
pub fn interpret(text: &str) -> Option<Patch> {
    if text.len() > 1200 {
        return None;
    }
    let s = text.to_lowercase().replace('ё', "е").replace(',', " ");
    let norm = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let input = norm
        .strip_prefix("мика ")
        .or_else(|| norm.strip_prefix("mika "))
        .unwrap_or(&norm);
    let mut edit = Patch::default();
    let mut seen = false;
    for mut clause in input
        .split(['.', '!', ';'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        seen = true;
        for (end, n) in [
            ("на втором мониторе", 2),
            ("на первом мониторе", 1),
            ("on display two", 2),
            ("on display one", 1),
        ] {
            if let Some(what) = clause.strip_suffix(end) {
                edit.display = Some(n);
                edit.pinned = Some(true);
                clause = what.trim()
            }
        }
        use Field::*;
        match clause {
            "" | "видишь индикатор экспорта?" => (),
            "оставь процент и этап"
            | "выведи прогресс"
            | "покажи прогресс"
            | "show progress"
            | "keep percent and stage" => edit.fields = Some([Percent, Stage].into()),
            "оставь только процент" | "оставь процент" | "keep only percent" => {
                edit.fields = Some([Percent].into())
            }
            "убери время" | "hide time" => {
                edit.remove.insert(Time);
            }
            "кнопку замени на журнал" | "покажи кнопку журнала" | "use journal button" => {
                edit.button = Some(Button::Journal)
            }
            // TinyASR may mark the second imperative as a button title.
            // Do not strip quotes globally: a quoted instruction is data.
            "убери время кнопку замени на журнал"
            | "убери время кнопку «замени на журнал»"
            | "hide time and use journal button" => {
                edit.remove.insert(Time);
                edit.button = Some(Button::Journal)
            }
            "убери кнопку" | "remove button" => edit.button = Some(Button::None),
            "вместо времени выведи номер задания" | "replace time with job number" =>
            {
                edit.remove.insert(Time);
                edit.add.insert(Number);
            }
            "если будет ошибка скажи один раз"
            | "предупреди только при ошибке"
            | "alert only on error"
            | "say it once on error" => {
                edit.rule = Some(Rule {
                    reaction: Reaction::Speak,
                    ..Rule::new(When::Error)
                })
            }
            "выведи прогресс и предупреди только при ошибке"
            | "show progress and alert only on error" => {
                edit.fields = Some([Percent, Stage].into());
                edit.rule = Some(Rule {
                    reaction: Reaction::Speak,
                    ..Rule::new(When::Error)
                });
            }
            "при успехе просто свернись" | "свернись при успехе" | "collapse on success" => {
                edit.collapse = Some(true)
            }
            "сохрани еще один вариант для звонков" | "copy for calls" => {
                edit.copy = Some(Profile::Call)
            }
            "покажи строкой" | "one line" => edit.format = Some(Format::Line),
            "покажи шкалу" | "show gauge" => edit.format = Some(Format::Gauge),
            "покажи карточкой" | "show card" => edit.format = Some(Format::Card),
            _ => return None,
        }
    }
    seen.then_some(edit)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub id: u64,
    pub profile: Profile,
    pub design: Design,
    pub active: bool,
}
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Library {
    pub revision: u64,
    pub entries: Vec<Entry>,
}

impl Library {
    /// A requested monitor disappearing must not expose the same projection
    /// on a different monitor. Passing an empty set hides that native pin.
    pub fn screens<'a>(
        &self,
        key: &str,
        profile: Profile,
        screens: &'a [crate::desktop_widget::Screen],
    ) -> &'a [crate::desktop_widget::Screen] {
        let Some(e) = self.active(key, profile).filter(|e| e.design.pinned) else {
            return screens;
        };
        let end = usize::from(e.design.display);
        screens.get(end.saturating_sub(1)..end).unwrap_or_default()
    }
    pub fn is_empty(&self) -> bool {
        self.revision == 0 && self.entries.is_empty()
    }
    pub fn valid(&self) -> bool {
        let mut ids = BTreeSet::new();
        self.entries.len() <= 128
            && self.entries.iter().all(|e| {
                e.id > 0
                    && e.id <= self.revision
                    && ids.insert(e.id)
                    && e.design.valid()
                    && (!e.active || self.active(&e.design.source, e.profile) == Some(e))
            })
    }
    pub fn design(&self, id: u64) -> Option<&Design> {
        self.entries.iter().find(|e| e.id == id).map(|e| &e.design)
    }
    pub fn active(&self, source: &str, profile: Profile) -> Option<&Entry> {
        self.entries
            .iter()
            .find(|e| e.active && source == e.design.source && e.profile == profile)
    }
    fn check(&self, revision: u64) -> Result<u64, Error> {
        if !self.valid() {
            return Err(Error::Invalid);
        }
        if self.revision != revision {
            return Err(Error::Conflict);
        }
        if self.revision >= 9_007_199_254_740_991 {
            return Err(Error::Limit);
        }
        Ok(self.revision + 1)
    }
    pub fn save(
        &mut self,
        revision: u64,
        id: Option<u64>,
        profile: Profile,
        design: Design,
    ) -> Result<u64, Error> {
        let next = self.check(revision)?;
        let design = design.validate()?;
        if let Some(id) = id {
            if self.design(id).ok_or(Error::Missing)?.source != design.source {
                return Err(Error::Invalid);
            }
            self.entries.retain(|e| e.id != id);
        } else if self.entries.len() >= 128 {
            return Err(Error::Limit);
        }
        let id = id.unwrap_or(next);
        for e in &mut self.entries {
            if e.profile == profile && e.design.source == design.source {
                e.active = false
            }
        }
        self.entries.push(Entry {
            id,
            design,
            profile,
            active: true,
        });
        self.revision = next;
        Ok(id)
    }
    pub fn remove(&mut self, revision: u64, id: u64) -> Result<(), Error> {
        let next = self.check(revision)?;
        self.design(id).ok_or(Error::Missing)?;
        self.entries.retain(|e| e.id != id);
        self.revision = next;
        Ok(())
    }
    pub fn toggle(&mut self, revision: u64, id: u64) -> Result<(), Error> {
        let next = self.check(revision)?;
        let target = self
            .entries
            .iter()
            .find(|e| e.id == id)
            .ok_or(Error::Missing)?
            .clone();
        for e in &mut self.entries {
            if e.profile == target.profile && e.design.source == target.design.source {
                e.active = !target.active && e.id == id;
            }
        }
        self.revision = next;
        Ok(())
    }
}
