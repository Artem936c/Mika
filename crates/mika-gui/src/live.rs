//! Read-only reference cards. A value can survive a connection loss; the
//! notification, in-flight request and permission to refresh cannot.
use crate::app::Ctx;
use mika_core::policy::RuleDecision;
use mika_tools::live_widgets::{LiveError, Query, Reference, Result};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::{atomic::Ordering, Arc};
use tokio_util::sync::CancellationToken;

#[derive(Default)]
pub struct Host {
    reference: Mutex<Reference>,
    refresh: tokio::sync::Mutex<()>,
    cancel: Mutex<CancellationToken>,
}
impl Host {
    pub fn disconnect(&self) {
        let mut token = self.cancel.lock();
        std::mem::take(&mut *token).cancel();
        self.reference.lock().disconnect();
    }
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Read,
    Cities {
        name: String,
    },
    Forecast {
        city: u64,
        date: String,
        hour: u8,
    },
    Rates,
    Calculate {
        code: String,
        amount: String,
        months: u8,
        date: String,
    },
    Alert {
        city: u64,
        start: i64,
    },
    Disarm,
    Forget,
}
#[derive(Serialize)]
pub struct Snapshot {
    #[serde(flatten)]
    reference: Reference,
    enabled: bool,
    rubles: Option<String>,
}
fn permitted(ctx: &Ctx, query: &Query) -> Result<()> {
    let (rule, scopes) = query.scopes();
    if scopes.into_iter().any(|s| {
        !matches!(
            ctx.rules.find(rule, s),
            Ok(None | Some(RuleDecision::Allow))
        )
    }) {
        return Err(LiveError::Blocked);
    }
    Ok(())
}
fn access(ctx: &Ctx) -> Result<bool> {
    let c = ctx.config.lock();
    if c.voice.on_call {
        return Err(LiveError::Blocked);
    }
    Ok(ctx.web_enabled.load(Ordering::Acquire)
        && c.tools.web_enabled
        && !c.tools.disabled_groups.iter().any(|s| s == "web"))
}
#[tauri::command]
pub async fn reference_widget(
    window: tauri::WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    request: Request,
    connected: bool,
) -> Result<Snapshot> {
    if window.label() != "island" {
        return Err(LiveError::Blocked);
    }
    let host = &ctx.readings;
    let enabled = access(&ctx)?;
    let online = connected && enabled;
    if !online || matches!(request, Request::Forget) {
        host.disconnect();
    }
    let revision = host.cancel.lock().clone();
    let stop = ctx.session.stop_token();
    let mut rubles = None;
    let now = || chrono::Utc::now().timestamp();
    let query = match request {
        Request::Cities { name } => Some(Query::Cities(name.trim().to_owned())),
        Request::Forecast { city, date, hour } => Some(Query::Weather(
            host.reference.lock().locate(city)?,
            date,
            hour,
        )),
        Request::Rates => Some(Query::Rates),
        Request::Read => None,
        Request::Calculate {
            code,
            amount,
            months,
            date,
        } => {
            let read = host.reference.lock();
            let table = read
                .rates
                .as_ref()
                .filter(|t| t.date == date)
                .ok_or(LiveError::Changed)?;
            rubles = Some(table.rubles(&code, &amount, months)?);
            None
        }
        Request::Alert { city, start } => {
            host.reference.lock().arm(city, start, now(), online)?;
            None
        }
        Request::Disarm => {
            host.reference.lock().alert = false;
            None
        }
        Request::Forget => {
            *host.reference.lock() = Reference::default();
            None
        }
    };
    if let Some(query) = query {
        if !enabled {
            return Err(LiveError::Disabled);
        }
        if !connected {
            return Err(LiveError::Offline);
        }
        permitted(&ctx, &query)?;
        let _busy = host.refresh.try_lock().map_err(|_| LiveError::Busy)?;
        let sample = tokio::select! {
            biased;
            _=revision.cancelled()=>return Err(LiveError::Changed),
            _=stop.cancelled()=>return Err(LiveError::Changed),
            reply=query.fetch()=>reply
        };
        if !access(&ctx)? {
            return Err(LiveError::Disabled);
        }
        permitted(&ctx, &query)?;
        let mut state = host.reference.lock();
        if revision.is_cancelled() || stop.is_cancelled() {
            return Err(LiveError::Changed);
        }
        match sample {
            Ok(sample) => state.accept(sample),
            Err(error) => {
                state.failed(&query);
                return Err(error);
            }
        }
    }
    if revision.is_cancelled() || access(&ctx)? != enabled {
        return Err(LiveError::Changed);
    }
    let (due, reference) = {
        let mut state = host.reference.lock();
        (state.take_due(now(), online), state.clone())
    };
    if due && !revision.is_cancelled() && access(&ctx)? {
        ctx.remark(&crate::strings::tr("live.rainAlert"), "weather", false);
    }
    Ok(Snapshot {
        reference,
        enabled,
        rubles,
    })
}
