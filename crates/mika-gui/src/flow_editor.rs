//! Main-window bridge for the versioned command library. This boundary
//! never invokes tools, activates a trigger, or accepts a live capability.
use crate::app::Ctx;
use mika_core::flow::{from_outline, FlowError, FlowV1, Head, Library, StoreError, Version};
use mika_core::{
    flow_check::Limits,
    flow_group::{resolve_calls, Preview},
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::WebviewWindow;
type Context<'a> = tauri::State<'a, Arc<Ctx>>;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    List,
    Reports,
    History {
        id: u64,
    },
    Read {
        version: Version,
    },
    Source {
        key: String,
    },
    Trial {
        flow: FlowV1,
        base: Option<Version>,
        fixtures: Vec<mika_core::flow_trial::Fixture>,
    },
    Check {
        flow: FlowV1,
        base: Option<Version>,
    },
    Save {
        base: Option<Version>,
        flow: FlowV1,
    },
    Restore {
        base: Version,
        chosen: Version,
    },
    Delete {
        base: Version,
    },
}
#[derive(Serialize)]
pub struct Offer {
    version: Version,
    name: String,
}
#[derive(Serialize)]
pub struct CheckedPlan {
    #[serde(flatten)]
    plan: Preview,
    local: bool,
    replay: bool,
    monthly: Option<mika_core::flow::MonthlyPath>,
    selection: Option<mika_core::flow::SelectionPath>,
    telegram: Option<mika_core::flow::TelegramPath>,
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum Reply {
    Reports(Vec<Offer>),
    List(Vec<Head>),
    Draft(FlowV1),
    Saved(Version),
    Trial(mika_core::flow_trial::TrialTrace),
    Checked(Box<CheckedPlan>),
    Removed(bool),
}
#[derive(Serialize)]
#[serde(untagged)]
pub enum Error {
    Code(&'static str),
    Details(FlowError),
}
impl From<StoreError> for Error {
    fn from(e: StoreError) -> Self {
        match e {
            StoreError::Invalid(e) => Self::Details(e),
            StoreError::Stale => Self::Code("stale"),
            StoreError::Format => Self::Code("format"),
            StoreError::Storage(_) => Self::Code("storage"),
        }
    }
}
fn handle(ctx: &Ctx, request: Request) -> Result<Reply, Error> {
    if ctx.config.lock().voice.on_call {
        return Err(Error::Code("blocked"));
    }
    if let Request::Save {
        base: Some(base), ..
    }
    | Request::Restore { base, .. }
    | Request::Delete { base } = &request
    {
        ctx.replay.changed(base.id);
        ctx.flow_runner.telegram.changed(base.id);
        crate::selection::changed(ctx, base.id)
    }
    let book = Library::new(&ctx.db);
    Ok(match request {
        Request::List => Reply::List(book.heads()?),
        Request::Reports => {
            let mut reports = Vec::new();
            for head in book.heads()? {
                if mika_core::flow::MonthlyPath::recognize(&book.read(head.version)?).is_some() {
                    reports.push(Offer {
                        version: head.version,
                        name: head.name,
                    });
                    if reports.len() >= 64 {
                        break;
                    }
                }
            }
            Reply::Reports(reports)
        }
        Request::History { id } => Reply::List(book.history(id)?),
        Request::Read { version } => Reply::Draft(book.read(version)?),
        Request::Source { key } => {
            let tools = ctx.session.agent.registry().registered_names();
            let sources = mika_core::flow_import::inspect_legacy(
                &ctx.db,
                &ctx.tool_env().shared.skills,
                &tools,
            )
            .map_err(|_| Error::Code("storage"))?;
            let row = sources
                .iter()
                .find(|s| s.version_key == key)
                .ok_or(Error::Code("stale"))?;
            Reply::Draft(from_outline(row)?)
        }
        Request::Trial {
            flow,
            base,
            fixtures,
        } => {
            let plan =
                resolve_calls(&book, &flow, base, Limits::default()).map_err(Error::Details)?;
            Reply::Trial(
                mika_core::flow_trial::evaluate_trial(&plan, &fixtures).map_err(Error::Details)?,
            )
        }
        Request::Check { flow, base } => {
            let plan =
                resolve_calls(&book, &flow, base, Limits::default()).map_err(Error::Details)?;
            Reply::Checked(Box::new(CheckedPlan {
                monthly: mika_core::flow::MonthlyPath::recognize(&flow),
                selection: mika_core::flow::SelectionPath::recognize(&flow),
                telegram: mika_core::flow::TelegramPath::recognize(&flow),
                local: mika_core::flow_run::available(&plan),
                replay: mika_tools::replay::Plan::new(&flow).is_ok(),
                plan: plan.preview(),
            }))
        }
        Request::Save { base, flow } => {
            resolve_calls(&book, &flow, base, Limits::default()).map_err(Error::Details)?;
            Reply::Saved(book.save(base, &flow)?)
        }
        Request::Restore { base, chosen } => Reply::Saved(book.restore(base, chosen)?),
        Request::Delete { base } => {
            book.remove(base)?;
            Reply::Removed(true)
        }
    })
}
#[tauri::command]
pub async fn flow_library(
    window: WebviewWindow,
    ctx: Context<'_>,
    request: Request,
) -> Result<Reply, Error> {
    if window.label() != "island" {
        return Err(Error::Code("blocked"));
    }
    let owner = ctx.inner().clone();
    let result = tokio::task::spawn_blocking(move || handle(&owner, request))
        .await
        .map_err(|_| Error::Code("storage"))?;
    if ctx.config.lock().voice.on_call {
        return Err(Error::Code("blocked"));
    }
    if matches!(result, Ok(Reply::Saved(_) | Reply::Removed(_))) {
        crate::flow_starts::changed(&ctx)
    }
    result
}
/// Local speech goes only to the active draft. It can never start the
/// command or become an assistant message.
#[tauri::command]
pub async fn flow_dictate(
    window: WebviewWindow,
    ctx: Context<'_>,
    token: u64,
    action: String,
) -> Result<Option<String>, Error> {
    crate::personal_widgets::editor_text(window, ctx, token, action, true)
        .await
        .map_err(|_| Error::Code("mic"))
}
