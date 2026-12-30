//! The four desk views share the same local calendar and the same rows the
//! voice tools edit. No notifications, remote requests or file reads here.
use crate::calendar::Meeting;
use chrono::{Days, TimeZone};
use mika_core::{schedule::Sound, storage::Db};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

mod entries;
mod signals;
mod voice;
pub use voice::BeforeMeeting;
#[cfg(test)]
mod tests;

#[derive(Clone)]
pub struct Planner {
    db: Arc<Db>,
}
type Result<T> = std::result::Result<T, DayError>;
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DayError {
    Invalid,
    Storage,
    Changed,
    Cycle,
    Blocked,
    Busy,
    Source,
    Past,
}
impl From<rusqlite::Error> for DayError {
    fn from(_: rusqlite::Error) -> Self {
        Self::Storage
    }
}
impl From<mika_core::storage::DbError> for DayError {
    fn from(_: mika_core::storage::DbError) -> Self {
        Self::Storage
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CalendarStatus {
    Fresh,
    Stale,
    Disconnected,
}
pub struct Agenda {
    pub now: i64,
    pub until: Option<String>,
    pub items: Vec<Appointment>,
    pub calendar: CalendarStatus,
    pub checks: Vec<Check>,
    pub buffer: u32,
}
#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub run: String,
    pub job: u64,
    pub title: String,
    pub passed: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Appointment {
    pub key: String,
    pub start: i64,
    pub end: i64,
    pub title: String,
    pub location: String,
    pub all_day: bool,
    pub conflict: bool,
    pub linkable: bool,
}

fn digest(parts: &[&str]) -> String {
    let mut d = Sha256::new();
    for part in parts {
        d.update((part.len() as u64).to_le_bytes());
        d.update(part.as_bytes());
    }
    format!("{:x}", d.finalize())
}

/// A one-off meeting keeps its UID after a move. For a series, the original
/// start of this instance also participates. Never expose the calendar URL.
pub fn appointments(scope: &str, items: Vec<Meeting>) -> Vec<Appointment> {
    let mut out = Vec::new();
    let mut counts = HashMap::new();
    for m in items {
        let (Some(start), Some(end)) = (m.instant, m.ends) else {
            continue;
        };
        let anchor = m
            .recurrence_stamp
            .map(|t| t.to_string())
            .unwrap_or_default();
        let key = digest(&[scope, &m.uid, &anchor]);
        *counts.entry(key.clone()).or_insert(0u32) += 1;
        out.push(Appointment {
            key,
            start,
            end: end.max(start + 1),
            title: m.title.chars().take(240).collect(),
            location: m.location.chars().take(240).collect(),
            all_day: m.all_day,
            conflict: false,
            linkable: !m.uid.trim().is_empty() && !scope.is_empty(),
        });
    }
    out.sort_by_key(|e| (e.start, e.end));
    for item in &mut out {
        item.linkable &= counts[&item.key] == 1;
    }
    // Sweep with the farthest-reaching interval. Every item overlapping
    // another gets flagged, including nested and equal-length intervals.
    let mut top = None::<usize>;
    for i in 0..out.len() {
        if let Some(j) = top {
            if out[j].end > out[i].start {
                out[i].conflict = true;
                out[j].conflict = true;
            }
            if out[j].end >= out[i].end {
                continue;
            }
        }
        top = Some(i);
    }
    out
}

#[derive(Debug, Deserialize, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Owner {
    Me,
    Mika,
    Other,
}
impl Owner {
    fn id(self) -> &'static str {
        match self {
            Self::Me => "me",
            Self::Mika => "mika",
            Self::Other => "other",
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskEntry {
    pub id: Option<i64>,
    pub text: String,
    pub due: Option<String>,
    pub owner: Owner,
    pub minutes: Option<u32>,
    pub after: Option<i64>,
    pub run: Option<String>,
}
#[derive(Debug, Serialize)]
pub struct Task {
    pub id: i64,
    pub text: String,
    pub due: Option<String>,
    pub owner: Owner,
    pub minutes: Option<u32>,
    pub after: Option<i64>,
    pub run: Option<String>,
    pub verified: bool,
    pub done: bool,
    pub available: bool,
}
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum SignalEntry {
    Timer {
        title: String,
        seconds: u32,
        sound: Sound,
    },
    Alarm {
        title: String,
        when: String,
        repeat: String,
        sound: Sound,
    },
    Before {
        event: String,
        lead: u32,
        sound: Sound,
    },
}
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Adjust {
    Pause,
    Resume,
    Extend { seconds: u32 },
    Skip,
    Cancel,
    Sound { value: Sound },
}
#[derive(Debug, Serialize)]
pub struct Signal {
    pub id: i64,
    pub title: String,
    pub due: i64,
    pub mode: String,
    pub repeat: String,
    pub sound: Sound,
    pub paused: Option<i64>,
    pub event: Option<String>,
    pub lead: Option<u32>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoteEntry {
    pub id: Option<i64>,
    pub title: String,
    pub body: String,
    pub event: Option<String>,
}
#[derive(Debug)]
pub struct Excerpt {
    name: String,
    source: String,
    quote: String,
    version: String,
}
#[derive(Debug, Serialize)]
pub struct Note {
    pub id: i64,
    pub title: String,
    pub body: String,
    pub event: Option<String>,
    pub source: Option<String>,
    pub quote: Option<String>,
    pub version: Option<String>,
    pub latest: Option<String>,
    pub revision: Option<String>,
}
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Span {
    pub from: i64,
    pub to: i64,
}
#[derive(Debug, Serialize)]
pub struct DayWidgets {
    pub now: i64,
    pub calendar: CalendarStatus,
    pub until: Option<String>,
    pub buffer: u32,
    pub meetings: Vec<Appointment>,
    pub tasks: Vec<Task>,
    pub signals: Vec<Signal>,
    pub notes: Vec<Note>,
    pub checks: Vec<Check>,
    pub gaps: Vec<Span>,
    pub fit: Vec<i64>,
}

/// A stopped clock or a suspend can make even a recent snapshot stale.
pub fn clock_gap(last: Option<i64>, now: i64) -> bool {
    last.is_some_and(|prev| !(0..=5).contains(&now.saturating_sub(prev)))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignalStamp {
    due: i64,
    paused: Option<i64>,
    sound: Sound,
}
impl Signal {
    pub fn stamp(&self) -> SignalStamp {
        SignalStamp {
            due: self.due,
            paused: self.paused,
            sound: self.sound,
        }
    }
}

impl Planner {
    pub fn record_pass(&self, run: &str) -> Result<()> {
        self.db.with(|c| {
            c.execute(
                "UPDATE todos SET verified=1 WHERE verified=0 AND check_run=?1",
                [run],
            )
        })?;
        Ok(())
    }
    pub fn new(db: Arc<Db>) -> Self {
        Self { db }
    }
    pub fn view<Tz: TimeZone>(&self, a: &Agenda, zone: &Tz) -> Result<DayWidgets> {
        self.sync_events(a)?;
        let facts = self.facts(a)?;
        Ok(derive_day_widgets(facts, a.now, zone))
    }
}

impl Agenda {
    fn meeting(&self, key: &str) -> Result<&Appointment> {
        if self.calendar != CalendarStatus::Fresh {
            return Err(DayError::Source);
        }
        self.items
            .iter()
            .find(|e| e.key == key && e.linkable && e.end > self.now)
            .ok_or(DayError::Changed)
    }
}

/// Subtract busy intervals before comparing durations. Never sum disjoint
/// slots, never promise free time from a calendar that could not be read.
pub fn derive_day_widgets<Tz: TimeZone>(mut v: DayWidgets, now: i64, zone: &Tz) -> DayWidgets {
    v.now = now;
    v.meetings.retain(|m| m.end > now);
    v.gaps.clear();
    v.fit.clear();
    if v.calendar != CalendarStatus::Fresh {
        return v;
    }
    let Some(day) = zone.timestamp_opt(now, 0).single() else {
        return v;
    };
    let Some(next) = day
        .date_naive()
        .checked_add_days(Days::new(1))
        .and_then(|d| d.and_hms_opt(0, 0, 0))
    else {
        return v;
    };
    let Some(end) = zone.from_local_datetime(&next).earliest() else {
        return v;
    };
    let until = v
        .meetings
        .iter()
        .find(|m| !m.all_day && m.start > now && v.until.as_ref().is_none_or(|key| m.key == *key));
    if v.until.is_some() && until.is_none() {
        return v;
    }
    v.until = until.map(|e| e.key.clone());
    let limit = until.map_or(end.timestamp(), |e| {
        (e.start - i64::from(v.buffer) * 60).min(end.timestamp())
    });
    let mut cursor = now;
    for m in v.meetings.iter().take_while(|m| m.start < limit) {
        if m.start > cursor {
            v.gaps.push(Span {
                from: cursor,
                to: m.start,
            });
        }
        cursor = cursor.max(m.end);
    }
    if cursor < limit {
        v.gaps.push(Span {
            from: cursor,
            to: limit,
        });
    }
    let longest = v
        .gaps
        .iter()
        .map(|gap| (gap.to - gap.from) / 60)
        .max()
        .unwrap_or_default();
    v.fit = v
        .tasks
        .iter()
        .filter(|t| {
            t.owner == Owner::Me
                && t.available
                && t.minutes.is_some_and(|n| n > 0 && i64::from(n) <= longest)
        })
        .map(|t| t.id)
        .collect();
    v
}

fn name(s: &str, max: usize) -> Result<&str> {
    let s = s.trim();
    if s.is_empty() || s.contains('\0') || s.chars().count() > max {
        return Err(DayError::Invalid);
    }
    Ok(s)
}
fn changed(n: usize) -> Result<()> {
    if n == 1 {
        Ok(())
    } else {
        Err(DayError::Changed)
    }
}
