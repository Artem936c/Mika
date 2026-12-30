use super::*;
use crate::{
    document_probe::ordinary,
    project_apply::write,
    project_remote::{Intent, Offer},
    project_run::{Drain, TICKET_TTL},
    project_snapshot::{local_drive, sensitive, ProjectReviews},
};
use mika_core::policy::paths::project_path;
use std::path::Path;

// Compare actual directories too. A native dialog may return a short Win32
// name or a path with casing different from the spelling in the grant.
fn separate_directory(parent: &Path, roots: &[std::path::PathBuf]) -> Result<bool, Reason> {
    fn canonical(path: &Path) -> Result<std::path::PathBuf, Reason> {
        let path = path.canonicalize().map_err(|_| Reason::Outside)?;
        #[cfg(windows)]
        let path = std::path::PathBuf::from(path.to_str().ok_or(Reason::Outside)?.to_lowercase());
        Ok(path)
    }
    if !ordinary(parent)?.is_dir() {
        return Ok(false);
    }
    let actual = canonical(parent)?;
    if actual
        .components()
        .any(|part| part.as_os_str().eq_ignore_ascii_case(".git"))
    {
        return Ok(false);
    }
    for root in roots {
        if !ordinary(root)?.is_dir() || actual.starts_with(canonical(root)?) {
            return Ok(false);
        }
    }
    Ok(true)
}

impl ProjectRuns {
    fn available(&self) -> Result<(), Reason> {
        if self.is_running() {
            return Err(Reason::Busy);
        }
        if self.unconfirmed() {
            return Err(Reason::Unconfirmed);
        }
        Ok(())
    }

    fn source(&mut self, snapshot: &ProjectSnapshot, profile: usize) -> Result<Source, Reason> {
        let current = self
            .material(snapshot, profile)
            .and_then(|material| material.edition.source.ok_or(Reason::Unapproved));
        if current.is_err() {
            self.publication.lab.invalidate();
        }
        current
    }
}

impl ProjectReviews {
    pub fn publish_status(&self, key: u64, profile: usize) -> Result<PublishStatus, Reason> {
        self.with_checks(key, |runs, snapshot, _| {
            let state = &runs.publication;
            let (pushes, requests) = state.lab.counts();
            let material = runs.material(snapshot, profile);
            let view = snapshot.overview();
            Ok(PublishStatus {
                task_id: view.task_id,
                epoch: view.epoch,
                profile,
                issue: material.as_ref().err().copied(),
                current: material.ok().map(|m| m.edition),
                running: state
                    .active
                    .as_ref()
                    .filter(|_| state.is_running())
                    .map(|a| a.ticket.clone()),
                release: state
                    .package
                    .as_ref()
                    .filter(|p| p.evidence.edition.profile == profile)
                    .map(|p| p.evidence.clone()),
                last: state.lab.latest.clone(),
                pushes,
                requests,
            })
        })
    }

    pub fn prepare_release(&self, key: u64, profile: usize) -> Result<BuildPlan, Reason> {
        self.with_checks(key, |runs, snapshot, _| {
            runs.available()?;
            runs.publication.pending = None;
            let material = runs.material(snapshot, profile)?;
            let pending = Pending::plan(snapshot, material)?;
            let plan = pending.plan.clone();
            runs.publication.pending = Some(pending);
            Ok(plan)
        })
    }

    pub fn stop_release(&self, key: u64, ticket: &str) -> Result<bool, Reason> {
        self.with_checks(key, |runs, _, _| {
            let state = &mut runs.publication;
            if state
                .pending
                .as_ref()
                .is_some_and(|p| p.plan.ticket == ticket)
            {
                state.pending = None;
                return Ok(true);
            }
            if let Some(active) = state
                .active
                .as_ref()
                .filter(|a| a.ticket == ticket && !a.drained.is_cancelled())
            {
                active.stop.cancel();
                return Ok(true);
            }
            Ok(false)
        })
    }

    pub fn build_release(
        &self,
        key: u64,
        ticket: &str,
        approved: bool,
        cancelled: impl Fn() -> bool,
    ) -> Result<ReleaseEvidence, Reason> {
        let (pending, worker, scope) = self.with_checks(key, |runs, snapshot, close| {
            runs.available()?;
            if runs
                .publication
                .pending
                .as_ref()
                .is_none_or(|p| p.plan.ticket != ticket)
            {
                return Err(Reason::Unapproved);
            }
            let pending = runs.publication.pending.take().ok_or(Reason::Unapproved)?;
            if !approved || pending.created.elapsed() > TICKET_TTL {
                return Err(Reason::Unapproved);
            }
            if cancelled() {
                return Err(Reason::Revoked);
            }
            if runs
                .material(snapshot, pending.plan.edition.profile)?
                .edition
                != pending.plan.edition
            {
                return Err(Reason::Changed);
            }
            let active = Active::new(ticket, &close);
            runs.publication.active = Some(active.clone());
            Ok((pending, Drain(active), snapshot.source_scope()))
        })?;
        let stopped = || cancelled() || worker.0.stop.is_cancelled() || !scope.active();
        let result = pending.build(stopped);
        if matches!(result, Err(Reason::Unconfirmed)) {
            worker.0.unknown.store(true, Ordering::Release);
        }
        let package = result?;
        self.with_checks(key, |runs, snapshot, _| {
            if stopped()
                || runs
                    .publication
                    .active
                    .as_ref()
                    .is_none_or(|a| a.ticket != ticket)
            {
                return Err(Reason::Revoked);
            }
            let evidence = package.evidence.clone();
            if evidence.edition != runs.material(snapshot, evidence.edition.profile)?.edition
                || evidence.archive.sha256 != digest(&package.bytes)
            {
                return Err(Reason::Changed);
            }
            if stopped() {
                return Err(Reason::Revoked);
            }
            runs.publication.package = Some(package);
            Ok(evidence)
        })
    }

    pub fn release_name(&self, key: u64, archive: &str) -> Result<String, Reason> {
        self.with_checks(key, |runs, _, _| {
            runs.available()?;
            runs.publication
                .package
                .as_ref()
                .filter(|p| p.evidence.archive.sha256 == archive)
                .map(|p| p.evidence.archive.name.clone())
                .ok_or(Reason::Unapproved)
        })
    }

    /// The destination is provided by the native, owner-operated Save dialog.
    /// Never replace a previous artifact or write into a selected source tree.
    pub fn export_release(
        &self,
        key: u64,
        archive: &str,
        destination: &Path,
        cancelled: impl Fn() -> bool,
    ) -> Result<(), Reason> {
        self.with_checks(key, |runs, snapshot, close| {
            runs.available()?;
            let scope = snapshot.source_scope();
            let package = runs
                .publication
                .package
                .as_ref()
                .filter(|p| p.evidence.archive.sha256 == archive)
                .ok_or(Reason::Unapproved)?;
            if !project_path(destination)
                || !local_drive(destination)
                || destination
                    .extension()
                    .is_none_or(|s| !s.eq_ignore_ascii_case("zip"))
                || destination.to_str().is_none_or(sensitive)
                || destination
                    .components()
                    .any(|p| p.as_os_str().eq_ignore_ascii_case(".git"))
                || scope.roots().iter().any(|r| destination.starts_with(r))
                || !separate_directory(destination.parent().ok_or(Reason::Outside)?, scope.roots())?
            {
                return Err(Reason::Outside);
            }
            if !write::matches(destination, None) {
                return Err(Reason::Conflict);
            }
            if digest(&package.bytes) != archive {
                return Err(Reason::Changed);
            }
            let stopped = || cancelled() || close.is_cancelled() || !scope.active();
            if stopped() {
                return Err(Reason::Revoked);
            }
            write::replace(destination, None, &package.bytes)?;
            if stopped() {
                write::remove_owned(destination, &package.bytes)?;
                return Err(Reason::Revoked);
            }
            Ok(())
        })
    }

    pub fn prepare_delivery(
        &self,
        key: u64,
        profile: usize,
        intent: Intent,
    ) -> Result<Offer, Reason> {
        self.with_checks(key, |runs, snapshot, close| {
            runs.available()?;
            let source = runs.source(snapshot, profile)?;
            let scope = snapshot.source_scope();
            if !scope.active() {
                return Err(Reason::Revoked);
            }
            runs.publication
                .lab
                .prepare(scope.owner(), &close, &source, intent)
        })
    }

    pub fn confirm_delivery(
        &self,
        key: u64,
        profile: usize,
        ticket: &str,
        intent: Intent,
        approved: bool,
    ) -> Result<Report, Reason> {
        self.with_checks(key, |runs, snapshot, _| {
            runs.available()?;
            let source = runs.source(snapshot, profile)?;
            let scope = snapshot.source_scope();
            if !scope.active() {
                return Err(Reason::Revoked);
            }
            runs.publication
                .lab
                .decide(scope.owner(), &source, ticket, intent, approved)
        })
    }

    pub fn reconcile_delivery(&self, key: u64) -> Result<Report, Reason> {
        self.with_checks(key, |runs, _, _| runs.publication.lab.reconcile())
    }
}
