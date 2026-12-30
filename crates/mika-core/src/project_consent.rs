//! A reviewed local result can be offered for two independent actions.
//! Nothing here contacts a recipient, stores a credential or starts a retry.

use crate::work_order::Stamp;
use ring::rand::{SecureRandom, SystemRandom};
use serde::Serialize;
use std::{
    fmt::Write,
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

const TTL: Duration = Duration::from_secs(300);

/// A bounded, already checked change. Native code derives this inventory
/// from the local commit. The display never supplies the object IDs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Revision {
    pub parent: String,
    pub tree: String,
    pub commits: Vec<String>,
    pub version: String,
    pub files: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Push {
    pub address: String,
    pub source: String,
    pub destination: String,
    pub prior: Option<String>,
    pub change: Revision,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PullRequest {
    pub project: String,
    pub address: String,
    pub source: String,
    pub target: String,
    pub base: String,
    pub change: Revision,
    pub title: String,
    pub body: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Declined,
    Changed,
    Revoked,
    Expired,
    Unavailable,
}

// No Clone, serialization, generic public constructor or reusable session
// grant. A decision consumes the offer even on rejection or a changed ref.
pub struct Confirmation<T> {
    owner: Stamp,
    revoked: CancellationToken,
    created: Instant,
    ticket: String,
    exact: T,
}
pub type PushApproval = Confirmation<Push>;
pub type PullRequestApproval = Confirmation<PullRequest>;

impl PushApproval {
    pub fn offer(owner: Stamp, revoked: &CancellationToken, exact: Push) -> Result<Self, Refusal> {
        Self::new("push", owner, revoked, exact)
    }
}

impl PullRequestApproval {
    pub fn offer(
        owner: Stamp,
        revoked: &CancellationToken,
        exact: PullRequest,
    ) -> Result<Self, Refusal> {
        Self::new("pull_request", owner, revoked, exact)
    }
}

impl<T: Eq> Confirmation<T> {
    fn new(
        action: &str,
        owner: Stamp,
        revoked: &CancellationToken,
        exact: T,
    ) -> Result<Self, Refusal> {
        if revoked.is_cancelled() {
            return Err(Refusal::Revoked);
        }
        let mut bytes = [0; 24];
        SystemRandom::new()
            .fill(&mut bytes)
            .map_err(|_| Refusal::Unavailable)?;
        let mut ticket = format!("{action}_");
        for byte in bytes {
            write!(ticket, "{byte:02x}").map_err(|_| Refusal::Unavailable)?;
        }
        Ok(Self {
            owner,
            revoked: revoked.clone(),
            created: Instant::now(),
            ticket,
            exact,
        })
    }

    pub fn ticket(&self) -> &str {
        &self.ticket
    }

    pub fn decide<R>(
        self,
        ticket: &str,
        owner: Stamp,
        current: &T,
        approved: bool,
        once: impl FnOnce(&T) -> R,
    ) -> Result<R, Refusal> {
        if self.revoked.is_cancelled() {
            return Err(Refusal::Revoked);
        }
        if ticket != self.ticket || owner != self.owner || current != &self.exact {
            return Err(Refusal::Changed);
        }
        if self.created.elapsed() >= TTL {
            return Err(Refusal::Expired);
        }
        if !approved {
            return Err(Refusal::Declined);
        }
        if self.revoked.is_cancelled() {
            return Err(Refusal::Revoked);
        }
        Ok(once(&self.exact))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work_order::TaskId;
    use std::cell::Cell;

    fn push() -> Push {
        Push {
            address: "local://demo/reports".into(),
            source: "fix/esc".into(),
            destination: "review/esc".into(),
            prior: None,
            change: Revision {
                parent: "2a".repeat(20),
                tree: "c3".repeat(20),
                commits: vec!["e4".repeat(20)],
                version: "af".repeat(32),
                files: vec!["src/escape.rs".into()],
            },
        }
    }
    fn pr() -> PullRequest {
        let sent = push();
        PullRequest {
            project: "demo/reports".into(),
            address: sent.address,
            source: sent.destination,
            target: "main".into(),
            base: sent.change.parent.clone(),
            change: sent.change,
            title: "Include exactly 600 ms".into(),
            body: "The boundary includes two distinct physical presses.".into(),
        }
    }
    fn context() -> (Stamp, CancellationToken) {
        (
            Stamp {
                task_id: TaskId(12),
                epoch: 4,
            },
            CancellationToken::new(),
        )
    }

    #[test]
    fn old_or_unconfirmed_offers_never_start_an_operation() {
        let (owner, stop) = context();
        let mut offer = PushApproval::offer(owner, &stop, push()).unwrap();
        offer.created = Instant::now() - TTL;
        let ticket = offer.ticket().to_owned();
        let called = Cell::new(false);
        assert_eq!(
            offer.decide(&ticket, owner, &push(), true, |_| called.set(true)),
            Err(Refusal::Expired)
        );
        let denied = PushApproval::offer(owner, &stop, push()).unwrap();
        let ticket = denied.ticket().to_owned();
        assert_eq!(
            denied.decide(&ticket, owner, &push(), false, |_| called.set(true)),
            Err(Refusal::Declined)
        );
        assert!(!called.get());
    }

    #[test]
    fn push_consent_never_authorizes_pull_request() {
        let (owner, stop) = context();
        let proposal = push();
        let outbound = PushApproval::offer(owner, &stop, proposal.clone()).unwrap();
        let confirmation = outbound.ticket().to_owned();
        let review = PullRequestApproval::offer(owner, &stop, pr()).unwrap();
        assert_ne!(outbound.ticket(), review.ticket());
        let sends = Cell::new(0);
        let requests = Cell::new(0);
        let refused = review.decide(&confirmation, owner, &pr(), true, |_| requests.set(1));
        assert_eq!(refused, Err(Refusal::Changed));
        assert_eq!(requests.get(), 0);
        assert_eq!(
            outbound.decide(&confirmation, owner, &proposal, true, |checked| {
                assert_eq!(checked, &proposal);
                sends.set(sends.get() + 1);
            }),
            Ok(())
        );
        assert_eq!(sends.get(), 1);
        for changed in 0..7 {
            let offered = PushApproval::offer(owner, &stop, proposal.clone()).unwrap();
            let key = offered.ticket().to_owned();
            let mut actual = proposal.clone();
            match changed {
                0 => actual.address = "local://another/reports".into(),
                1 => actual.change.commits[0] = "34".repeat(20),
                2 => actual.destination = "main".into(),
                3 => actual.prior = Some(actual.change.parent.clone()),
                4 => actual.change.files.push("new.md".into()),
                5 => actual.change.tree = "ab".repeat(20),
                _ => actual.change.version = "8f".repeat(32),
            }
            assert_eq!(
                offered.decide(&key, owner, &actual, true, |_| sends.set(2)),
                Err(Refusal::Changed)
            );
        }
        for field in 0..6 {
            let offered = PullRequestApproval::offer(owner, &stop, pr()).unwrap();
            let key = offered.ticket().to_owned();
            let mut actual = pr();
            match field {
                0 => actual.target = "next".into(),
                1 => actual.source = "other".into(),
                2 => actual.title.push('!'),
                3 => actual.body.push('!'),
                4 => actual.project = "different/repo".into(),
                _ => actual.base = "43".repeat(20),
            }
            assert_eq!(
                offered.decide(&key, owner, &actual, true, |_| requests.set(1)),
                Err(Refusal::Changed)
            );
        }
        let offered = PullRequestApproval::offer(owner, &stop, pr()).unwrap();
        let key = offered.ticket().to_owned();
        assert_eq!(
            offered.decide(&key, owner, &pr(), false, |_| requests.set(1)),
            Err(Refusal::Declined)
        );
        let offered = PushApproval::offer(owner, &stop, push()).unwrap();
        let key = offered.ticket().to_owned();
        assert_eq!(
            offered.decide(&key, Stamp { epoch: 5, ..owner }, &push(), true, |_| sends
                .set(2)),
            Err(Refusal::Changed)
        );
        let offered = PushApproval::offer(owner, &stop, push()).unwrap();
        let key = offered.ticket().to_owned();
        let review = PullRequestApproval::offer(owner, &stop, pr()).unwrap();
        let accept = review.ticket().to_owned();
        stop.cancel();
        assert_eq!(
            offered.decide(&key, owner, &push(), true, |_| sends.set(2)),
            Err(Refusal::Revoked)
        );
        assert_eq!(
            review.decide(&accept, owner, &pr(), true, |_| requests.set(1)),
            Err(Refusal::Revoked)
        );
        assert!(PushApproval::offer(owner, &stop, push()).is_err());
        assert_eq!((sends.get(), requests.get()), (1, 0));
    }
}
