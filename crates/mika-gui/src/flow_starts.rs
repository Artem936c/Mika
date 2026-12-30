//! Bound starts are separate from workflow data and from planner messages.
//! Only local user input can issue a short-lived execution ticket.
use crate::app::Ctx;
use mika_core::{
    flow::Version,
    flow_start::{Book, Clock, Config, Error, Gate, Launch, Offer, Origin, Rule},
    work_order::LocalRequest,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::{Emitter, WebviewWindow};
use tokio::sync::Notify;
mod manual;
mod pump;
pub use manual::{prompt, shortcut};
pub use pump::{wait_for, Arm};

#[derive(Default)]
pub struct Host {
    gate: Gate,
    pub manual: mika_core::flow_start::Manual,
    refresh: Arc<Notify>,
}
impl Host {
    pub fn stop(&self) {
        self.manual.stop();
        self.gate.stop();
    }
}
pub fn allowed(ctx: &Ctx) -> bool {
    !ctx.config.lock().voice.on_call
        && !ctx.session.pause().is_on()
        && ctx.session.orders.control_available()
        && ctx.session.confirms.pending().is_none()
}
fn refresh(ctx: &Ctx) {
    if let Some(app) = ctx.app.get() {
        let _ = app.emit_to(
            "island",
            crate::tray::UI_CHANNEL,
            serde_json::json!({"action":"flow_changed"}),
        );
    }
}
pub fn changed(ctx: &Ctx) {
    ctx.starts.refresh.notify_one();
    if let Some(app) = ctx.app.get() {
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            use tauri::Manager;
            if let Some(ctx) = handle.try_state::<Arc<Ctx>>() {
                crate::hotkeys::sync_flows(&handle, &ctx);
                refresh(&ctx);
            }
        });
    }
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    List,
    Get {
        version: Version,
    },
    Save {
        version: Version,
        previous: Option<u64>,
        config: Config,
    },
    Forget {
        version: Version,
        rule: u64,
    },
    Candidates {
        id: u64,
    },
    Choose {
        id: u64,
        rule: u64,
    },
    Widget {
        rule: u64,
    },
    Resolve {
        offer: u64,
        accept: bool,
    },
}
#[derive(Serialize)]
#[serde(untagged)]
pub enum Reply {
    List {
        active: Vec<Rule>,
        offers: Vec<Offer>,
        conflicts: Vec<u64>,
    },
    One(Option<Rule>),
    Matches {
        matches: Vec<Rule>,
        origin: Origin,
    },
    Start(Option<Launch>),
}
fn handle(ctx: &Ctx, request: Request, grant: Option<LocalRequest>) -> Result<Reply, Error> {
    let book = Book::new(&ctx.db);
    if ctx.config.lock().voice.on_call {
        return Err(Error::Blocked);
    }
    Ok(match request {
        Request::List => {
            let active = book.enabled()?;
            Reply::List {
                conflicts: crate::hotkeys::flow_conflicts(&active),
                active,
                offers: book.offers()?,
            }
        }
        Request::Forget { version, rule } => {
            book.forget(version, rule)?;
            changed(ctx);
            Reply::One(None)
        }
        Request::Get { version } => Reply::One(book.get(version)?),
        Request::Save {
            version,
            previous,
            config,
        } => {
            let custom = ctx.config.lock().hotkeys.custom.clone();
            let saved = book.save(version, previous, config, &custom, Clock::now())?;
            changed(ctx);
            Reply::One(Some(saved))
        }
        Request::Resolve {
            offer,
            accept: false,
        } => {
            book.resolve(offer, false)?;
            Reply::Start(None)
        }
        _ if !allowed(ctx) => return Err(Error::Blocked),
        Request::Candidates { id } => {
            let (origin, matches) = ctx.starts.manual.candidates(&book, id)?;
            Reply::Matches { origin, matches }
        }
        Request::Choose { id, rule } => {
            Reply::Start(Some(ctx.starts.manual.choose(&book, id, rule)?))
        }
        Request::Widget { rule } => {
            let grant = grant
                .filter(LocalRequest::is_current)
                .ok_or(Error::Blocked)?;
            let row = book.manual(rule, Origin::Widget)?;
            let id = ctx.starts.manual.store(grant, Origin::Widget, vec![row]);
            Reply::Start(Some(ctx.starts.manual.choose(&book, id, rule)?))
        }
        Request::Resolve {
            offer,
            accept: true,
        } => {
            // The click opens a new input sheet, never a ticket.
            let v = book.resolve(offer, true)?;
            Reply::Start(Some(Launch {
                ticket: 0,
                origin: v.origin,
                rule: v.rule,
            }))
        }
    })
}

#[tauri::command]
pub async fn flow_starts(
    window: WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    request: Request,
) -> Result<Reply, Error> {
    if window.label() != "island" {
        return Err(Error::Blocked);
    }
    let owner = ctx.inner().clone();
    let grant =
        matches!(request, Request::Widget { .. }).then(|| owner.session.orders.queue_local());
    let result = tokio::task::spawn_blocking(move || handle(&owner, request, grant))
        .await
        .map_err(|_| Error::Storage)?;
    if ctx.config.lock().voice.on_call {
        return Err(Error::Blocked);
    }
    result
}
