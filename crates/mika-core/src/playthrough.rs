//! Local, opt-in game notes. Only an explicit game, profile, save and
//! checkpoint may supply a hint. No default memory or chat history search.
use crate::storage::Db;
use serde::{Deserialize, Serialize};
mod book;
mod guide;
pub mod prompt;
pub use book::Diary;
pub use guide::Guide;

#[cfg(test)]
mod hint_tests;
#[cfg(test)]
mod tests;

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Fault {
    Invalid,
    Stale,
    Storage,
    Limit,
    Unknown,
    Confirm,
    First,
    Disabled,
    Blocked,
    Screen,
    Window,
    Stopped,
}
impl From<rusqlite::Error> for Fault {
    fn from(_: rusqlite::Error) -> Self {
        Self::Storage
    }
}
type Result<T> = std::result::Result<T, Fault>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlaythroughKey {
    pub game: String,
    pub profile: String,
    pub slot: String,
    #[serde(default)]
    pub practice: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneRef {
    pub chapter: u16,
    pub place: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Notes {
    pub goal: String,
    pub text: String,
    pub cue: Option<Cue>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Saved {
    pub stamp: u64,
    pub notes: Notes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cue {
    Reflection,
    Glints,
    Ladder,
    Switch,
    Bridge,
    Door,
    Map,
    Beacon,
    Footprints,
    Rope,
    Key,
    Camp,
    Journal,
    Objective,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Depth {
    Nudge,
    Next,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Practice,
    Screen,
    Note,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Hint {
    pub origin: Origin,
    pub cue: Cue,
    pub depth: Depth,
}

fn valid(v: &str, limit: usize, required: bool) -> bool {
    (!required || !v.trim().is_empty())
        && v.chars().count() <= limit
        && !v
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}
impl PlaythroughKey {
    pub fn valid(&self) -> bool {
        valid(&self.game, 96, true) && valid(&self.profile, 64, true) && valid(&self.slot, 48, true)
    }
}
impl SceneRef {
    pub fn valid(&self) -> bool {
        (1..=9999).contains(&self.chapter) && valid(&self.place, 96, true)
    }
}
impl Notes {
    fn valid(&self) -> bool {
        valid(&self.goal, 180, false)
            && self.text.len() <= 960 * 4
            && valid(&self.text.replace('\n', " "), 960, false)
            && (!self.goal.trim().is_empty() || !self.text.trim().is_empty() || self.cue.is_some())
    }
}
