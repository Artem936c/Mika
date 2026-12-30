//! In-memory delivery simulator. There is no socket, URL resolver, remote
//! configuration, credential lookup, Git transport or external provider.
use crate::{
    project_git::valid_branch,
    project_snapshot::{sensitive, Reason},
};
use mika_core::{
    project_consent::{PullRequest, PullRequestApproval, Push, PushApproval, Refusal, Revision},
    work_order::Stamp,
};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Recipient {
    First,
    Second,
}
impl Recipient {
    fn project(self) -> &'static str {
        match self {
            Self::First => "mika/first",
            Self::Second => "mika/second",
        }
    }
    fn address(self) -> String {
        format!("local://{}", self.project())
    }
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize)]
pub struct Source {
    pub name: String,
    pub change: Revision,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Intent {
    Push {
        recipient: Recipient,
        branch: String,
        lose_reply: bool,
    },
    PullRequest {
        recipient: Recipient,
        branch: String,
        target: String,
        title: String,
        body: String,
        lose_reply: bool,
    },
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Operation {
    Push(Push),
    PullRequest(PullRequest),
}

#[derive(Clone, Debug, Serialize)]
pub struct Offer {
    pub ticket: String,
    pub intent: Intent,
    pub operation: Operation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Accepted,
    Declined,
    Unknown,
    Absent,
    Conflict,
}

#[derive(Clone, Debug, Serialize)]
pub struct Report {
    pub state: State,
    pub operation: Operation,
}

/// The two built-in recipients receive only the local metadata displayed in
/// the offer. They cannot read a worktree or represent a live remote.
#[derive(Default)]
struct Receiver {
    accepted: Vec<Operation>,
}

impl Receiver {
    fn has_push(&self, recipient: Recipient, branch: &str, change: &Revision) -> bool {
        let address = recipient.address();
        self.accepted.iter().any(|op| {
            matches!(op,Operation::Push(p) if
            p.address==address && p.destination==branch && &p.change==change)
        })
    }

    fn read(&self, operation: &Operation) -> State {
        let same_slot = |existing: &&Operation| match (existing, operation) {
            (Operation::Push(a), Operation::Push(b)) => {
                a.address == b.address && a.destination == b.destination
            }
            (Operation::PullRequest(a), Operation::PullRequest(b)) => {
                a.address == b.address
                    && a.project == b.project
                    && a.source == b.source
                    && a.target == b.target
            }
            _ => false,
        };
        match self.accepted.iter().find(same_slot) {
            Some(item) if item == operation => State::Accepted,
            Some(_) => State::Conflict,
            None => State::Absent,
        }
    }
    fn accept(&mut self, operation: &Operation, lose_reply: bool) -> State {
        if self.read(operation) != State::Absent {
            return State::Conflict;
        }
        self.accepted.push(operation.clone());
        if lose_reply {
            State::Unknown
        } else {
            self.read(operation)
        }
    }
}

enum Pending {
    Push(PushApproval),
    PullRequest(PullRequestApproval),
}
impl Pending {
    fn ticket(&self) -> &str {
        match self {
            Self::Push(p) => p.ticket(),
            Self::PullRequest(p) => p.ticket(),
        }
    }
}

#[derive(Default)]
pub(crate) struct Lab {
    receiver: Receiver,
    pending: Option<(Intent, Pending)>,
    pub(crate) latest: Option<Report>,
}

fn clean(text: &str, max: usize, multiline: bool) -> bool {
    !text.trim().is_empty()
        && text.len() <= max
        && !sensitive(text)
        && text.chars().all(|c| {
            !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                && (!c.is_control() || (multiline && c == '\n'))
        })
}

impl Intent {
    fn details(&self, source: &Source, receiver: &Receiver) -> Result<Operation, Reason> {
        let change = source.change.clone();
        match self {
            Self::Push {
                recipient, branch, ..
            } => {
                if !valid_branch(branch) || matches!(branch.as_str(), "main" | "stable") {
                    return Err(Reason::Conflict);
                }
                Ok(Operation::Push(Push {
                    address: recipient.address(),
                    source: source.name.clone(),
                    destination: branch.clone(),
                    prior: None,
                    change,
                }))
            }
            Self::PullRequest {
                recipient,
                branch,
                target,
                title,
                body,
                ..
            } => {
                if !receiver.has_push(*recipient, branch, &change)
                    || !matches!(target.as_str(), "main" | "stable")
                {
                    return Err(Reason::Unapproved);
                }
                if !clean(title, 320, false) || !clean(body, 4096, true) {
                    return Err(Reason::Private);
                }
                Ok(Operation::PullRequest(PullRequest {
                    project: recipient.project().into(),
                    address: recipient.address(),
                    source: branch.clone(),
                    target: target.clone(),
                    base: change.parent.clone(),
                    change,
                    title: title.clone(),
                    body: body.clone(),
                }))
            }
        }
    }
    fn lose_reply(&self) -> bool {
        match self {
            Self::Push { lose_reply, .. } | Self::PullRequest { lose_reply, .. } => *lose_reply,
        }
    }
}

fn refused(error: Refusal) -> Reason {
    match error {
        Refusal::Revoked => Reason::Revoked,
        Refusal::Changed => Reason::Changed,
        _ => Reason::Unapproved,
    }
}

impl Lab {
    pub(crate) fn invalidate(&mut self) {
        self.pending = None;
    }

    pub(crate) fn prepare(
        &mut self,
        owner: Stamp,
        revoked: &CancellationToken,
        source: &Source,
        intent: Intent,
    ) -> Result<Offer, Reason> {
        self.invalidate();
        if self
            .latest
            .as_ref()
            .is_some_and(|r| r.state == State::Unknown)
        {
            return Err(Reason::Unconfirmed);
        }
        if self.receiver.accepted.len() >= 32 {
            return Err(Reason::Limit);
        }
        let operation = intent.details(source, &self.receiver)?;
        if self.receiver.read(&operation) != State::Absent {
            return Err(Reason::Conflict);
        }
        let pending = match &operation {
            Operation::Push(p) => {
                Pending::Push(PushApproval::offer(owner, revoked, p.clone()).map_err(refused)?)
            }
            Operation::PullRequest(p) => Pending::PullRequest(
                PullRequestApproval::offer(owner, revoked, p.clone()).map_err(refused)?,
            ),
        };
        let ticket = pending.ticket().to_owned();
        self.pending = Some((intent.clone(), pending));
        Ok(Offer {
            ticket,
            intent,
            operation,
        })
    }

    pub(crate) fn decide(
        &mut self,
        owner: Stamp,
        source: &Source,
        ticket: &str,
        intent: Intent,
        approved: bool,
    ) -> Result<Report, Reason> {
        let (shown, pending) = self.pending.take().ok_or(Reason::Unapproved)?;
        if shown != intent {
            return Err(Reason::Changed);
        }
        let operation = intent.details(source, &self.receiver)?;
        let lose = intent.lose_reply();
        let result = match (pending, &operation) {
            (Pending::Push(grant), Operation::Push(push)) => {
                grant.decide(ticket, owner, push, approved, |p| {
                    self.receiver.accept(&Operation::Push(p.clone()), lose)
                })
            }
            (Pending::PullRequest(grant), Operation::PullRequest(request)) => {
                grant.decide(ticket, owner, request, approved, |p| {
                    self.receiver
                        .accept(&Operation::PullRequest(p.clone()), lose)
                })
            }
            _ => return Err(Reason::Unapproved),
        };
        let state = match result {
            Ok(actual) => actual,
            Err(Refusal::Declined) => State::Declined,
            Err(reason) => return Err(refused(reason)),
        };
        let result = Report { operation, state };
        self.latest = Some(result.clone());
        Ok(result)
    }

    /// A disconnected response can never automatically issue a second write.
    pub(crate) fn reconcile(&mut self) -> Result<Report, Reason> {
        let report = self
            .latest
            .as_mut()
            .filter(|s| s.state == State::Unknown)
            .ok_or(Reason::Unapproved)?;
        report.state = self.receiver.read(&report.operation);
        Ok(report.clone())
    }

    pub(crate) fn counts(&self) -> (usize, usize) {
        let sent = self
            .receiver
            .accepted
            .iter()
            .filter(|item| matches!(item, Operation::Push(_)))
            .count();
        (sent, self.receiver.accepted.len() - sent)
    }
}
