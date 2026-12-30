//! The read grant never becomes a write grant. An explicit local instruction
//! consumes one short-lived preview for the same selection and checked copy.
use super::{selection, write, FileView, Fragment, Projection, Selection};
use crate::{
    project_commands::{Program, Tool},
    project_git::{Branch, AUTHOR},
    project_review::{CommandLog, Verdict},
    project_run::{new_ticket, Active, CheckedTree, Drain, Recheck, SelectedTree, TICKET_TTL},
    project_snapshot::{GitState, ProjectReviews, ProjectSnapshot, Reason},
};
use serde::Serialize;
use std::{sync::atomic::Ordering, time::Instant};
use tokio_util::sync::CancellationToken;

#[derive(Clone, Debug, Serialize)]
pub struct Catalog {
    pub task_id: u64,
    pub epoch: u64,
    pub profile: usize,
    pub root: usize,
    pub fragments: Vec<Fragment>,
    pub git: bool,
    pub head: Option<String>,
    pub current_branch: Option<String>,
    pub owned: Vec<String>,
    pub running: Option<String>,
    pub last: Option<ChangeReceipt>,
    pub undo: Option<UndoInfo>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ChangePreview {
    pub ticket: Option<String>,
    pub task_id: u64,
    pub epoch: u64,
    pub root: usize,
    pub selection: Selection,
    pub views: Vec<FileView>,
    pub branch: Option<Branch>,
    pub author: Option<String>,
    pub tools: Vec<Tool>,
    pub probes: Vec<Program>,
    pub trees: Vec<SelectedTree>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ChangeReceipt {
    pub ticket: String,
    pub selection: Selection,
    pub written: Vec<String>,
    pub branch: Option<Branch>,
    pub probes: Vec<CommandLog>,
    pub checked: Vec<CheckedTree>,
    pub restored: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct UndoInfo {
    pub ticket: String,
    pub paths: Vec<String>,
}

struct Pending {
    ticket: String,
    created: Instant,
    projection: Projection,
    recheck: Option<Recheck>,
}

struct Revert {
    root: usize,
    profile: usize,
    info: UndoInfo,
    undo: write::Undo,
}

#[derive(Default)]
pub(crate) struct TransferSession {
    pending: Option<Pending>,
    active: Option<Active>,
    owned: Vec<(usize, Branch)>,
    latest: Option<ChangeReceipt>,
    pub(crate) selected: Option<selection::CheckedSelection>,
    revert: Vec<Revert>,
}

impl TransferSession {
    pub(crate) fn is_running(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|a| !a.drained.is_cancelled())
    }

    pub(crate) fn invalidate(&mut self) {
        self.pending = None;
    }

    pub(crate) fn unconfirmed(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|a| a.unknown.load(Ordering::Acquire))
    }

    pub(crate) fn shutdown(&mut self) -> Option<CancellationToken> {
        self.invalidate();
        let active = self.active.as_ref()?;
        active.stop.cancel();
        (!active.drained.is_cancelled()).then(|| active.drained.clone())
    }

    fn guard(&self) -> Result<(), Reason> {
        if self.unconfirmed() {
            return Err(Reason::Unconfirmed);
        }
        if self.is_running() {
            return Err(Reason::Busy);
        }
        Ok(())
    }

    fn publish(
        &mut self,
        snapshot: &ProjectSnapshot,
        pending: &Pending,
        probes: Vec<CommandLog>,
        checked: Vec<CheckedTree>,
        stopped: impl Fn() -> bool,
    ) -> Result<ChangeReceipt, Reason> {
        let plan = &pending.projection;
        let scope = snapshot.source_scope();
        let guard = || {
            if stopped() || !scope.active() {
                return Err(Reason::Revoked);
            }
            Ok(())
        };
        guard()?;
        plan.revalidate(snapshot)?;
        if !checked
            .iter()
            .map(|t| (t.kind, t.version.clone()))
            .eq(plan.trees().map(|(k, t)| (k, t.version())))
        {
            return Err(Reason::Changed);
        }
        let undo = if plan.selection.write {
            Some(write::apply(&scope, plan.root, &plan.edits, |_| guard())?)
        } else {
            None
        };
        let commit = || {
            guard()?;
            plan.check_written(snapshot)?;
            if let Some(branch) = &plan.branch {
                return branch.install_while(guard).map(Some);
            }
            guard()?;
            Ok(None)
        };
        let branch = match commit() {
            Ok(value) => value,
            Err(error) => {
                if let Some(undo) = undo {
                    undo.rollback()?;
                }
                return Err(error);
            }
        };
        if let Some(branch) = &branch {
            self.owned
                .retain(|(root, b)| *root != plan.root || b.name != branch.name);
            if branch.commit.is_none() {
                self.owned.push((plan.root, branch.clone()));
            }
        }
        let written = plan
            .edits
            .iter()
            .map(|e| e.path.clone())
            .collect::<Vec<_>>();
        if let Some(undo) = undo {
            self.revert.push(Revert {
                root: plan.root,
                profile: plan.selection.profile,
                info: UndoInfo {
                    ticket: pending.ticket.clone(),
                    paths: written.clone(),
                },
                undo,
            });
        }
        let result = ChangeReceipt {
            ticket: pending.ticket.clone(),
            selection: plan.selection.clone(),
            written,
            branch,
            probes,
            checked,
            restored: false,
        };
        if let Some(selected) = plan.freeze(&result) {
            self.selected = Some(selected);
        }
        self.latest = Some(result.clone());
        Ok(result)
    }
}

impl ProjectReviews {
    pub fn change_catalog(&self, key: u64, profile: usize) -> Result<Catalog, Reason> {
        self.with_checks(key, |runs, snapshot, _| {
            let (entry, lesson) = runs.change_basis(snapshot, profile)?;
            let state = &runs.transfer;
            let root = entry.root;
            let git = snapshot.overview().git.get(root).ok_or(Reason::Outside)?;
            Ok(Catalog {
                task_id: snapshot.overview().task_id,
                epoch: snapshot.overview().epoch,
                profile,
                root,
                fragments: selection::fragments(&entry, &lesson),
                git: git.state == GitState::Ready,
                head: git.head.clone(),
                current_branch: git.branch.clone(),
                owned: state
                    .owned
                    .iter()
                    .filter(|(r, _)| *r == root)
                    .map(|(_, b)| b.name.clone())
                    .collect(),
                running: state
                    .active
                    .as_ref()
                    .filter(|_| state.is_running())
                    .map(|a| a.ticket.clone()),
                last: state
                    .latest
                    .as_ref()
                    .filter(|result| result.selection.profile == profile)
                    .cloned(),
                undo: state
                    .revert
                    .iter()
                    .rev()
                    .find(|r| r.root == root && r.profile == profile)
                    .map(|r| r.info.clone()),
            })
        })
    }

    pub fn prepare_changes(&self, key: u64, selection: Selection) -> Result<ChangePreview, Reason> {
        self.with_checks(key, |runs, snapshot, _| {
            runs.transfer.guard()?;
            runs.transfer.invalidate();
            let (profile, lesson) = runs.change_basis(snapshot, selection.profile)?;
            if selection.write && runs.transfer.revert.len() >= 16
                || selection.create_branch
                    && selection.message.is_none()
                    && runs.transfer.owned.len() >= 32
            {
                return Err(Reason::Limit);
            }
            let owned = runs
                .transfer
                .owned
                .iter()
                .find(|(root, b)| {
                    *root == profile.root && selection.branch.as_ref() == Some(&b.name)
                })
                .map(|(_, b)| b);
            let projection = Projection::build(snapshot, &profile, &lesson, selection, owned)?;
            let view = snapshot.overview();
            let ready = projection.ready();
            let recheck = if ready && projection.trees().next().is_some() {
                Some(Recheck::prepare(
                    snapshot,
                    projection.selection.profile,
                    profile,
                )?)
            } else {
                None
            };
            let ticket = ready.then(new_ticket).transpose()?;
            let result = ChangePreview {
                ticket: ticket.clone(),
                task_id: view.task_id,
                epoch: view.epoch,
                root: projection.root,
                selection: projection.selection.clone(),
                views: projection.views.clone(),
                branch: projection.branch.as_ref().map(|b| b.summary.clone()),
                author: projection.selection.message.as_ref().map(|_| AUTHOR.into()),
                tools: recheck
                    .as_ref()
                    .map(|r| r.tools().to_vec())
                    .unwrap_or_default(),
                probes: recheck
                    .as_ref()
                    .map(|r| r.probes().to_vec())
                    .unwrap_or_default(),
                trees: recheck
                    .as_ref()
                    .map(|r| r.descriptions(&projection))
                    .unwrap_or_default(),
            };
            if let Some(ticket) = ticket {
                projection.revalidate(snapshot)?;
                runs.transfer.pending = Some(Pending {
                    ticket,
                    created: Instant::now(),
                    projection,
                    recheck,
                });
            }
            Ok(result)
        })
    }

    /// A complete direct instruction may request a write, a new local ref and
    /// a commit together. None of these includes a network operation.
    pub fn execute_changes(
        &self,
        key: u64,
        ticket: &str,
        instruction: Selection,
        cancelled: impl Fn() -> bool,
    ) -> Result<ChangeReceipt, Reason> {
        let (pending, worker) = self.with_checks(key, |runs, snapshot, close| {
            if runs.is_running() {
                return Err(Reason::Busy);
            }
            let state = &mut runs.transfer;
            state.guard()?;
            if state.pending.as_ref().is_none_or(|p| p.ticket != ticket) {
                return Err(Reason::Unapproved);
            }
            let pending = state.pending.take().ok_or(Reason::Unapproved)?;
            if pending.created.elapsed() > TICKET_TTL || pending.projection.selection != instruction
            {
                return Err(Reason::Unapproved);
            }
            if cancelled() {
                return Err(Reason::Revoked);
            }
            pending.projection.revalidate(snapshot)?;
            let active = Active::new(ticket, &close);
            state.active = Some(active.clone());
            Ok((pending, Drain(active)))
        })?;
        let stopped = || cancelled() || worker.0.stop.is_cancelled();
        let perform = || {
            let (probes, checked) = if let Some(checks) = &pending.recheck {
                checks
                    .verify(&pending.projection, stopped)
                    .map_err(|why| match why {
                        Verdict::Cancelled => Reason::Revoked,
                        Verdict::Unconfirmed => Reason::Unconfirmed,
                        Verdict::Runtime | Verdict::ToolChanged => Reason::MissingRuntime,
                        _ => Reason::Changed,
                    })?
            } else {
                (vec![], vec![])
            };
            self.with_checks(key, |runs, snapshot, _| {
                if runs
                    .transfer
                    .active
                    .as_ref()
                    .is_none_or(|a| a.ticket != ticket)
                {
                    return Err(Reason::Revoked);
                }
                runs.transfer
                    .publish(snapshot, &pending, probes, checked, stopped)
            })
        };
        let result = perform();
        if matches!(result, Err(Reason::Unconfirmed)) {
            worker.0.unknown.store(true, Ordering::Release);
        }
        result
    }

    pub fn stop_changes(&self, key: u64, ticket: &str) -> Result<bool, Reason> {
        self.with_checks(key, |runs, _, _| {
            let had = runs.transfer.active.as_ref().is_some_and(|a| {
                if a.ticket == ticket && !a.drained.is_cancelled() {
                    a.stop.cancel();
                    true
                } else {
                    false
                }
            });
            if runs
                .transfer
                .pending
                .as_ref()
                .is_some_and(|p| p.ticket == ticket)
            {
                runs.transfer.invalidate();
                return Ok(true);
            }
            Ok(had)
        })
    }

    /// Undo is explicit and disk-only. A local ref, a commit and the user's
    /// index are never rewound or reset by this operation.
    pub fn undo_changes(&self, key: u64, ticket: &str) -> Result<(), Reason> {
        self.with_checks(key, |runs, snapshot, _| {
            if runs.is_running() {
                return Err(Reason::Busy);
            }
            let state = &mut runs.transfer;
            state.guard()?;
            let index = state
                .revert
                .iter()
                .position(|entry| entry.info.ticket == ticket)
                .ok_or(Reason::Unapproved)?;
            let entry = &state.revert[index];
            let scope = snapshot.source_scope();
            for path in entry.undo.paths() {
                if selection::paired(snapshot, entry.root, path) {
                    return Err(Reason::Conflict);
                }
                write::target(&scope, entry.root, path)?;
            }
            entry.undo.restore(&scope)?;
            state.revert.remove(index);
            if state
                .selected
                .as_ref()
                .is_some_and(|s| s.ticket == ticket && s.branch.is_none())
            {
                state.selected = None;
            }
            if let Some(last) = state.latest.as_mut().filter(|r| r.ticket == ticket) {
                last.restored = true;
            }
            state.invalidate();
            Ok(())
        })
    }
}
