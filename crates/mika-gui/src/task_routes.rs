//! Local voice or keyboard corrections for multiple concurrently open tasks.
//! The webview receives references and display choices, never a source grant.
use crate::app::Ctx;
use mika_core::task_router::{interpret, Capture, Delivery, Intent, Router, TaskRef};
use mika_tools::project_snapshot::ProjectReviews;
use parking_lot::Mutex;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};
use tauri::{Emitter, Manager, WebviewWindow};

#[derive(Default)]
pub struct Routes {
    router: Mutex<Router>,
    after: AtomicU64,
}

fn blocked(ctx: &Ctx) -> bool {
    ctx.config.lock().voice.on_call
        || ctx.session.pause().is_on()
        || ctx.session.confirms.pending().is_some()
}
fn available(ctx: &Ctx) -> Vec<TaskRef> {
    if blocked(ctx) {
        return vec![];
    }
    let project = ctx
        .app
        .get()
        .and_then(|app| app.try_state::<ProjectReviews>())
        .and_then(|s| s.current_job_owner());
    let mut tasks = ctx
        .jobs
        .report_keys(project, ctx.routes.after.load(Ordering::Acquire));
    if let Some(task) = ctx.games.task() {
        tasks.push(TaskRef::Game { task });
    }
    tasks
}
pub fn reset(ctx: &Ctx) {
    ctx.routes
        .after
        .store(ctx.jobs.last_issued(), Ordering::Release);
    ctx.routes.router.lock().clear();
}
pub fn capture(ctx: &Ctx) -> Capture {
    let local = ctx.session.orders.queue_local();
    Capture::new(local, available(ctx))
}
pub fn prompt(ctx: &Ctx, text: &str, capture: Capture) -> bool {
    if ctx.session.confirms.pending().is_some() {
        return false;
    }
    let turn = {
        let cfg = ctx.config.lock();
        interpret(text, &[&cfg.assistant.name, &cfg.assistant.wake_phrase])
    };
    let Some(turn) = turn else { return false };
    // A recognized report correction must not fall through to an LLM when
    // the local recipient disappeared, a call started or Esc revoked it.
    if blocked(ctx) {
        return true;
    }
    let prompt = ctx.routes.router.lock().offer(turn, capture);
    if let Some(app) = ctx.app.get() {
        let _ = app.emit_to(
            "island",
            crate::tray::UI_CHANNEL,
            serde_json::json!({"action":"task_offer","offer":prompt}),
        );
    }
    true
}

#[tauri::command]
pub fn task_route(
    window: WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    ticket: u64,
    index: usize,
) -> Option<Delivery> {
    if window.label() != "island" || blocked(&ctx) {
        return None;
    }
    let active = available(&ctx);
    let result = ctx.routes.router.lock().take(ticket, index, &active)?;
    if blocked(&ctx) {
        return None;
    }
    // Stopping the check is independent of stopping the game. Never use the
    // global stop action for a card. A finished job cannot be restarted here.
    if let TaskRef::Project { job, run, .. } = &result.target {
        if result.intent == Intent::End {
            let current = ctx.jobs.get(*job)?;
            if !current.state.active() || current.remote || current.mark.as_ref()?.run != *run {
                return None;
            }
            ctx.jobs.stop(*job).ok()?;
        }
    }
    Some(result)
}
