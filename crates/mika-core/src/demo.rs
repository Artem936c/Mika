//! An explicitly armed, read-only demonstration. Never accepts a mouse
//! position, key, string value or control name as a replayable parameter.
mod activity;
use crate::work_order::{Scope, Stamp, WindowSource, WorkOrders};
pub use activity::{Activity, Permit};
use serde::{Deserialize, Serialize};
#[cfg(test)]
mod tests;

pub const MAX_STEPS: usize = 120;
pub const MAX_WINDOWS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Button,
    Menu,
    Tab,
    Item,
    Checkbox,
    Edit,
    Document,
    Other,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    Open,
    Save,
    SaveCopy,
    Export,
    Check,
    Next,
    Folder,
    FileName,
    Month,
    Copy,
    Paste,
    Close,
    Print,
    Filter,
    Apply,
    Cancel,
    Search,
    Refresh,
    New,
    Unknown,
}
impl Target {
    /// Only these known meanings can go into a draft. The source may be
    /// a button label or an accessible action ID. Never read the edit value.
    pub fn from_label(name: &str) -> Self {
        if name.len() > 144 || name.chars().any(char::is_control) {
            return Self::Unknown;
        }
        match name
            .trim()
            .trim_end_matches(['.', '…', ':'])
            .replace('&', "")
            .trim()
            .to_lowercase()
            .as_str()
        {
            "open" | "открыть" | "открыть файл" | "open file" => Self::Open,
            "save" | "сохранить" => Self::Save,
            "save as" | "save a copy" | "сохранить как" | "сохранить копию" => {
                Self::SaveCopy
            }
            "export" | "экспорт" | "экспортировать" => Self::Export,
            "check" | "check now" | "validate" | "проверить" | "проверка" => {
                Self::Check
            }
            "next" | "далее" | "вперёд" | "вперед" => Self::Next,
            "folder" | "папка" | "папка назначения" | "directory" => {
                Self::Folder
            }
            "file name" | "имя файла" | "filename" | "filenamecontrolhost" => {
                Self::FileName
            }
            "month" | "месяц" | "январь" | "февраль" | "март" | "апрель" | "май" | "июнь"
            | "июль" | "август" | "сентябрь" | "октябрь" | "ноябрь" | "декабрь" | "january"
            | "february" | "march" | "april" | "may" | "june" | "july" | "august" | "september"
            | "october" | "november" | "december" => Self::Month,
            "copy" | "копировать" => Self::Copy,
            "paste" | "вставить" => Self::Paste,
            "close" | "закрыть" => Self::Close,
            "print" | "печать" => Self::Print,
            "filter" | "фильтр" => Self::Filter,
            "ok" | "ок" | "применить" | "apply" => Self::Apply,
            "cancel" | "отмена" => Self::Cancel,
            "search" | "поиск" | "find" | "найти" => Self::Search,
            "refresh" | "обновить" => Self::Refresh,
            "new" | "создать" => Self::New,
            _ => Self::Unknown,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Press,
    Choose,
    Toggle,
    Fill,
    Move,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    Parameter,
    Selection,
    State,
    Dialog,
    Output,
    Ask,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Waiting,
    Watching,
    Outside,
    Paused,
    Replaced,
    Full,
    Stopped,
}
pub struct ObservedInput {
    pub window: WindowSource,
    pub role: Role,
    pub target: Target,
    pub action: Action,
    pub protected: bool,
    pub injected: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DemoStep {
    pub slot: u8,
    pub role: Role,
    pub action: Action,
    pub target: Target,
    pub effect: Effect,
}

impl DemoStep {
    pub fn unclear(&self) -> bool {
        self.target == Target::Unknown || self.effect == Effect::Ask
    }
}
/// Window identity persists across display changes.
pub fn same_source(a: &WindowSource, b: &WindowSource) -> bool {
    a.id == b.id && a.process.eq_ignore_ascii_case(&b.process) && a.title == b.title
}
pub fn record_demo(scope: &Scope, event: ObservedInput) -> Option<DemoStep> {
    if event.injected || event.protected || event.action == Action::Move {
        return None;
    }
    let slot = scope
        .demo
        .iter()
        .position(|w| same_source(w, &event.window))? as u8
        + 1;
    let ObservedInput {
        role,
        action,
        target,
        ..
    } = event;
    typed_step(slot, role, action, target)
}
pub fn typed_step(slot: u8, role: Role, action: Action, target: Target) -> Option<DemoStep> {
    if !(1..=MAX_WINDOWS as u8).contains(&slot) {
        return None;
    }
    let effect = match (role, action) {
        (Role::Edit | Role::Document, Action::Fill) => Effect::Parameter,
        (Role::Tab | Role::Item, Action::Choose) => Effect::Selection,
        (Role::Checkbox, Action::Toggle) => Effect::State,
        (Role::Button | Role::Menu, Action::Press) => match target {
            Target::Save | Target::Export => Effect::Output,
            Target::Open | Target::SaveCopy | Target::Print | Target::New => Effect::Dialog,
            _ => Effect::Ask,
        },
        _ => return None,
    };
    Some(DemoStep {
        slot,
        role,
        action,
        target,
        effect,
    })
}

pub struct Recorder {
    orders: WorkOrders,
    stamp: Stamp,
    mode: Status,
    active: Option<u8>,
    steps: Vec<DemoStep>,
    repeat: Option<usize>,
    editing: bool,
}
impl Recorder {
    pub fn start(orders: WorkOrders, stamp: Stamp, windows: Vec<WindowSource>) -> Option<Self> {
        if windows.is_empty()
            || windows.len() > MAX_WINDOWS
            || windows.iter().enumerate().any(|(i, w)| {
                w.id.handle == 0
                    || w.id.pid == 0
                    || w.id.started == 0
                    || w.title.trim().is_empty()
                    || w.process.trim().is_empty()
                    || w.display[2] <= 0
                    || w.display[3] <= 0
                    || !crate::gate::permits_window(w.id)
                    || windows[..i]
                        .iter()
                        .any(|prev| prev.id.handle == w.id.handle)
            })
            || !orders.claim_control(stamp)
        {
            return None;
        }
        if !orders.update(stamp, |e| {
            if !e.scope.windows.is_empty()
                || e.scope.field.is_some()
                || !e.scope.demo.is_empty()
                || e.scope.focus
                || e.shared.is_some()
                || !e.scope.documents.is_empty()
                || !e.scope.inbox.is_empty()
            {
                return false;
            }
            e.scope.demo = windows;
            true
        }) {
            return None;
        }
        Some(Self {
            orders,
            stamp,
            mode: Status::Waiting,
            active: None,
            steps: vec![],
            repeat: None,
            editing: false,
        })
    }
    pub fn steps(&self) -> &[DemoStep] {
        &self.steps
    }
    pub fn status(&self) -> Status {
        if self
            .orders
            .state
            .lock()
            .entries
            .iter()
            .any(|e| e.accepts(self.stamp))
        {
            self.mode
        } else {
            Status::Stopped
        }
    }
    pub fn active(&self) -> Option<u8> {
        if self.status() == Status::Watching {
            self.active
        } else {
            None
        }
    }
    pub fn repeating(&self) -> Option<usize> {
        self.repeat
    }
    pub fn enter(&mut self, foreground: Option<&WindowSource>) -> Status {
        if !matches!(self.status(), Status::Watching | Status::Waiting) {
            return self.status();
        }
        let state = self.orders.state.lock();
        let Some(entry) = state.entries.iter().find(|e| e.accepts(self.stamp)) else {
            return Status::Stopped;
        };
        let mut slot = None;
        if let Some(w) = foreground {
            if let Some((i, old)) = entry
                .scope
                .demo
                .iter()
                .enumerate()
                .find(|(_, old)| old.id.handle == w.id.handle)
            {
                if !same_source(old, w) {
                    self.mode = Status::Replaced;
                    self.active = None;
                    return self.mode;
                }
                slot = Some(i as u8 + 1);
            }
        }
        self.mode = if slot.is_some() {
            Status::Watching
        } else if self.mode == Status::Waiting {
            Status::Waiting
        } else {
            Status::Outside
        };
        if self.active != slot {
            self.editing = false;
        }
        self.active = slot;
        self.mode
    }
    pub fn pause(&mut self) -> bool {
        if !matches!(
            self.status(),
            Status::Watching | Status::Waiting | Status::Outside
        ) {
            return false;
        }
        self.active = None;
        self.mode = Status::Paused;
        true
    }
    pub fn resume(&mut self) -> bool {
        if !matches!(self.status(), Status::Outside | Status::Paused) {
            return false;
        }
        self.active = None;
        self.mode = Status::Waiting;
        true
    }
    pub fn repeat(&mut self, index: usize) -> bool {
        if index >= self.steps.len() || matches!(self.status(), Status::Stopped | Status::Replaced)
        {
            return false;
        }
        self.repeat = Some(index);
        self.mode = Status::Waiting;
        self.active = None;
        true
    }
    pub fn remove(&mut self, index: usize) -> bool {
        if index >= self.steps.len() || matches!(self.status(), Status::Stopped | Status::Replaced)
        {
            return false;
        }
        self.steps.remove(index);
        self.repeat = None;
        self.active = None;
        self.mode = Status::Paused;
        true
    }
    pub fn focus_boundary(&mut self) {
        self.editing = false;
    }
    pub fn push(&mut self, event: ObservedInput) -> bool {
        if self.mode != Status::Watching {
            return false;
        }
        // Revocation and appending are serialised. Even a delayed UIA
        // callback cannot add to the draft after a double Esc.
        let state = self.orders.state.lock();
        let Some(e) = state.entries.iter().find(|e| e.accepts(self.stamp)) else {
            return false;
        };
        if state
            .entries
            .iter()
            .any(|s| s.scope.windows.contains(&event.window.id))
        {
            return false;
        }
        let Some(step) = record_demo(&e.scope, event) else {
            return false;
        };
        if self.active != Some(step.slot) {
            return false;
        }
        if let Some(index) = self.repeat {
            if self.steps[index].slot != step.slot {
                return false;
            }
            self.steps[index] = step;
            self.repeat = None;
            self.mode = Status::Paused;
            self.active = None;
        } else if self.editing && step.action == Action::Fill && self.steps.last() == Some(&step) {
            // Multiple changes while editing the same field are one parameter.
        } else {
            if self.steps.len() >= MAX_STEPS {
                self.mode = Status::Full;
                self.active = None;
                return false;
            }
            self.editing = step.action == Action::Fill;
            self.steps.push(step);
            if self.steps.len() == MAX_STEPS {
                self.mode = Status::Full;
                self.active = None
            }
        }
        true
    }
}
