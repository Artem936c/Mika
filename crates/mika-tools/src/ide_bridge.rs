//! One explicitly paired, local IDE tab bound to one project review.
//! No client-provided paths, source text, workspace commands or save verbs.
use crate::project_snapshot::{IdeTarget as Target, ProjectReviews};
use mika_core::{ide_session::Document, project_scope::ProjectScope};
use parking_lot::Mutex;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::sync::{mpsc, oneshot, watch};
use tokio_util::sync::CancellationToken;

mod control;
mod fallback;
pub use fallback::{Choice, Fragment, WindowPicker};
mod model;
#[cfg(test)]
mod tests;
mod windows;
mod wire;

use control::{Broker, Evidence};
#[cfg(test)]
use model::selection;
use model::{replacement, Observed};
pub use model::{
    Action, Diagnostic, Failure, Hint, Invitation, Outcome, Phase, Proposal, Stack, Status, View,
};

struct Call {
    action: Action,
    answer: oneshot::Sender<Result<Outcome, Failure>>,
}

struct Slot {
    key: u64,
    id: String,
    stop: CancellationToken,
    closed: CancellationToken,
    scope: ProjectScope,
    calls: mpsc::Sender<Call>,
    state: watch::Receiver<Status>,
    mutation: Arc<AtomicBool>,
}

impl Slot {
    fn accepts(&self, key: u64, id: &str) -> bool {
        self.key == key && self.id == id && self.scope.active() && !self.closed.is_cancelled()
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

#[derive(Clone, Default)]
pub struct IdeBridge(Arc<Mutex<Option<Slot>>>);

impl IdeBridge {
    pub async fn pair(
        &self,
        reviews: ProjectReviews,
        key: u64,
        file: usize,
    ) -> Result<Invitation, Failure> {
        self.pair_with(reviews.clone(), key, file, Box::new(reviews))
            .await
    }

    async fn pair_with(
        &self,
        reviews: ProjectReviews,
        key: u64,
        file: usize,
        evidence: Box<dyn Evidence>,
    ) -> Result<Invitation, Failure> {
        let selected = reviews.clone();
        let (target, lease) =
            tokio::task::spawn_blocking(move || selected.paired_target(key, file))
                .await
                .map_err(|_| Failure::Closed)??;
        let (pending, code) = wire::Pending::bind().await?;
        let id = wire::random_id()?;
        let stop = CancellationToken::new();
        let closed = target.closed.clone();
        let scope = target.scope.clone();
        let mutation = Arc::new(AtomicBool::new(false));
        let (tx, calls) = mpsc::channel(1);
        let (state, status) = watch::channel(Status::empty(Phase::Pairing));
        {
            let mut slot = self.0.lock();
            if !target.active() {
                return Err(Failure::Revoked);
            }
            if slot.as_ref().is_some_and(|s| {
                s.scope.active() && !s.closed.is_cancelled() && s.mutation.load(Ordering::Acquire)
            }) {
                return Err(Failure::Busy);
            }
            *slot = Some(Slot {
                key,
                id: id.clone(),
                stop: stop.clone(),
                closed: closed.clone(),
                scope: scope.clone(),
                calls: tx,
                state: status,
                mutation: mutation.clone(),
            });
        }
        let broker = Broker {
            target,
            lease,
            reviews,
            evidence,
            calls,
            state: state.clone(),
            mutation: mutation.clone(),
        };
        tokio::spawn(async move {
            let result = tokio::select! {
                biased;
                _ = stop.cancelled() => Err(Failure::Revoked),
                _ = closed.cancelled() => Err(Failure::Revoked),
                _ = scope.revoked() => Err(Failure::Revoked),
                result = broker.serve(pending) => result,
            };
            let unknown = mutation.swap(false, Ordering::AcqRel);
            let mut final_state = Status::empty(if unknown {
                Phase::Unknown
            } else {
                Phase::Closed
            });
            final_state.reason = Some(if unknown {
                Failure::Unknown
            } else {
                result.err().unwrap_or(Failure::Closed)
            });
            state.send_replace(final_state);
        });
        Ok(Invitation { id, code })
    }

    pub fn status(&self, key: u64, id: &str) -> Result<Status, Failure> {
        let state = self.0.lock();
        let slot = state
            .as_ref()
            .filter(|s| s.accepts(key, id))
            .ok_or(Failure::Revoked)?;
        let status = slot.state.borrow().clone();
        Ok(status)
    }

    pub async fn call(&self, key: u64, id: &str, action: Action) -> Result<Outcome, Failure> {
        let (tx, answer) = oneshot::channel();
        let changing = matches!(action, Action::Apply { .. });
        {
            let state = self.0.lock();
            let slot = state
                .as_ref()
                .filter(|s| s.accepts(key, id))
                .ok_or(Failure::Revoked)?;
            let status = slot.state.borrow();
            if !matches!(status.phase, Phase::Active | Phase::Changed) {
                return Err(status.reason.unwrap_or(Failure::Busy));
            }
            slot.calls
                .try_send(Call { action, answer: tx })
                .map_err(|_| Failure::Busy)?;
        }
        let result = answer.await.map_err(|_| {
            if changing {
                Failure::Unknown
            } else {
                Failure::Closed
            }
        })??;
        self.status(key, id)?;
        Ok(result)
    }

    pub fn disconnect(&self, key: u64, id: &str) -> bool {
        let mut state = self.0.lock();
        if state.as_ref().is_some_and(|s| s.key == key && s.id == id) {
            state.take();
            true
        } else {
            false
        }
    }
}
