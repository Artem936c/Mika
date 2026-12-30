//! Owner-only workspace previews. No long-lived consent is stored. Both a
//! stopped preview and an action already submitted consume their ticket.
use crate::{app::Ctx, tray::UI_CHANNEL};
use mika_core::workplace::{Layout, Mode, Profiles, Tuning};
use mika_tools::workspace::{Area, Capture, Display, Error, Pick, Plan};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::{
    sync::{atomic::Ordering, Arc},
    time::{Duration, Instant},
};
use tauri::{Emitter, WebviewWindow};

type State<'a> = tauri::State<'a, Arc<Ctx>>;
type Result<T> = std::result::Result<T, Error>;

#[derive(Default)]
pub struct Host {
    state: Mutex<Book>,
    writing: tokio::sync::Mutex<()>,
}
#[derive(Default)]
struct Book {
    generation: u64,
    open: Option<(Capture, Option<Layout>)>,
    revoke: Option<tokio_util::sync::CancellationToken>,
    previous: Option<Layout>,
    launching: Vec<(String, Instant)>,
}
impl Host {
    pub fn clear(&self) {
        let mut book = self.state.lock();
        if let Some(revoke) = book.revoke.take() {
            revoke.cancel();
        }
        book.open = None;
        book.generation += 1;
    }
    fn take(&self, ticket: u64) -> Result<(Capture, Option<Layout>)> {
        let mut book = self.state.lock();
        if book.generation != ticket {
            return Err(Error::Changed);
        }
        book.open.take().ok_or(Error::Changed)
    }
}

#[derive(Serialize)]
pub struct Summary {
    primary: Mode,
    quiet: bool,
    work: Tuning,
    play: Tuning,
    names: Vec<String>,
    workday: Option<usize>,
    undo: bool,
    available: bool,
}
fn allowed(ctx: &Ctx) -> bool {
    let c = ctx.config.lock();
    !c.voice.on_call
        && !c
            .tools
            .disabled_groups
            .iter()
            .any(|g| matches!(g.as_str(), "windows" | "apps"))
        && ctx.session.orders.control_available()
}
fn summary(ctx: &Ctx) -> Summary {
    let available = allowed(ctx);
    let c = ctx.config.lock();
    let p = &c.places;
    Summary {
        primary: p.primary,
        quiet: c.voice.on_call,
        work: p.work,
        play: p.play,
        workday: if available && !c.voice.on_call {
            p.layouts.iter().position(|l| l.mode == Mode::Work)
        } else {
            None
        },
        names: if available && !c.voice.on_call {
            p.layouts.iter().map(|a| a.name.clone()).collect()
        } else {
            vec![]
        },
        undo: available && !c.voice.on_call && ctx.places.state.lock().previous.is_some(),
        available: available && !c.voice.on_call,
    }
}
fn edit(ctx: &Ctx, change: impl FnOnce(&mut Profiles) -> Result<()>) -> Result<()> {
    let mut c = ctx.config.lock();
    if c.voice.on_call {
        return Err(Error::Blocked);
    }
    let mut next = c.clone();
    change(&mut next.places)?;
    let result = next
        .save(&mika_core::paths::config_path())
        .map_err(|e| e.to_string());
    crate::app::note_save(&next, &result);
    result.map_err(|_| Error::Storage)?;
    *c = next;
    Ok(())
}

pub fn update(ctx: &Arc<Ctx>, call_changed: bool) {
    let (quiet, tuning) = {
        let c = ctx.config.lock();
        (c.voice.on_call, c.tuning())
    };
    let old = ctx
        .profile_level
        .swap(tuning.volume.unwrap_or(100), Ordering::AcqRel);
    if quiet || old != tuning.volume.unwrap_or(100) {
        ctx.speaker.cancel();
        ctx.voice.stop();
    }
    if quiet {
        crate::selection::revoke(ctx);
        crate::task_routes::reset(ctx);
        ctx.places.clear();
        ctx.restore_media();
        ctx.readings.disconnect();
        ctx.graph.clear();
        ctx.inbox.stop();
        ctx.fields.stop_all();
        ctx.demo.stop();
        ctx.flow_runner.stop();
        ctx.replay.stop();
        ctx.starts.stop();
        ctx.papers.stop();
        ctx.games.stop();
        ctx.personal.reset();
        ctx.cancel_listening();
        ctx.end_voice_dialog();
    }
    if call_changed {
        ctx.music.changed(quiet);
        ctx.restart_wake();
    }
    if let Some(app) = ctx.app.get() {
        crate::bridge::settings_changed_by_talk(app, "places");
    }
}

pub fn workday(ctx: &Ctx) -> Result<()> {
    if !allowed(ctx) {
        return Err(Error::Blocked);
    }
    ctx.app
        .get()
        .ok_or(Error::Unavailable)?
        .emit_to(
            "island",
            UI_CHANNEL,
            serde_json::json!({"action":"workday"}),
        )
        .map_err(|_| Error::Unavailable)
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case", tag = "action", deny_unknown_fields)]
pub enum Setting {
    Read,
    Select { mode: Mode },
    Tune { mode: Mode, tuning: Tuning },
    Remove { index: usize, name: String },
}
#[tauri::command]
pub fn desk_profile(window: WebviewWindow, ctx: State<'_>, request: Setting) -> Result<Summary> {
    if window.label() != "island" {
        return Err(Error::Blocked);
    }
    if matches!(request, Setting::Read) {
        return Ok(summary(&ctx));
    }
    if ctx.session.confirms.pending().is_some() {
        return Err(Error::Busy);
    }
    edit(&ctx, |p| {
        match request {
            Setting::Read => {}
            Setting::Select { mode } => p.primary = mode,
            Setting::Tune { mode, tuning } => {
                if tuning.volume.is_some_and(|n| n > 100) {
                    return Err(Error::Invalid);
                }
                match mode {
                    Mode::Work => p.work = tuning,
                    Mode::Play => p.play = tuning,
                }
            }
            Setting::Remove { index, name } => {
                if p.layouts.get(index).is_none_or(|l| l.name != name) {
                    return Err(Error::Changed);
                }
                p.layouts.remove(index);
            }
        }
        Ok(())
    })?;
    ctx.places.clear();
    update(&ctx, false);
    Ok(summary(&ctx))
}

#[derive(Serialize)]
struct Choice {
    title: String,
    process: String,
    frame: Area,
    movable: bool,
}
#[derive(Serialize)]
pub struct Preview {
    ticket: u64,
    screens: Vec<Display>,
    windows: Vec<Choice>,
    steps: Vec<Plan>,
    mode: Mode,
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Scan,
    Review {
        index: usize,
        name: String,
    },
    Previous,
    Close {
        ticket: u64,
    },
    Save {
        ticket: u64,
        name: String,
        mode: Mode,
        selected: Vec<usize>,
    },
    Move {
        ticket: u64,
        choices: Vec<Pick>,
    },
    Focus {
        ticket: u64,
        index: usize,
    },
    Launch {
        ticket: u64,
        slot: usize,
    },
}
async fn preview(ctx: &Arc<Ctx>, layout: Option<Layout>) -> Result<Preview> {
    let env = ctx.tool_env().clone();
    // The stop fence is captured before this scan can queue for a worker.
    let request = ctx.session.orders.queue_local();
    let host = {
        let mut book = ctx.places.state.lock();
        if let Some(old) = book.revoke.replace(request.cancel_handle()) {
            old.cancel();
        }
        book.open = None;
        book.generation += 1;
        book.generation
    };
    let capture = tokio::task::spawn_blocking(move || Capture::scan(&env, request))
        .await
        .map_err(|_| Error::Unavailable)??;
    if !allowed(ctx) {
        return Err(Error::Blocked);
    }
    let screens = capture.screens.clone();
    let windows = capture
        .live
        .iter()
        .map(|w| Choice {
            title: w.source.title.clone(),
            process: w.source.process.clone(),
            frame: w.frame,
            movable: w.movable,
        })
        .collect();
    let mode = layout
        .as_ref()
        .map(|l| l.mode)
        .unwrap_or_else(|| ctx.config.lock().places.primary);
    let steps = layout.as_ref().map(|l| capture.plan(l)).unwrap_or_default();
    let mut book = ctx.places.state.lock();
    if book.generation != host {
        return Err(Error::Changed);
    }
    book.generation += 1;
    book.open = Some((capture, layout));
    Ok(Preview {
        ticket: book.generation,
        screens,
        windows,
        steps,
        mode,
    })
}

#[tauri::command]
pub async fn desk_places(
    window: WebviewWindow,
    ctx: State<'_>,
    request: Action,
) -> Result<Option<Preview>> {
    if window.label() != "island" {
        return Err(Error::Blocked);
    }
    if let Action::Close { ticket } = request {
        let _ = ctx.places.take(ticket);
        return Ok(None);
    }
    if !allowed(&ctx) {
        return Err(Error::Blocked);
    }
    let _exclusive = ctx.places.writing.try_lock().map_err(|_| Error::Busy)?;
    let env = ctx.tool_env();
    let result = match request {
        Action::Close { .. } => None,
        Action::Scan => Some(preview(&ctx, None).await?),
        Action::Review { index, name } => {
            let layout = ctx
                .config
                .lock()
                .places
                .layouts
                .get(index)
                .filter(|l| l.name == name)
                .cloned()
                .ok_or(Error::Changed)?;
            Some(preview(&ctx, Some(layout)).await?)
        }
        Action::Previous => {
            let previous = ctx
                .places
                .state
                .lock()
                .previous
                .clone()
                .ok_or(Error::Changed)?;
            Some(preview(&ctx, Some(previous)).await?)
        }
        Action::Save {
            ticket,
            name,
            mode,
            selected,
        } => {
            let (capture, active) = ctx.places.take(ticket)?;
            if active.is_some() {
                return Err(Error::Changed);
            }
            capture.validate(env, &selected)?;
            let layout = capture.layout(&name, mode, &selected)?;
            edit(&ctx, |p| {
                if p.layouts
                    .iter()
                    .any(|l| l.name.to_lowercase() == layout.name.to_lowercase())
                {
                    return Err(Error::Duplicate);
                }
                if p.layouts.len() >= 24 {
                    return Err(Error::Invalid);
                }
                p.layouts.push(layout);
                Ok(())
            })?;
            None
        }
        Action::Move { ticket, choices } => {
            let (capture, layout) = ctx.places.take(ticket)?;
            let layout = layout.ok_or(Error::Changed)?;
            let primary = ctx.config.lock().places.primary;
            let owner = Arc::downgrade(&ctx);
            capture
                .arrange_guarded(env, &layout, choices, move |before| {
                    if let Some(ctx) = owner.upgrade() {
                        let mut before = before.clone();
                        before.mode = primary;
                        ctx.places.state.lock().previous = Some(before);
                    }
                })
                .await?;
            edit(&ctx, |p| {
                if p.primary == primary {
                    p.primary = layout.mode;
                }
                Ok(())
            })?;
            update(&ctx, false);
            None
        }
        Action::Focus { ticket, index } => {
            let (capture, _) = ctx.places.take(ticket)?;
            capture.focus(env, index).await?;
            None
        }
        Action::Launch { ticket, slot } => {
            let (capture, layout) = ctx.places.take(ticket)?;
            let layout = layout.ok_or(Error::Changed)?;
            let process = &layout.slots.get(slot).ok_or(Error::Invalid)?.process;
            {
                let mut book = ctx.places.state.lock();
                book.launching
                    .retain(|(_, at)| at.elapsed() < Duration::from_secs(30));
                if book.launching.iter().any(|(p, _)| p == process) {
                    return Err(Error::Busy);
                }
                book.launching.push((process.clone(), Instant::now()));
            }
            if let Err(error) = capture.launch(env, &layout, slot).await {
                // After an interrupted OS call, retain the cooldown until
                // we know whether the program actually appeared.
                if !matches!(error, Error::Stopped | Error::Unavailable) {
                    ctx.places
                        .state
                        .lock()
                        .launching
                        .retain(|(p, _)| p != process);
                }
                return Err(error);
            }
            None
        }
    };
    if !allowed(&ctx) {
        ctx.places.clear();
        return Err(Error::Blocked);
    }
    Ok(result)
}
