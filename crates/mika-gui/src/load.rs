//! The system chart can stay visible during a call. Process annotations
//! require a separate, explicit name and never survive a call or stop.
use crate::app::Ctx;
use mika_core::{policy::RuleDecision, work_order::LocalRequest};
use mika_tools::live_widgets::{
    load::{Stage, Timeline, View},
    LiveError, Result,
};
use parking_lot::Mutex;
use serde::Deserialize;
use std::sync::Arc;
use tauri::{Emitter, WebviewWindow};

#[derive(Default)]
pub struct Host {
    sampling: tokio::sync::Mutex<()>,
    train: Mutex<Series>,
}
#[derive(Default)]
struct Series {
    revision: u64,
    timeline: Timeline,
    grant: Option<LocalRequest>,
}
impl Host {
    pub fn clear(&self) {
        let mut s = self.train.lock();
        *s = Series {
            revision: s.revision + 1,
            ..Default::default()
        };
    }
}
fn allowed(ctx: &Ctx, tool: &str, scope: &str) -> bool {
    matches!(
        ctx.rules.find(tool, scope),
        Ok(None | Some(RuleDecision::Allow))
    )
}
fn system(ctx: &Ctx) -> bool {
    !ctx.config
        .lock()
        .tools
        .disabled_groups
        .iter()
        .any(|g| g == "system")
        && allowed(ctx, "system_info", "этот компьютер")
}
fn can_mark(ctx: &Ctx, target: &str) -> bool {
    !ctx.config.lock().voice.on_call
        && allowed(ctx, "list_processes", "список процессов")
        && allowed(ctx, "list_processes", target)
}
pub fn offer(ctx: &Ctx) -> Result<()> {
    if !system(ctx) {
        return Err(LiveError::Disabled);
    }
    ctx.app
        .get()
        .ok_or(LiveError::Disabled)?
        .emit_to(
            "island",
            crate::tray::UI_CHANNEL,
            serde_json::json!({"action":"load_chart"}),
        )
        .map_err(|_| LiveError::Changed)
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Read,
    Start { name: String },
    Clear,
}
#[tauri::command]
pub async fn load_widget(
    window: WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    request: Request,
) -> Result<View> {
    if window.label() != "island" {
        return Err(LiveError::Blocked);
    }
    let graph = &ctx.graph;
    if matches!(request, Request::Clear) {
        graph.clear();
        ctx.personal.clear("load");
        return Ok(View::default());
    }
    if !system(&ctx) {
        graph.clear();
        return Err(LiveError::Disabled);
    }
    let _sample = graph.sampling.try_lock().map_err(|_| LiveError::Busy)?;
    let (version, selected) = {
        let mut state = graph.train.lock();
        if let Request::Start { name } = request {
            let grant = ctx.session.orders.queue_local();
            if !name.trim().is_empty() && (!grant.is_current() || !can_mark(&ctx, &name)) {
                return Err(LiveError::Blocked);
            }
            state.timeline.watch(&name)?;
            state.grant = Some(grant);
            state.revision += 1;
        }
        if !state.valid(&ctx) {
            state.timeline = Timeline::default();
            state.grant = None;
        }
        (state.revision, state.timeline.target().map(str::to_owned))
    };
    let env = ctx.tool_env().clone();
    let owner = ctx.inner().clone();
    let (counters, matching) = tokio::task::spawn_blocking(move || {
        let counters = env.probe.load();
        let matching = selected
            .filter(|_| {
                let state = owner.graph.train.lock();
                state.revision == version && state.valid(&owner)
            })
            .and_then(|name| {
                env.sensors.processes().ok().map(|rows| {
                    rows.into_iter()
                        .filter(|p| p.name == name)
                        .collect::<Vec<_>>()
                })
            });
        (counters, matching)
    })
    .await
    .map_err(|_| LiveError::NoSource)?;
    if !system(&ctx) {
        graph.clear();
        return Err(LiveError::Disabled);
    }
    let mut state = graph.train.lock();
    if version != state.revision || !state.valid(&ctx) {
        return Err(LiveError::Changed);
    }
    state.timeline.sample(
        chrono::Utc::now().timestamp(),
        counters,
        matching.as_deref(),
    );
    let view = state.timeline.view();
    if view.phase == Stage::Idle {
        state.grant = None;
    }
    drop(state);
    if let Some(last) = view.history.back() {
        crate::personal_widgets::load(&ctx, last.data)
    }
    Ok(view)
}
impl Series {
    fn valid(&self, ctx: &Ctx) -> bool {
        self.timeline.target().is_none_or(|target| {
            self.grant.as_ref().is_some_and(LocalRequest::is_current) && can_mark(ctx, target)
        })
    }
}
