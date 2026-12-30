//! Playback can start only in the local command editor. A definition and
//! a start rule carry no window access. The picker never returns HWNDs.
use crate::{app::Ctx, file_dialog, strings::tr};
use mika_core::work_order::OrderContext;
use mika_core::{
    demo::{Action, DemoStep},
    flow::{Library, Version},
    flow_repair::Error,
    policy::RuleDecision,
    work_order::WindowSource,
};
use mika_tools::replay::copy;
use mika_tools::{
    observation,
    replay::{
        host::Response,
        session::{Decision, Runtime},
        Operation, Plan, Reply,
    },
};
use serde::Deserialize;
use std::path::PathBuf;
use std::{collections::BTreeMap, sync::Arc, time::Duration};
use tauri::WebviewWindow;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    List {
        version: Version,
    },
    Begin {
        session: u64,
        turn: u64,
        windows: BTreeMap<String, u64>,
        inputs: BTreeMap<String, String>,
    },
    Advance {
        session: u64,
        turn: u64,
        decision: Decision,
    },
    Check {
        session: u64,
    },
    Close {
        session: u64,
    },
}
fn allowed(ctx: &Ctx) -> bool {
    crate::flow_starts::allowed(ctx)
        && !ctx
            .config
            .lock()
            .tools
            .disabled_groups
            .iter()
            .any(|g| g == "windows")
}
fn target(ctx: &Ctx, s: &WindowSource, tool: &str) -> bool {
    s.id.pid != std::process::id()
        && !s.process.trim().is_empty()
        && !s.process.eq_ignore_ascii_case(&mika_tools::own_process())
        && matches!(
            ctx.rules.find(tool, &s.process),
            Ok(None | Some(RuleDecision::Allow))
        )
}
struct Desktop<'a>(&'a Ctx, isize);
impl Runtime for Desktop<'_> {
    fn observe(&self, s: &WindowSource, step: DemoStep) -> Result<WindowSource, Error> {
        let ctx = self.0;
        let rule = match step.action {
            Action::Fill => "ui_type",
            Action::Choose | Action::Toggle => "ui_click",
            _ => "ui_read",
        };
        if !allowed(ctx) || !target(ctx, s, "ui_read") || !target(ctx, s, rule) {
            return Err(Error::Stopped);
        }
        observation::probe(&*ctx.tool_env().windows, s.id.handle).ok_or(Error::Window)
    }
    fn send(&mut self, op: Operation) -> Result<Reply, Error> {
        if !allowed(self.0) || !op.live() {
            return Err(Error::Stopped);
        }
        self.0.tool_env().ui.replay(op).map_err(|_| Error::Stale)
    }
    fn db(&self) -> &mika_core::storage::Db {
        &self.0.db
    }
    fn copy_allowed(&self) -> bool {
        allowed(self.0)
            && !self
                .0
                .config
                .lock()
                .tools
                .disabled_groups
                .iter()
                .any(|g| g == "files")
    }
    fn pick(
        &self,
        owner: &OrderContext,
        mode: copy::Mode,
        hint: Option<&str>,
    ) -> Result<(PathBuf, PathBuf), copy::Error> {
        let valid = || self.copy_allowed() && owner.is_live() && self.1 != 0;
        if !valid() {
            return Err(copy::Error::Stopped);
        }
        let source=file_dialog::pick_open(self.1,&tr("scheme.desktop.source"),(&tr("paper.title"),
            "*.txt;*.md;*.markdown;*.csv;*.docx;*.xlsx;*.pptx;*.pdf;*.png;*.jpg;*.jpeg;*.bmp;*.tif;*.tiff"))
            .map_err(|_|copy::Error::Selection)?.ok_or(copy::Error::Cancelled)?;
        if !valid() {
            return Err(copy::Error::Stopped);
        }
        let (name, ext) = copy::names(&source)?;
        let mask = format!("*.{ext}");
        let label = ext.to_ascii_uppercase();
        let dest = match mode {
            copy::Mode::Verify => {
                file_dialog::pick_open(self.1, &tr("scheme.desktop.proof"), (&label, &mask))
            }
            copy::Mode::Create => {
                let stem = source
                    .file_stem()
                    .and_then(|n| n.to_str())
                    .ok_or(copy::Error::Selection)?;
                let suggested = format!("{stem} - {}.{ext}", tr("scheme.desktop.suffix"));
                let safe = hint
                    .filter(|s| {
                        !s.eq_ignore_ascii_case(name)
                            && s.to_ascii_lowercase().ends_with(&format!(".{ext}"))
                    })
                    .unwrap_or(&suggested);
                file_dialog::pick_save(
                    self.1,
                    &tr("scheme.desktop.destination"),
                    (&label, &mask),
                    safe,
                    &ext,
                )
            }
        }
        .map_err(|_| copy::Error::Selection)?
        .ok_or(copy::Error::Cancelled)?;
        if !valid() {
            return Err(copy::Error::Stopped);
        }
        Ok((source, dest))
    }
}
fn list(ctx: &Ctx, version: Version) -> Result<Response, Error> {
    let permit = ctx.session.orders.queue_local();
    let book = Library::new(&ctx.db);
    if !book.current(version).unwrap_or(false) {
        return Err(Error::Stale);
    }
    Plan::new(&book.read(version).map_err(|_| Error::Stale)?)?;
    let windows = &*ctx.tool_env().windows;
    let options = windows
        .list()
        .into_iter()
        .take(96)
        .filter_map(|w| observation::select(windows, &w).ok())
        .filter(|s| target(ctx, s, "ui_read"))
        .collect();
    if !allowed(ctx) {
        return Err(Error::Stopped);
    }
    ctx.replay.open(version, permit, options)
}
fn handle(ctx: &Ctx, window: isize, request: Request) -> Result<Option<Response>, Error> {
    let host = &ctx.replay;
    if let Request::Close { session } = request {
        host.close(session);
        return Ok(None);
    }
    if !allowed(ctx) {
        host.stop();
        return Err(Error::Stopped);
    }
    let mut env = Desktop(ctx, window);
    let response = match request {
        Request::List { version } => list(ctx, version)?,
        Request::Begin {
            session,
            turn,
            windows,
            inputs,
        } => host.begin(&env, session, turn, windows, inputs)?,
        Request::Advance {
            session,
            turn,
            decision,
        } => {
            let version = host.version(session).ok_or(Error::Stopped)?;
            let out = host.advance(&mut env, session, turn, decision)?;
            if out.view.as_ref().is_some_and(|v| v.version != version) {
                crate::flow_starts::changed(ctx)
            }
            out
        }
        Request::Check { session } => {
            return if host.valid(session) {
                Ok(None)
            } else {
                Err(Error::Stopped)
            }
        }
        Request::Close { .. } => unreachable!(),
    };
    if !allowed(ctx) {
        host.close(response.session);
        return Err(Error::Stopped);
    }
    Ok(Some(response))
}
#[tauri::command]
pub async fn replay_task(
    window: WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    request: Request,
) -> Result<Option<Response>, Error> {
    if window.label() != "island" {
        return Err(Error::Stopped);
    }
    let native = window.hwnd().map(|w| w.0 as isize).unwrap_or(0);
    let owner = ctx.inner().clone();
    let watching = matches!(request, Request::List { .. });
    let response = tokio::task::spawn_blocking(move || handle(&owner, native, request))
        .await
        .map_err(|_| Error::Stopped)??;
    if let Some(session) = response.as_ref().filter(|_| watching).map(|v| v.session) {
        let weak = Arc::downgrade(ctx.inner());
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(500)).await;
                let Some(ctx) = weak.upgrade() else { break };
                if !ctx.replay.valid(session) {
                    break;
                }
                if !allowed(&ctx) {
                    ctx.replay.close(session);
                    break;
                }
            }
        });
    }
    Ok(response)
}
/// A fresh file-only verification from the picker, including after restart.
#[tauri::command]
pub async fn replay_verify(
    window: WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    session: u64,
    turn: u64,
    step: String,
) -> Result<copy::Summary, copy::Error> {
    if window.label() != "island" || !allowed(&ctx) {
        return Err(copy::Error::Stopped);
    }
    let native = window.hwnd().map(|w| w.0 as isize).unwrap_or(0);
    let owner = ctx.inner().clone();
    tokio::task::spawn_blocking(move || {
        let env = Desktop(&owner, native);
        owner.replay.verify(&env, session, turn, &step)
    })
    .await
    .map_err(|_| copy::Error::Stopped)?
}
