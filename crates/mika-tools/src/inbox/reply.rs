use super::*;
use mika_core::{
    dispatch_once::{AttemptId, Block, Delivery, ReplyAttempt},
    storage::Db,
};
use std::sync::atomic::AtomicBool;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Sending,
    Accepted,
    Refused,
    Unknown,
}
pub struct Reply {
    pub(crate) feed: Feed,
    pub(crate) original: Incoming,
    pub(crate) text: String,
    pub(crate) stop: CancellationToken,
    id: u64,
    pub(super) lease: Option<VoiceLease>,
    attempt: ReplyAttempt,
    spent: AtomicBool,
}
impl Reply {
    pub fn feed(&self) -> &Feed {
        &self.feed
    }
    pub fn spent(&self) -> bool {
        self.spent.load(Ordering::Acquire)
    }
    pub(crate) fn reserve(&self, db: &Db, recheck: &Incoming) -> Result<AttemptId> {
        if self.lease.as_ref().is_some_and(|l| !l.active())
            || self.stop.is_cancelled()
            || self.original != *recheck
            || !recheck.can_reply
            || recheck.outgoing
        {
            return Err(Error::Changed);
        }
        let id = self
            .attempt
            .reserve(db, self.feed.source.provider(), &recheck.author)
            .map_err(|e| match e {
                Block::Denied => Error::Denied,
                Block::Storage => Error::Storage,
                _ => Error::Changed,
            })?;
        self.spent.store(true, Ordering::Release);
        if self.lease.as_ref().is_some_and(|l| !l.active()) || self.stop.is_cancelled() {
            let _ = id.resolve(db, Delivery::Refused);
            return Err(Error::Expired);
        }
        Ok(id)
    }
}
impl Overview {
    /// Called by the native button or the local visible-draft voice guard,
    /// after the owner has reviewed a particular draft. No raw payload arguments.
    pub fn take_reply(&mut self, ticket: u64) -> Result<Reply> {
        self.prune();
        let draft = self
            .draft
            .as_ref()
            .filter(|d| d.ticket == ticket)
            .ok_or(Error::Changed)?;
        let row = self
            .entries
            .iter_mut()
            .find(|e| e.id == draft.id)
            .ok_or(Error::Changed)?;
        if row.resolved || row.outcome.is_some() || row.data.outgoing || !row.data.can_reply {
            return Err(Error::Denied);
        }
        let subscription = self
            .feeds
            .iter()
            .find(|s| s.feed.slot == row.slot)
            .ok_or(Error::Expired)?;
        let feed = subscription.feed.clone();
        let stop = self
            .orders
            .source_lifetime(feed.binding)
            .ok_or(Error::Expired)?;
        let reply = Reply {
            feed,
            original: row.data.clone(),
            text: draft.text.clone(),
            stop,
            id: row.id,
            lease: None,
            attempt: ReplyAttempt::new().map_err(|_| Error::Storage)?,
            spent: AtomicBool::new(false),
        };
        row.outcome = Some(Outcome::Sending);
        self.discard();
        Ok(reply)
    }
    pub fn complete(&mut self, reply: &Reply, result: Delivery) {
        self.prune();
        let Some(row) = self
            .entries
            .iter_mut()
            .find(|e| e.id == reply.id && e.outcome == Some(Outcome::Sending))
        else {
            return;
        };
        row.outcome = Some(match result {
            Delivery::Confirmed => Outcome::Accepted,
            Delivery::Refused => Outcome::Refused,
            Delivery::Unknown => Outcome::Unknown,
        });
        self.revision = serial();
    }
    pub fn interrupted(&mut self, reply: &Reply) {
        if reply.spent() {
            self.complete(reply, Delivery::Unknown);
            return;
        }
        self.prune();
        let Some(row) = self
            .entries
            .iter_mut()
            .find(|e| e.id == reply.id && e.outcome == Some(Outcome::Sending))
        else {
            return;
        };
        row.outcome = None;
        if self.draft.is_none() {
            self.draft = Some(Draft {
                id: reply.id,
                text: reply.text.clone(),
                ticket: serial(),
            });
        }
        self.revision = serial();
    }
}
