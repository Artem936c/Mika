//! A signal has an origin and an occurrence identity, never an instruction,
//! consent, or a path. Only the waiting order can hold a matching permit.
use crate::{
    flow::{Library, StoreError, Version},
    hotkeys,
    storage::Db,
};
use chrono::{Datelike, NaiveDateTime, Timelike};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
mod book;
pub(crate) use book::invalidate;
pub use book::Book;
mod gate;
mod manual;
mod schedule;
pub use gate::{Gate, Wait};
pub use manual::{Launch, Manual};
#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Error {
    Format,
    Collision,
    Stale,
    Blocked,
    Storage,
    Limit,
    Missing,
}
impl From<rusqlite::Error> for Error {
    fn from(_: rusqlite::Error) -> Self {
        Self::Storage
    }
}
impl From<StoreError> for Error {
    fn from(_: StoreError) -> Self {
        Self::Stale
    }
}
type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Voice,
    Chat,
    Shortcut,
    Widget,
    Job,
    Clock,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    Finished,
    Failed,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct When {
    /// Bit 0 is Monday. Times are local wall times, not UTC offsets.
    pub days: u8,
    pub minute: u16,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub enabled: bool,
    pub say: bool,
    pub widget: bool,
    pub shortcut: Option<String>,
    pub schedule: Option<When>,
    pub job: Option<Event>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Rule {
    pub id: u64,
    pub version: Version,
    pub config: Config,
    pub name: String,
    pub phrase: String,
    #[serde(skip)]
    armed: Clock,
}
#[derive(Debug, Clone, Serialize)]
pub struct Offer {
    pub id: u64,
    pub rule: Rule,
    pub origin: Origin,
    pub late: bool,
    pub at: i64,
    pub job: Option<u64>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clock {
    wall: i64,
    ms: i64,
}
pub struct Completed {
    pub job: u64,
    pub run: String,
    pub seq: u64,
    pub at: i64,
    pub failed: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Target {
    Clock(i64),
    Job { job: u64, run: String },
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Permit {
    pub rule: u64,
    pub version: Version,
    pub signal: Target,
    pub live: bool,
}
#[derive(Clone)]
pub struct Signal {
    rule: u64,
    version: Version,
    origin: Origin,
    signal: Target,
    late: bool,
    at: i64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Offer,
    Run,
    Duplicate,
}
impl Signal {
    pub fn rule(&self) -> u64 {
        self.rule
    }
    pub fn late(&self) -> bool {
        self.late
    }
    pub fn target(&self) -> &Target {
        &self.signal
    }
    pub fn origin(&self) -> Origin {
        self.origin
    }
}
pub fn route_start(signal: &Signal, permit: Option<&Permit>) -> Route {
    if !signal.late
        && permit.is_some_and(|p| {
            p.live
                && p.rule == signal.rule
                && p.version == signal.version
                && p.signal == signal.signal
        })
    {
        Route::Run
    } else {
        Route::Offer
    }
}
