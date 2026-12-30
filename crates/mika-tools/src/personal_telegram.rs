//! A separate owner-authorized TDLib session for personal voice notes and scoped inbox reads.
//! No bot, Telegram Desktop session files, contact import or chat search.
mod login;
mod native;
mod protocol;
#[cfg(test)]
pub(crate) mod testing;
mod worker;
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Error {
    Library,
    Protocol,
    Changed,
    ExistingDraft,
    Unbound,
    Credentials,
    Storage,
    Login,
    Closed,
    Timeout,
    Stopped,
    Denied,
    Spent,
}

type Result<T> = std::result::Result<T, Error>;

trait Json {
    fn send(&mut self, request: &Value) -> Result<()>;
    fn receive(&mut self, seconds: f64) -> Result<Option<Value>>;
}

use crate::observation::{FrameId, WindowScope};
use crate::voice_note::VoiceClip;
pub use login::Status;
use mika_core::dispatch_once::{Binding, BoundNote, Delivery};
use mika_core::secrets::{Secret, SecretStore};
use mika_core::storage::Db;
use mika_core::work_order::{current, OrderContext};
use parking_lot::Mutex;
pub(crate) use protocol::Visible;
use std::path::PathBuf;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

impl Error {
    fn code(self) -> &'static str {
        match self {
            Self::Library => "library",
            Self::Storage => "storage",
            Self::Credentials => "credentials",
            Self::Timeout => "timeout",
            Self::Protocol => "protocol",
            _ => "login",
        }
    }
}

struct Verified {
    binding: Binding,
    changes: u64,
    checked: Instant,
}
pub(crate) struct Staged {
    verified: Verified,
    worker: mpsc::SyncSender<Job>,
}

struct Transfer {
    verified: Verified,
    owner: OrderContext,
    window: WindowScope,
    frame: FrameId,
    bound: BoundNote,
    clip: VoiceClip,
    db: Arc<Db>,
    cancel: CancellationToken,
}

enum Job {
    Inbox(Box<worker::inbox::Request>),
    Password(Secret),
    Check(
        Visible,
        OrderContext,
        CancellationToken,
        oneshot::Sender<Result<Verified>>,
    ),
    Deliver(Box<Transfer>, oneshot::Sender<Result<Delivery>>),
}

struct Handle {
    sender: mpsc::SyncSender<Job>,
    status: Arc<Mutex<Status>>,
    disconnect: CancellationToken,
    finished: CancellationToken,
}
impl Handle {
    fn pair() -> (Self, mpsc::Receiver<Job>) {
        let (sender, rx) = mpsc::sync_channel(4);
        (
            Self {
                sender,
                status: Arc::new(Mutex::new(Status::new("starting"))),
                disconnect: CancellationToken::new(),
                finished: CancellationToken::new(),
            },
            rx,
        )
    }
}

fn library_dir() -> Result<PathBuf> {
    let exe = std::env::current_exe().map_err(|_| Error::Library)?;
    let dir = exe.parent().ok_or(Error::Library)?.join("telegram");
    if !dir.join("tdjson.dll").is_file() {
        return Err(Error::Library);
    }
    Ok(dir)
}

#[derive(Default, Clone)]
pub struct Personal {
    handle: Arc<Mutex<Option<Handle>>>,
}

impl Personal {
    pub fn status(&self, secrets: &dyn SecretStore) -> Status {
        let active = self.handle.lock().as_ref().map(|h| h.status.lock().clone());
        let mut view = active.unwrap_or_else(|| {
            Status::new(if library_dir().is_ok() {
                "idle"
            } else {
                "missing"
            })
        });
        if matches!(view.phase, "idle" | "error") {
            view.remembered = secrets.get(login::APP_KEY).ok().flatten().is_some();
        }
        view
    }

    /// Only an explicit click in the local settings starts the worker. The
    /// microphone, a model call and the bot bridge cannot sign in or resume.
    pub fn connect(
        &self,
        secrets: Arc<dyn SecretStore>,
        id: i32,
        hash: Secret,
        remember: bool,
    ) -> Status {
        match self.start(secrets.clone(), id, hash, remember) {
            Ok(()) => self.status(secrets.as_ref()),
            Err(error) => Status::failed(error.code()),
        }
    }

    fn start(
        &self,
        secrets: Arc<dyn SecretStore>,
        id: i32,
        hash: Secret,
        remember: bool,
    ) -> Result<()> {
        let mut slot = self.handle.lock();
        if slot.as_ref().is_some_and(|h| !h.finished.is_cancelled()) {
            return Ok(());
        }
        let library = library_dir()?;
        let (id, hash) = if id == 0 && hash.is_empty() {
            let app = secrets
                .get(login::APP_KEY)
                .map_err(|_| Error::Storage)?
                .ok_or(Error::Credentials)?;
            let (id, hash) = app.expose().split_once(':').ok_or(Error::Credentials)?;
            (
                id.parse().map_err(|_| Error::Credentials)?,
                Secret::new(hash),
            )
        } else {
            (id, hash)
        };
        let base = mika_core::paths::logs_dir();
        let path = base
            .parent()
            .ok_or(Error::Storage)?
            .join("personal-telegram");
        let login = login::Login::new(&path, &*secrets, id, hash.clone())?;
        if remember {
            secrets
                .set(
                    login::APP_KEY,
                    &Secret::new(format!("{id}:{}", hash.expose())),
                )
                .map_err(|_| Error::Storage)?;
        } else {
            secrets.delete(login::APP_KEY).map_err(|_| Error::Storage)?;
        }
        let (handle, rx) = Handle::pair();
        let status = handle.status.clone();
        let disconnect = handle.disconnect.clone();
        let finished = handle.finished.clone();
        std::thread::Builder::new()
            .name("mika-personal-tg".into())
            .spawn(move || {
                let _done = finished.drop_guard();
                let result = (|| {
                    let api = native::Api::load(&library)?;
                    let mut client = native::Client::new(&api)?;
                    // Initialize the native client without a username, a bot or a phone.
                    client.send(
                        &serde_json::json!({"@type":"getAuthorizationState","@extra":"initial"}),
                    )?;
                    let mut worker = worker::Worker::new(client, login, status.clone(), disconnect);
                    worker.run(rx)
                })();
                *status.lock() = match result {
                    Ok(()) | Err(Error::Closed) => Status::new("idle"),
                    Err(error) => Status::failed(error.code()),
                };
            })
            .map_err(|_| Error::Login)?;
        *slot = Some(handle);
        Ok(())
    }

    pub fn password(&self, secret: Secret) -> bool {
        self.handle.lock().as_ref().is_some_and(|h| {
            !h.disconnect.is_cancelled()
                && h.status.lock().phase == "password"
                && h.sender.try_send(Job::Password(secret)).is_ok()
        })
    }
    pub fn disconnect(&self, secrets: &dyn SecretStore) -> Status {
        if let Some(handle) = self
            .handle
            .lock()
            .as_ref()
            .filter(|h| !h.finished.is_cancelled())
        {
            handle.disconnect.cancel();
            *handle.status.lock() = Status::new("closing");
        }
        if secrets.delete(login::APP_KEY).is_err() {
            return Status::failed("storage");
        }
        self.status(secrets)
    }

    pub(crate) async fn stage(
        &self,
        visible: Visible,
        cancel: CancellationToken,
    ) -> Result<Staged> {
        let owner = current().ok_or(Error::Stopped)?;
        let sender = self
            .handle
            .lock()
            .as_ref()
            .filter(|h| !h.disconnect.is_cancelled() && h.status.lock().phase == "ready")
            .map(|h| h.sender.clone())
            .ok_or(Error::Unbound)?;
        let (tx, rx) = oneshot::channel();
        sender
            .try_send(Job::Check(visible, owner, cancel, tx))
            .map_err(|_| Error::Unbound)?;
        let verified = tokio::time::timeout(Duration::from_secs(9), rx)
            .await
            .map_err(|_| Error::Timeout)?
            .map_err(|_| Error::Unbound)??;
        Ok(Staged {
            verified,
            worker: sender,
        })
    }
}

impl Staged {
    /// Invoke only after the fresh header check. The exact worker, source,
    /// account, audio and permission are all frozen before the hand-off.
    pub(crate) async fn deliver(
        self,
        db: Arc<Db>,
        window: WindowScope,
        clip: VoiceClip,
        cancel: CancellationToken,
    ) -> Result<Delivery> {
        let owner = current().ok_or(Error::Stopped)?;
        let goal = owner.goal().ok_or(Error::Stopped)?;
        let intent = goal
            .voice_note()
            .filter(|i| i.explicit_send())
            .ok_or(Error::Denied)?;
        let frame = window.verify().map_err(|_| Error::Changed)?;
        if window.source.id != self.verified.binding.window
            || self.verified.checked.elapsed() > Duration::from_secs(2)
        {
            return Err(Error::Changed);
        }
        let bound = intent.bind(self.verified.binding.clone(), &clip.audio);
        let item = Transfer {
            verified: self.verified,
            owner,
            window,
            frame,
            bound,
            clip,
            db,
            cancel,
        };
        let (tx, rx) = oneshot::channel();
        self.worker
            .try_send(Job::Deliver(Box::new(item), tx))
            .map_err(|_| Error::Stopped)?;
        // A dropped sender could have posted already. Never offer to retry.
        match tokio::time::timeout(Duration::from_secs(30), rx).await {
            Ok(Ok(answer)) => answer,
            _ => Ok(Delivery::Unknown),
        }
    }
}
