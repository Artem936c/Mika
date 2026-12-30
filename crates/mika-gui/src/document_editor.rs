//! One short-lived STA per local editor review. No document path, process
//! handle, clipboard text or automation member name is accepted over IPC.
use crate::{app::Ctx, file_dialog, strings::tr};
use mika_core::work_order::LocalRequest;
use mika_tools::{
    document_editor::{Candidate, Editors, Error, Fragment, Result, Stage, Step, View},
    papers::Saved,
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Weak,
    },
    time::{Duration, Instant},
};
use tauri::WebviewWindow;
use tokio::sync::{oneshot, Semaphore};
use tokio_util::sync::CancellationToken;

const EXPIRY: Duration = Duration::from_secs(25);
// An unresponsive external COM server can outlive the UI timeout. Allow
// one handoff while the old worker exits, never unbounded STA creation.
static WORKERS: Semaphore = Semaphore::const_new(2);
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    List,
    Choose { slot: usize },
    Step { revision: u64, step: Step },
    Save { revision: u64, fragment: Fragment },
    Keep,
    End,
}
#[derive(Serialize)]
#[serde(untagged)]
pub enum Response {
    Choices(Vec<Candidate>),
    Snapshot(Box<View>),
    Saved(Saved),
    Ok(bool),
}
struct Message {
    owner: isize,
    request: Request,
    reply: oneshot::Sender<Result<Response>>,
}

#[derive(Default, Clone)]
pub struct Host(Arc<Mutex<Option<Arc<Task>>>>);
struct Task {
    token: u64,
    // Capture the physical stop generation at the initial click. A queued
    // list must not acquire access after double Esc, even before Choose.
    fence: LocalRequest,
    seen: Mutex<Instant>,
    stop: CancellationToken,
    busy: AtomicBool,
    sender: mpsc::SyncSender<Option<Message>>,
}
fn allowed(ctx: &Ctx) -> bool {
    let access = {
        let config = ctx.config.lock();
        !config.voice.on_call
            && !config
                .tools
                .disabled_groups
                .iter()
                .any(|g| matches!(g.as_str(), "files" | "windows" | "screen"))
    };
    access
        && !ctx.session.pause().is_on()
        && !ctx.session.orders.requesting_quiet()
        && ctx.session.orders.control_available()
}
impl Host {
    pub fn stop(&self) {
        if let Some(task) = self.0.lock().take() {
            task.cancel()
        }
    }
    pub fn active(&self) -> bool {
        self.0.lock().as_ref().is_some_and(|t| t.active())
    }
    fn start(&self, token: u64, ctx: Weak<Ctx>, fence: LocalRequest) -> Result<Arc<Task>> {
        let mut slot = self.0.lock();
        if slot.as_ref().is_some_and(|t| t.active()) {
            return Err(Error::Busy);
        }
        if let Some(old) = slot.take() {
            old.cancel()
        }
        let worker_slot = WORKERS.try_acquire().map_err(|_| Error::Busy)?;
        let (sender, receiver) = mpsc::sync_channel(1);
        let task = Arc::new(Task {
            token,
            fence,
            seen: Mutex::new(Instant::now()),
            stop: CancellationToken::new(),
            busy: AtomicBool::new(false),
            sender,
        });
        let worker = task.clone();
        std::thread::Builder::new()
            .name("document-editor".into())
            .spawn(move || {
                let _worker_slot = worker_slot;
                let _stop = worker.stop.clone().drop_guard();
                worker.run(ctx, receiver);
            })
            .map_err(|_| Error::Unavailable)?;
        *slot = Some(task.clone());
        Ok(task)
    }
}
impl Task {
    fn cancel(&self) {
        self.stop.cancel();
        let _ = self.sender.try_send(None);
    }
    fn active(&self) -> bool {
        !self.stop.is_cancelled() && self.seen.lock().elapsed() < EXPIRY && self.fence.is_current()
    }
    fn run(&self, weak: Weak<Ctx>, rx: mpsc::Receiver<Option<Message>>) {
        let mut editors: Option<Editors> = None;
        let mut success = false;
        while self.active() && editors.as_ref().is_none_or(Editors::active) {
            let msg = match rx.recv_timeout(Duration::from_millis(300)) {
                Ok(Some(v)) => v,
                Ok(None) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            };
            let Some(ctx) = weak.upgrade() else { break };
            let enabled = || self.active() && allowed(&ctx) && !msg.reply.is_closed();
            if !enabled() {
                break;
            }
            let result = match msg.request {
                Request::List if editors.is_none() => ctx.direct().editors().map(|opened| {
                    let list = opened.choices();
                    editors = Some(opened);
                    Response::Choices(list)
                }),
                request => editors
                    .as_mut()
                    .ok_or(Error::Stale)
                    .and_then(|ed| apply(&ctx, ed, msg.owner, request, &enabled)),
            };
            if !enabled() || editors.as_ref().is_some_and(|ed| !ed.active()) {
                break;
            }
            match &result {
                Ok(Response::Snapshot(v)) => {
                    success = matches!(v.stage, Stage::Applied | Stage::Undone)
                }
                Ok(Response::Saved(_)) => success = true,
                _ => {}
            }
            let stop = matches!(result, Err(Error::Stopped | Error::Stale)) || editors.is_none();
            if msg.reply.send(result).is_err() || stop {
                break;
            }
        }
        if let Some(opened) = editors {
            opened.finish(success)
        }
    }
    async fn send(&self, owner: isize, request: Request) -> Result<Response> {
        if self.busy.swap(true, Ordering::AcqRel) {
            return Err(Error::Busy);
        }
        let waiting = if matches!(request, Request::Save { .. }) {
            300
        } else {
            20
        };
        let (reply, rx) = oneshot::channel();
        let result = if self
            .sender
            .try_send(Some(Message {
                owner,
                request,
                reply,
            }))
            .is_err()
        {
            Err(Error::Stopped)
        } else {
            match tokio::time::timeout(Duration::from_secs(waiting), rx).await {
                Ok(Ok(result)) => result,
                Ok(Err(_)) => Err(Error::Stopped),
                Err(_) => Err(Error::Timeout),
            }
        };
        if matches!(result, Err(Error::Timeout | Error::Stopped | Error::Stale)) {
            self.cancel()
        }
        self.busy.store(false, Ordering::Release);
        result
    }
}
fn apply(
    ctx: &Ctx,
    editors: &mut Editors,
    owner: isize,
    request: Request,
    enabled: &dyn Fn() -> bool,
) -> Result<Response> {
    match request {
        Request::Choose { slot } => {
            let order = ctx
                .session
                .orders
                .queue_local()
                .visual(&tr("paper.editor.title"), true)
                .ok_or(Error::Stopped)?;
            editors
                .choose(slot, order, enabled)
                .map(|v| Response::Snapshot(Box::new(v)))
        }
        Request::Step { revision, step } => editors
            .step(revision, step, enabled)
            .map(|v| Response::Snapshot(Box::new(v))),
        Request::Save { revision, fragment } => {
            editors.check_fragment(revision, fragment)?;
            let name = tr("paper.editor.fragment");
            let path = file_dialog::pick_save(
                owner,
                &tr("paper.saving"),
                (&name, "*.txt"),
                &format!("{name}.txt"),
                "txt",
            )
            .map_err(|_| Error::Destination)?
            .ok_or(Error::Cancelled)?;
            if !enabled() {
                return Err(Error::Stopped);
            }
            editors
                .save(revision, fragment, &path, enabled)
                .map(Response::Saved)
        }
        _ => Err(Error::Invalid),
    }
}

#[tauri::command]
pub async fn editor_task(
    window: WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    token: u64,
    request: Request,
) -> Result<Response> {
    if window.label() != "island" || token == 0 {
        return Err(Error::Stopped);
    }
    let host = &ctx.papers.editor;
    if matches!(request, Request::End) {
        let mut active = host.0.lock();
        if active.as_ref().is_some_and(|t| t.token == token) {
            if let Some(task) = active.take() {
                task.cancel()
            }
        }
        return Ok(Response::Ok(true));
    }
    if !allowed(&ctx) {
        host.stop();
        return Err(Error::Stopped);
    }
    let task = if matches!(request, Request::List) {
        ctx.papers
            .with_free_desk(|| {
                host.start(
                    token,
                    Arc::downgrade(ctx.inner()),
                    ctx.session.orders.queue_local(),
                )
            })
            .ok_or(Error::Busy)??
    } else {
        host.0
            .lock()
            .as_ref()
            .filter(|t| t.token == token && t.active())
            .cloned()
            .ok_or(Error::Stopped)?
    };
    *task.seen.lock() = Instant::now();
    if matches!(request, Request::Keep) {
        return Ok(Response::Ok(true));
    }
    let owner = window.hwnd().map_err(|_| Error::Stopped)?.0 as isize;
    let result = task.send(owner, request).await;
    if !allowed(&ctx) {
        task.cancel();
        return Err(Error::Stopped);
    }
    if result.is_ok() && !task.active() {
        return Err(Error::Stopped);
    }
    result
}
