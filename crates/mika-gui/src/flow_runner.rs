//! A run starts only from a local activation on the current, saved revision.
//! An editor token can revoke its own attempt, never restart it or grant access.
use crate::app::Ctx;
use mika_core::{
    flow::{Library, Version},
    flow_run::{prepare, Answer, Local, Report, RunError},
    work_order::current,
};
use parking_lot::Mutex;
use std::{collections::BTreeMap, sync::Arc};
use tauri::WebviewWindow;
use tokio_util::sync::CancellationToken;

#[derive(Default)]
pub struct Host {
    run: Mutex<Option<(u64, CancellationToken)>>,
    pub telegram: mika_core::work_order::telegram::TelegramRuns,
}
impl Host {
    pub fn stop(&self) {
        self.telegram.stop();
        if let Some((_, token)) = &*self.run.lock() {
            token.cancel()
        }
    }
    fn reserve(&self, id: u64, token: CancellationToken) -> Result<Guard<'_>, RunError> {
        let mut slot = self.run.lock();
        if id == 0 || slot.is_some() {
            return Err(RunError::Conflict);
        }
        *slot = Some((id, token));
        Ok(Guard(self))
    }
}
struct Guard<'a>(&'a Host);
impl Drop for Guard<'_> {
    fn drop(&mut self) {
        self.0.run.lock().take();
    }
}
type Owner<'a> = tauri::State<'a, Arc<Ctx>>;
#[tauri::command]
pub fn flow_cancel(window: WebviewWindow, ctx: Owner<'_>, token: u64) {
    if window.label() == "island" {
        if let Some((id, stop)) = &*ctx.flow_runner.run.lock() {
            if *id == token {
                stop.cancel()
            }
        }
    }
}
#[tauri::command]
pub async fn flow_execute(
    window: WebviewWindow,
    ctx: Owner<'_>,
    token: u64,
    version: Version,
    answers: BTreeMap<String, Answer>,
    activation: Option<u64>,
    wait: Option<crate::flow_starts::Arm>,
) -> Result<Report, RunError> {
    if window.label() != "island" || ctx.config.lock().voice.on_call || answers.len() > 8 {
        return Err(RunError::Stopped);
    }
    let (request, issued) = if let Some(ticket) = activation {
        if wait.is_some() || !answers.is_empty() || !crate::flow_starts::allowed(&ctx) {
            return Err(RunError::Stopped);
        }
        let (grant, id) = ctx
            .starts
            .manual
            .take(&mika_core::flow_start::Book::new(&ctx.db), ticket, version)
            .map_err(|_| RunError::Stale)?;
        (grant, Some(id))
    } else {
        (ctx.session.orders.queue_local(), None)
    };
    let stop = request.cancel_handle();
    let _guard = ctx.flow_runner.reserve(token, stop.clone())?;
    let db = ctx.db.clone();
    let ready = tokio::task::spawn_blocking(move || prepare(&Library::new(&db), version, &answers))
        .await
        .map_err(|_| RunError::Stale)??;
    if !request.is_current() || ctx.config.lock().voice.on_call {
        return Err(RunError::Stopped);
    }
    let title = ready.plan.flow().name.clone();
    let mut report = None;
    let answer = request
        .run(&title, async {
            let order = current().ok_or(RunError::Stopped)?;
            if let Some(arm) = wait {
                crate::flow_starts::wait_for(&ctx, &order, version, &ready.runs, arm).await?;
            }
            if let Some(id) = issued {
                if !crate::flow_starts::allowed(&ctx)
                    || mika_core::flow_start::Book::new(&ctx.db)
                        .binding(id)
                        .is_err()
                {
                    return Err(RunError::Stopped);
                }
            }
            let runtime = Local::new(&order, &ctx.jobs, ready.runs);
            let outcome = runtime.execute(&ready.plan).await?;
            let ok = outcome.ok;
            report = Some((outcome, order.control_lifetime()));
            if ok {
                Ok(())
            } else {
                Err(RunError::Input)
            }
        })
        .await
        .ok_or(RunError::Stopped)?;
    if stop.is_cancelled() || ctx.config.lock().voice.on_call {
        return Err(RunError::Stopped);
    }
    match report {
        Some((report, life)) if !life.is_cancelled() => Ok(report),
        Some(_) => Err(RunError::Stopped),
        None => Err(answer.err().unwrap_or(RunError::Conflict)),
    }
}

use mika_core::work_order::telegram::{Error as TelegramError, OwnerInput, Receipt};

fn telegram_allowed(window: &WebviewWindow, ctx: &Ctx) -> Result<(), TelegramError> {
    if window.label() != "island"
        || !crate::flow_starts::allowed(ctx)
        || ctx
            .config
            .lock()
            .tools
            .disabled_groups
            .iter()
            .any(|g| g == "commands")
        || ctx
            .session
            .agent
            .registry()
            .get("telegram_scroll")
            .is_none()
    {
        return Err(TelegramError::Blocked);
    }
    Ok(())
}

/// Opening the form creates a revocable handle, with no access to windows
/// or account data. Starts, schedules and flow parameters never fill it.
#[tauri::command]
pub fn telegram_open(
    window: WebviewWindow,
    ctx: Owner<'_>,
    version: Version,
) -> Result<String, TelegramError> {
    telegram_allowed(&window, &ctx)?;
    ctx.flow_runner
        .telegram
        .open(&ctx.session.orders, &Library::new(&ctx.db), version)
}

#[tauri::command]
pub fn telegram_preview(
    window: WebviewWindow,
    ctx: Owner<'_>,
    ticket: String,
    original: String,
) -> Result<mika_core::work_order::telegram::InstructionPreview, TelegramError> {
    telegram_allowed(&window, &ctx)?;
    let preview = ctx
        .flow_runner
        .telegram
        .preview(&Library::new(&ctx.db), &ticket, &original)?;
    if ctx.config.lock().voice.on_call {
        return Err(TelegramError::Stopped);
    }
    Ok(preview)
}

#[tauri::command]
pub fn telegram_close(window: WebviewWindow, ctx: Owner<'_>, ticket: String) {
    if window.label() == "island" {
        ctx.flow_runner.telegram.close(&ticket)
    }
}

#[tauri::command]
pub async fn telegram_execute(
    window: WebviewWindow,
    ctx: Owner<'_>,
    ticket: String,
    input: OwnerInput,
) -> Result<Receipt, TelegramError> {
    telegram_allowed(&window, &ctx)?;
    let receipt = ctx
        .flow_runner
        .telegram
        .execute(&Library::new(&ctx.db), &ticket, input, &ctx.session.agent)
        .await?;
    if ctx.config.lock().voice.on_call {
        return Err(TelegramError::Stopped);
    }
    Ok(receipt)
}
