//! The only thread that owns the TDLib client. Never returns raw TDLib
//! objects or error text to logs, settings, prompts or tool messages.
pub(super) mod inbox;
use super::login::Login;
use super::protocol::{voice_request, Directory, Receipt};
use super::{Delivery, Error, Job, Json, Result, Status, Transfer, Verified, Visible};
use mika_core::dispatch_once::Block;
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::io::Write;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

pub(super) struct Worker<J> {
    pipe: J,
    login: Login,
    directory: Directory,
    status: Arc<Mutex<Status>>,
    disconnect: CancellationToken,
    sequence: u64,
    online: bool,
}
impl<J: Json> Worker<J> {
    pub(super) fn new(
        pipe: J,
        login: Login,
        status: Arc<Mutex<Status>>,
        disconnect: CancellationToken,
    ) -> Self {
        Self {
            pipe,
            login,
            directory: Directory::default(),
            status,
            disconnect,
            sequence: 0,
            online: false,
        }
    }

    fn receive(&mut self, wait: f64) -> Result<Option<Value>> {
        let Some(v) = self.pipe.receive(wait)? else {
            return Ok(None);
        };
        if v["@type"] == "updateConnectionState" {
            self.online = v["state"]["@type"] == "connectionStateReady";
        }
        self.directory.event(&v);
        if v["@type"] == "updateAuthorizationState"
            || v["@extra"].as_str().is_some_and(|s| s.starts_with("auth."))
        {
            if v["@type"] == "user" && v["@extra"] == "auth.me" {
                self.directory
                    .event(&json!({"@type":"updateUser","user":v}));
            }
            let order = self.login.event(&v)?;
            if !self.disconnect.is_cancelled() {
                *self.status.lock() = self.login.status.clone();
                if let Some(order) = order {
                    self.pipe.send(&order)?;
                }
            }
        }
        Ok(Some(v))
    }

    pub(super) fn run(&mut self, queue: mpsc::Receiver<Job>) -> Result<()> {
        let began = Instant::now();
        let mut greeted = false;
        loop {
            if self.disconnect.is_cancelled() {
                return self.close(self.login.ready());
            }
            if self.login.ready() {
                greeted = true;
            }
            if !greeted && began.elapsed() > Duration::from_secs(240) {
                self.close(false)?;
                return Err(Error::Timeout);
            }
            match queue.try_recv() {
                Ok(Job::Inbox(request)) => self.inbox(*request),
                Ok(Job::Password(secret)) => {
                    if let Ok(request) = self.login.password(secret.expose()) {
                        *self.status.lock() = self.login.status.clone();
                        self.pipe.send(&request)?;
                    }
                }
                Ok(Job::Check(visible, owner, cancel, reply)) => {
                    if !reply.is_closed() {
                        let result = self.resolve(visible, || {
                            reply.is_closed() || cancel.is_cancelled() || owner.goal().is_none()
                        });
                        let _ = reply.send(result);
                    }
                }
                Ok(Job::Deliver(transfer, reply)) => {
                    if !reply.is_closed() {
                        let result = self.send(*transfer, || reply.is_closed());
                        let _ = reply.send(result);
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => return self.close(false),
                Err(mpsc::TryRecvError::Empty) => {}
            }
            self.receive(0.035)?;
        }
    }

    fn close(&mut self, revoke: bool) -> Result<()> {
        self.pipe
            .send(&json!({"@type":if revoke{"logOut"}else{"close"},"@extra":"auth.logout"}))?;
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(12) {
            match self.receive(0.05) {
                Err(Error::Closed) => return Ok(()),
                Err(e) => return Err(e),
                _ => {}
            }
        }
        Err(Error::Timeout)
    }

    fn live(&self) -> Result<()> {
        if self.disconnect.is_cancelled() {
            return Err(Error::Stopped);
        }
        if !self.login.ready() || !self.online {
            return Err(Error::Unbound);
        }
        Ok(())
    }
    fn tag(&mut self) -> String {
        self.sequence = self.sequence.wrapping_add(1);
        format!("owner.{}", self.sequence)
    }
    fn read(
        &mut self,
        mut request: Value,
        until: Instant,
        abandoned: &impl Fn() -> bool,
    ) -> Result<Value> {
        if abandoned() {
            return Err(Error::Stopped);
        }
        self.live()?;
        let tag = self.tag();
        request["@extra"] = json!(tag);
        self.pipe.send(&request)?;
        while Instant::now() < until {
            if abandoned() {
                return Err(Error::Stopped);
            }
            self.live()?;
            if let Some(item) = self.receive(0.025)? {
                if item["@extra"] == tag {
                    if item["@type"] == "error" {
                        return Err(Error::Unbound);
                    }
                    return Ok(item);
                }
            }
        }
        Err(Error::Timeout)
    }

    fn resolve(&mut self, visible: Visible, abandoned: impl Fn() -> bool) -> Result<Verified> {
        self.live()?;
        let until = Instant::now() + Duration::from_secs(7);
        let n = self.directory.lookup(&visible)?;
        // Only after full visible navigation. No search, contact requests,
        // opening by ID, guessed IDs, imported sessions or lookups by name.
        let me = self.read(json!({"@type":"getMe"}), until, &abandoned)?;
        let user = self.read(json!({"@type":"getUser","user_id":n}), until, &abandoned)?;
        let chat = self.read(json!({"@type":"getChat","chat_id":n}), until, &abandoned)?;
        self.live()?;
        let binding = self.directory.validate(&visible, &me, &user, &chat)?;
        Ok(Verified {
            binding,
            changes: self.directory.changed,
            checked: Instant::now(),
        })
    }

    fn send(&mut self, item: Transfer, abandoned: impl Fn() -> bool) -> Result<Delivery> {
        self.live()?;
        // Consume queued updates first, including a disconnect or a draft.
        // If busy, fail closed instead of freezing the UI on a large queue.
        for i in 0..128 {
            if self.receive(0.)?.is_none() {
                break;
            }
            if i == 127 {
                return Err(Error::Changed);
            }
        }
        let Transfer {
            verified,
            owner,
            window,
            frame,
            bound,
            clip,
            db,
            cancel,
        } = item;
        if !self.login.ready()
            || self.directory.changed != verified.changes
            || window.source.id != verified.binding.window
        {
            return Err(Error::Changed);
        }
        let mut file = tempfile::Builder::new()
            .prefix("mika-note-")
            .suffix(".ogg")
            .tempfile()
            .map_err(|_| Error::Storage)?;
        file.write_all(&clip.audio)
            .and_then(|_| file.flush())
            .map_err(|_| Error::Storage)?;
        let path = file.path().to_str().ok_or(Error::Storage)?;
        let mut request = voice_request(&verified.binding, path, clip.millis);
        let tag = self.tag();
        request["@extra"] = json!(tag);
        window.unchanged(&frame).map_err(|_| Error::Changed)?;
        self.live()?;
        if abandoned()
            || cancel.is_cancelled()
            || verified.checked.elapsed() > Duration::from_secs(2)
        {
            return Err(Error::Stopped);
        }
        let (id, posted) = bound
            .post_once(&db, &owner, &cancel, &clip.audio, || {
                if abandoned() || self.disconnect.is_cancelled() {
                    return Err(Error::Stopped);
                }
                self.pipe.send(&request)
            })
            .map_err(|err| match err {
                Block::Denied | Block::DraftOnly => Error::Denied,
                Block::Changed => Error::Changed,
                Block::Spent => Error::Spent,
                Block::Storage => Error::Storage,
            })?;
        if posted == Err(Error::Stopped) {
            let _ = id.resolve(&db, Delivery::Refused);
            return Err(Error::Stopped);
        }
        let mut result = Delivery::Unknown;
        if posted.is_ok() {
            let start = Instant::now();
            let mut receipt = Receipt::new(&verified.binding, clip.millis);
            while !cancel.is_cancelled()
                && !self.disconnect.is_cancelled()
                && !abandoned()
                && start.elapsed() < Duration::from_secs(25)
            {
                let v = match self.receive(0.035) {
                    Ok(Some(v)) => v,
                    Ok(None) => continue,
                    Err(_) => break,
                };
                let outcome = if v["@extra"] == tag {
                    receipt.response(&v)
                } else {
                    receipt.update(&v)
                };
                if let Some(outcome) = outcome {
                    result = outcome;
                    break;
                }
            }
        }
        // Only server confirmation counts. The durable unknown record is
        // already present if the reply never arrives or persistence fails.
        let _ = id.resolve(&db, result);
        drop(file);
        Ok(result)
    }
}
