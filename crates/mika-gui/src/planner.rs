//! A private desk view. No provider calls. The calendar reader supplies an
//! already authorized snapshot. The scheduler never starts an assistant turn.
use crate::{app::Ctx, strings::tr, tray::UI_CHANNEL};
use chrono::Local;
use mika_core::{
    bgjobs::JobState,
    daylog::{self, DayLog},
    schedule::{self, Reminder, Sound},
};
use mika_tools::{calendar::Calendar, day_widgets::*};
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, sync::Arc};
use tauri::Emitter;
use tauri_plugin_notification::NotificationExt;

#[derive(Serialize, Clone)]
struct Notice {
    id: u64,
    at: i64,
    kind: &'static str,
    lines: Vec<String>,
}
#[derive(Default)]
pub struct DeskDay {
    pub revision: u64,
    last_tick: Option<i64>,
    loaded: Option<i64>,
    failed: bool,
    items: Vec<Appointment>,
    notices: VecDeque<Notice>,
    next: u64,
}
const FRESH: i64 = 20 * 60;
impl DeskDay {
    fn status(&self, now: i64) -> CalendarStatus {
        if self.failed {
            return CalendarStatus::Stale;
        }
        match self.loaded {
            Some(at) if (0..FRESH).contains(&now.saturating_sub(at)) => CalendarStatus::Fresh,
            Some(_) => CalendarStatus::Stale,
            None => CalendarStatus::Disconnected,
        }
    }
    fn agenda(&self, now: i64) -> Agenda {
        Agenda {
            now,
            until: None,
            items: self.items.clone(),
            calendar: self.status(now),
            checks: vec![],
            buffer: 5,
        }
    }
    fn remember(&mut self, at: i64, kind: &'static str, lines: Vec<String>) {
        self.next += 1;
        self.notices.push_front(Notice {
            id: self.next,
            at,
            kind,
            lines,
        });
        self.notices.truncate(30);
    }
}

fn notify(ctx: &Ctx) {
    if let Some(app) = ctx.app.get() {
        let _ = app.emit_to(
            "island",
            UI_CHANNEL,
            serde_json::json!({"action":"day_refresh"}),
        );
    }
}
/// A late response from a previous calendar link may not repopulate the view.
pub fn refresh(ctx: &Ctx, ticket: u64, source: &str, result: Result<Calendar, String>) {
    let now = Local::now();
    let start = now.naive_local() - chrono::Duration::days(2);
    let end = now.naive_local() + chrono::Duration::days(32);
    let items = result
        .as_ref()
        .ok()
        .map(|c| appointments(source, c.between(start, end)));
    let mut day = ctx.day.lock();
    if ticket != day.revision {
        return;
    }
    let state = &ctx.tool_env().shared.calendar;
    match result {
        Ok(feed) => {
            day.items = items.unwrap_or_default();
            day.failed = false;
            day.loaded = Some(now.timestamp());
            state.set(feed, now.timestamp());
        }
        Err(reason) => {
            day.failed = true;
            state.fail(&reason);
        }
    }
    if Planner::new(ctx.db.clone())
        .sync_events(&day.agenda(now.timestamp()))
        .is_err()
    {
        day.failed = true;
    }
    drop(day);
    notify(ctx);
}
pub fn detach(ctx: &Ctx) {
    let mut day = ctx.day.lock();
    day.revision += 1;
    day.items.clear();
    day.loaded = None;
    day.failed = false;
    ctx.tool_env().shared.calendar.disconnect();
    let _ = Planner::new(ctx.db.clone()).sync_events(&day.agenda(Local::now().timestamp()));
    drop(day);
    notify(ctx);
}
/// A manually configured alert overrides the default advance notice.
pub fn covered(ctx: &Ctx, start: chrono::NaiveDateTime, title: &str) -> bool {
    let stamp = mika_tools::calendar::local_timestamp(start);
    let day = ctx.day.lock();
    let planner = Planner::new(ctx.db.clone());
    day.status(Local::now().timestamp()) != CalendarStatus::Fresh
        || day
            .items
            .iter()
            .any(|m| m.start == stamp && m.title == title && planner.has_event_signal(&m.key))
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    Read,
    Task {
        entry: TaskEntry,
    },
    Toggle {
        id: i64,
        done: bool,
    },
    Signal {
        entry: SignalEntry,
    },
    Adjust {
        id: i64,
        edit: Adjust,
        seen: SignalStamp,
    },
    Note {
        entry: NoteEntry,
        selection: Option<String>,
    },
    Compare {
        id: i64,
        selection: String,
    },
    NoteTask {
        id: i64,
    },
    Dismiss {
        id: u64,
    },
}
#[derive(Serialize)]
pub struct DeskView {
    #[serde(flatten)]
    facts: DayWidgets,
    notices: VecDeque<Notice>,
    daily: bool,
    writing: bool,
}
fn permissions(ctx: &Ctx) -> Result<(bool, bool), DayError> {
    let config = ctx.config.lock();
    if config.voice.on_call {
        return Err(DayError::Busy);
    }
    let allowed = |name: &str| !config.tools.disabled_groups.iter().any(|g| g == name);
    Ok((allowed("daily"), allowed("notes")))
}
fn checks(ctx: &Ctx) -> Vec<Check> {
    ctx.jobs
        .list()
        .into_iter()
        .filter_map(|job| {
            if job.remote || job.silent {
                return None;
            }
            let passed = job.state == JobState::Done && !job.incomplete();
            let mark = job.mark?;
            Some(Check {
                run: mark.run,
                job: job.id,
                title: job.title,
                passed,
            })
        })
        .collect()
}
#[tauri::command]
pub async fn day_widget(
    window: tauri::WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    action: Change,
    until: Option<String>,
    buffer: Option<u32>,
) -> Result<DeskView, DayError> {
    if window.label() != "island" {
        return Err(DayError::Busy);
    }
    let (daily, writing) = permissions(&ctx)?;
    let planner = Planner::new(ctx.db.clone());
    let reads = if daily { checks(&ctx) } else { vec![] };
    let mut day = ctx.day.lock();
    let mut a = day.agenda(Local::now().timestamp());
    a.checks = reads;
    a.until = until.filter(|key| a.items.iter().any(|e| e.key == *key && e.start > a.now));
    a.buffer = buffer.unwrap_or(5).min(120);
    if daily {
        ctx.tool_env().shared.calendar.set_preparation(a.buffer);
    }
    match action {
        Change::Read => {}
        Change::Task { entry } if daily => {
            planner.task(&a, entry)?;
        }
        Change::Toggle { id, done } if daily => planner.toggle(&a, id, done)?,
        Change::Signal { entry } if daily => {
            planner.signal(&a, entry)?;
        }
        Change::Adjust { id, edit, seen } if daily => planner.adjust(a.now, id, seen, edit)?,
        Change::Note { entry, selection } if writing && (daily || entry.event.is_none()) => {
            let quote = selection
                .map(|id| crate::selection::excerpt(&ctx, &id))
                .transpose()?;
            planner.note(&a, entry, quote)?;
        }
        Change::Compare { id, selection } if writing => {
            let q = crate::selection::excerpt(&ctx, &selection)?;
            planner.compare(id, q)?;
        }
        Change::NoteTask { id } if daily && writing => {
            planner.note_task(id)?;
        }
        Change::Dismiss { id } if daily => day.notices.retain(|e| e.id != id),
        _ => return Err(DayError::Busy),
    }
    let mut facts = planner.view(&a, &Local)?;
    if !daily {
        facts.meetings.clear();
        facts.gaps.clear();
        facts.fit.clear();
        facts.tasks.clear();
        facts.signals.clear();
        facts.checks.clear();
        facts.until = None;
        facts.calendar = CalendarStatus::Disconnected;
    }
    if !writing {
        facts.notes.clear();
    }
    let notices = if daily {
        day.notices.clone()
    } else {
        VecDeque::new()
    };
    drop(day);
    if permissions(&ctx)? != (daily, writing) {
        return Err(DayError::Busy);
    }
    Ok(DeskView {
        facts,
        notices,
        daily,
        writing,
    })
}

/// The desk keeps the details in memory. Neither the phone relay nor a cloud
/// model is an implicit destination for an event title or an imported task.
fn present(ctx: &Ctx, text: &str, sound: Sound) {
    if ctx.config.lock().voice.on_call || ctx.session.pause().is_on() {
        return;
    }
    let bell = sound == Sound::Bell;
    ctx.remark(text, "day_alert", sound == Sound::Voice);
    if bell {
        if let Some(app) = ctx.app.get() {
            let title = ctx.config.lock().assistant.name.clone();
            let _ = app.notification().builder().title(title).body(text).show();
        }
    }
}
pub fn offer(ctx: &Ctx, label: &str, draft: &str) {
    if draft.trim().is_empty() || ctx.session.pause().is_on() {
        return;
    }
    ctx.day.lock().remember(
        Local::now().timestamp(),
        "offer",
        vec![draft.to_owned(), label.to_owned()],
    );
    present(ctx, &tr("plan.offer"), Sound::Quiet);
    notify(ctx);
}
fn fired(ctx: &Ctx, due: Vec<Reminder>, now: i64) {
    let batch = schedule::notifications(due, now);
    let log = DayLog(ctx.db.clone());
    for r in batch.missed.iter().chain(&batch.now) {
        let _ = log.add(daylog::REMINDER, &r.text, 0);
    }
    if !batch.missed.is_empty() {
        let lines = batch
            .missed
            .iter()
            .map(|r| format!("{} · {}", schedule::format_due(r.due_at), r.text))
            .collect();
        let title = tr("plan.missed").replace("{n}", &batch.missed.len().to_string());
        ctx.day.lock().remember(now, "missed", lines);
        present(ctx, &title, Sound::Quiet);
    }
    for r in batch.now {
        ctx.day.lock().remember(now, "alarm", vec![r.text.clone()]);
        present(ctx, &r.text, r.sound);
    }
    for r in batch.offers {
        ctx.day.lock().remember(now, "offer", vec![r.text]);
        present(ctx, &tr("plan.offer"), Sound::Quiet);
    }
    notify(ctx);
}
pub fn start(ctx: &Arc<Ctx>) {
    let weak = Arc::downgrade(ctx);
    let target = weak.clone();
    tauri::async_runtime::spawn(schedule::run_clock(
        move |now| {
            let Some(ctx) = weak.upgrade() else {
                return Ok(Vec::new());
            };
            let mut day = ctx.day.lock();
            if clock_gap(day.last_tick.replace(now), now) && day.loaded.is_some() {
                day.failed = true;
                day.revision += 1;
                ctx.calendar_wake.notify_one();
            }
            let fresh = day.status(now) == CalendarStatus::Fresh;
            ctx.reminders.take_ready(now, fresh)
        },
        move |due, now| {
            if let Some(ctx) = target.upgrade() {
                fired(&ctx, due, now);
            }
        },
    ));
}
