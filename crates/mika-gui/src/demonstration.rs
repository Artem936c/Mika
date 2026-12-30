//! The demonstration belongs to a local island picker and one work order.
//! A stopped draft carries only typed steps. It cannot restart a sensor.
use crate::{app::Ctx, strings::tr};
use mika_core::{
    demo::{Status, MAX_WINDOWS},
    policy::RuleDecision,
    work_order::{current, LocalRequest, Phase, WindowSource},
};
use mika_tools::{
    demonstration::{Edit, Feed, View},
    observation,
    widget_region::hub::Choice,
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tauri::WebviewWindow;
use tokio::sync::oneshot;
type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Error {
    Blocked,
    Busy,
    Stale,
    Unavailable,
}
#[derive(Default, Clone)]
pub struct Host(Arc<Mutex<Session>>);
#[derive(Default)]
struct Session {
    issued: u64,
    waiting: Option<Picker>,
    running: Option<Arc<Feed>>,
    last: Option<View>,
    touched: Option<Instant>,
    starting: bool,
}
struct Picker {
    slots: Vec<(u64, WindowSource)>,
    until: Instant,
    permit: LocalRequest,
}
#[derive(Serialize)]
pub struct Reply {
    choices: Vec<Choice>,
    view: Option<View>,
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    List,
    Forget,
    Read,
    Start {
        tokens: Vec<u64>,
    },
    Update {
        task: u64,
        revision: u64,
        change: Edit,
    },
    End {
        task: u64,
    },
    Discard {
        task: u64,
    },
}
fn permitted(ctx: &Ctx) -> bool {
    let c = ctx.config.lock();
    !c.voice.on_call
        && ctx.session.orders.control_available()
        && !c.tools.disabled_groups.iter().any(|g| g == "windows")
}
fn visible(ctx: &Ctx, s: &WindowSource) -> bool {
    s.id.pid != std::process::id()
        && !s.process.eq_ignore_ascii_case(&mika_tools::own_process())
        && !s.process.trim().is_empty()
        && matches!(
            ctx.rules.find("ui_read", &s.process),
            Ok(None | Some(RuleDecision::Allow))
        )
}

impl Host {
    pub fn stop(&self) {
        let mut s = self.0.lock();
        s.waiting = None;
        s.starting = false;
        s.issued += 1;
        if let Some(feed) = s.running.take() {
            feed.close();
            s.last = Some(feed.view());
        }
    }
    fn read(&self) -> Option<View> {
        let mut s = self.0.lock();
        s.touched = Some(Instant::now());
        s.running
            .as_ref()
            .map(|r| r.view())
            .or_else(|| s.last.clone())
    }
    fn list(ctx: &Ctx) -> Result<Vec<Choice>> {
        let permit = ctx.session.orders.queue_local();
        let env = ctx.tool_env();
        let list: Vec<_> = env
            .windows
            .list()
            .into_iter()
            .take(96)
            .filter_map(|w| observation::select(&*env.windows, &w).ok())
            .filter(|s| visible(ctx, s))
            .collect();
        if !permitted(ctx) {
            return Err(Error::Blocked);
        }
        let mut state = ctx.demo.0.lock();
        if state.running.is_some() || state.starting {
            return Err(Error::Busy);
        }
        if !permit.is_current() {
            return Err(Error::Blocked);
        }
        let mut slots = vec![];
        let mut choices = vec![];
        for source in list {
            state.issued += 1;
            let token = state.issued;
            choices.push(Choice {
                token,
                title: source.title.clone(),
                process: source.process.clone(),
            });
            slots.push((token, source));
        }
        state.waiting = Some(Picker {
            permit,
            slots,
            until: Instant::now() + Duration::from_secs(60),
        });
        Ok(choices)
    }
    fn take(&self, tokens: Vec<u64>) -> Result<(LocalRequest, Vec<WindowSource>, u64)> {
        if tokens.is_empty() || tokens.len() > MAX_WINDOWS {
            return Err(Error::Stale);
        }
        let mut s = self.0.lock();
        if s.running.is_some() || s.starting || s.last.as_ref().is_some_and(|v| !v.steps.is_empty())
        {
            return Err(Error::Busy);
        }
        let mut p = s.waiting.take().ok_or(Error::Stale)?;
        if Instant::now() > p.until || !p.permit.is_current() {
            return Err(Error::Stale);
        }
        let mut windows = vec![];
        for token in tokens {
            let i = p
                .slots
                .iter()
                .position(|(v, _)| *v == token)
                .ok_or(Error::Stale)?;
            windows.push(p.slots.swap_remove(i).1);
        }
        s.issued += 1;
        s.starting = true;
        Ok((p.permit, windows, s.issued))
    }
    fn age(&self, epoch: u64) -> bool {
        let state = self.0.lock();
        epoch == state.issued
            && state
                .touched
                .is_some_and(|t| t.elapsed() < Duration::from_secs(95))
    }
    async fn start(ctx: Arc<Ctx>, tokens: Vec<u64>) -> Result<()> {
        let host = ctx.demo.clone();
        let (permit, windows, epoch) = host.take(tokens)?;
        let cancel = permit.cancel_handle();
        let (tx, rx) = oneshot::channel();
        tokio::spawn(async move {
            let label = tr("demo.order");
            let job = ctx.demo.clone();
            let _ = permit
                .run(&label, async move {
                    let order = current().ok_or(Error::Stale)?;
                    if !permitted(&ctx) || !windows.iter().all(|w| visible(&ctx, w)) {
                        return Err(Error::Blocked);
                    }
                    let feed = Arc::new(
                        Feed::new(
                            ctx.tool_env().windows.clone(),
                            order.orders.clone(),
                            order.stamp,
                            windows.clone(),
                        )
                        .ok_or(Error::Stale)?,
                    );
                    {
                        let mut s = job.0.lock();
                        if s.issued != epoch || !s.starting {
                            return Err(Error::Stale);
                        }
                        s.running = Some(feed.clone());
                        s.last = None;
                        s.starting = false;
                        s.touched = Some(Instant::now());
                    }
                    order.progress(Phase::Doing);
                    let watch = feed.clone();
                    let (ready, registered) = oneshot::channel();
                    let worker = std::thread::Builder::new()
                        .name("mika-show".into())
                        .spawn(move || {
                            mika_tools::win::watch_demo(watch, |ok| {
                                let _ = ready.send(ok);
                            });
                        })
                        .map_err(|_| Error::Unavailable)?;
                    if !registered.await.unwrap_or(false) || !feed.live() {
                        return Err(Error::Unavailable);
                    }
                    tx.send(()).map_err(|_| Error::Stale)?;
                    loop {
                        tokio::select! {
                            biased;
                            _=order.revoked()=>return Err(Error::Stale),
                            _=tokio::time::sleep(Duration::from_millis(350))=>{}
                        }
                        if !feed.live() {
                            return Ok(());
                        }
                        if worker.is_finished()
                            || !job.age(epoch)
                            || !permitted(&ctx)
                            || !windows.iter().all(|w| visible(&ctx, w))
                        {
                            return Err(Error::Blocked);
                        }
                    }
                })
                .await;
            let mut state = host.0.lock();
            if state.issued == epoch {
                state.starting = false;
                if let Some(feed) = state.running.take() {
                    let mut view = feed.view();
                    feed.close();
                    view.active = None;
                    if view.status != Status::Replaced {
                        view.status = Status::Stopped
                    }
                    state.last = Some(view);
                }
            }
        });
        match tokio::time::timeout(Duration::from_secs(10), rx).await {
            Ok(Ok(())) => Ok(()),
            _ => {
                cancel.cancel();
                Err(Error::Unavailable)
            }
        }
    }
}

#[tauri::command]
pub async fn demonstration(
    window: WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    request: Request,
) -> Result<Reply> {
    if window.label() != "island" {
        return Err(Error::Blocked);
    }
    let host = &ctx.demo;
    if !permitted(&ctx) {
        host.stop();
        return Err(Error::Blocked);
    }
    let mut choices = vec![];
    match request {
        Request::List => {
            let owner = ctx.inner().clone();
            choices = tokio::task::spawn_blocking(move || Host::list(&owner))
                .await
                .map_err(|_| Error::Unavailable)??;
        }
        Request::Read => {}
        Request::Forget => host.0.lock().waiting = None,
        Request::Start { tokens } => Host::start(ctx.inner().clone(), tokens).await?,
        Request::Update {
            task,
            revision,
            change,
        } => {
            let state = host.0.lock();
            let feed = state
                .running
                .as_ref()
                .filter(|f| f.view().task == task)
                .ok_or(Error::Stale)?;
            if !feed.edit_at(Some(revision), change) {
                return Err(Error::Stale);
            }
        }
        Request::End { task } => {
            let mut state = host.0.lock();
            if state.running.as_ref().is_none_or(|f| f.view().task != task) {
                return Err(Error::Stale);
            }
            if let Some(feed) = state.running.take() {
                feed.close();
                state.last = Some(feed.view());
            }
        }
        Request::Discard { task } => {
            let mut state = host.0.lock();
            if state.last.as_ref().is_some_and(|v| v.task == task) {
                state.last = None
            } else {
                return Err(Error::Stale);
            }
        }
    }
    if !permitted(&ctx) {
        host.stop();
        return Err(Error::Blocked);
    }
    Ok(Reply {
        choices,
        view: host.read(),
    })
}
