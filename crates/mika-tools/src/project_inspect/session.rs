//! JobBoard receives only a language and file counts. Source, commands, output,
//! approvals and the reversible disk write belong to one active local review.
use super::*;

struct Record {
    active: Active,
    board: JobBoard,
    job: JobId,
    prepared: Arc<Prepared>,
    report: Arc<Mutex<Report>>,
}

impl Record {
    fn stop(&self) {
        if !self.active.drained.is_cancelled() {
            self.active.stop.cancel();
            let _ = self.board.stop(self.job);
        }
    }

    fn complete(&self, run: &str, action: Action, expected: Verdict) -> Result<(), Reason> {
        if self.active.ticket != run
            || self.prepared.plan.action != action
            || !self.active.drained.is_cancelled()
            || self.active.stop.is_cancelled()
            || self.report.lock().verdict != Some(expected)
            || !self
                .board
                .get(self.job)
                .is_some_and(|job| job.state == JobState::Done)
        {
            return Err(Reason::Unapproved);
        }
        if !self.prepared.runtime.unchanged() {
            return Err(Reason::Changed);
        }
        Ok(())
    }
}

struct Written {
    ticket: String,
    plan: Plan,
    undo: write::Undo,
}

#[derive(Default)]
pub(crate) struct Inspection {
    pending: Option<Arc<Prepared>>,
    latest: Option<Record>,
    written: Option<Written>,
}

impl Inspection {
    pub(crate) fn job(&self) -> Option<JobId> {
        Some(self.latest.as_ref()?.job)
    }

    pub(crate) fn running(&self) -> bool {
        self.latest
            .as_ref()
            .is_some_and(|r| !r.active.drained.is_cancelled())
    }

    pub(crate) fn unconfirmed(&self) -> bool {
        self.latest
            .as_ref()
            .is_some_and(|r| r.active.unknown.load(Ordering::Acquire))
    }

    pub(crate) fn invalidate(&mut self) {
        self.pending = None;
        if !self.running() && !self.unconfirmed() {
            self.latest = None;
        }
    }

    pub(crate) fn shutdown(&mut self) -> Option<CancellationToken> {
        self.pending = None;
        let record = self.latest.as_ref()?;
        record.stop();
        (!record.active.drained.is_cancelled()).then(|| record.active.drained.clone())
    }

    pub(crate) fn stop(&self, run: &str) -> bool {
        if let Some(record) = self.latest.as_ref().filter(|r| r.active.ticket == run) {
            record.stop();
            return true;
        }
        false
    }

    fn prepare(&mut self, prepared: Prepared) -> Result<Plan, Reason> {
        if prepared.plan.action == Action::Transfer && self.written.is_some() {
            return Err(Reason::Conflict);
        }
        if !prepared.current() {
            return Err(Reason::Changed);
        }
        let view = prepared.plan.clone();
        self.pending = Some(Arc::new(prepared));
        Ok(view)
    }
}

struct Worker {
    key: u64,
    cancelled: Box<dyn Fn() -> bool + Send>,
    reviews: ProjectReviews,
    drained: Drain,
    prepared: Arc<Prepared>,
    report: Arc<Mutex<Report>>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        let mut report = self.report.lock();
        if report.verdict.is_none() {
            report.verdict = Some(if report.phase.is_none() && !std::thread::panicking() {
                Verdict::Cancelled
            } else {
                Verdict::Unconfirmed
            });
        }
        if report.verdict == Some(Verdict::Unconfirmed) {
            self.drained.0.unknown.store(true, Ordering::Release);
        }
    }
}

impl Worker {
    fn run(self, ctx: JobCtx) -> Result<ToolOutput, ToolError> {
        let active = &self.drained.0;
        let stop = || {
            active.stop.is_cancelled()
                || ctx.cancel.is_cancelled()
                || !self.prepared.scope.active()
                || (self.cancelled)()
        };
        let state = self.prepared.execute(&self.report, &ctx, &stop);
        let mut outcome = state.unwrap_or_else(|err| err);
        if stop() && outcome != Verdict::Unconfirmed {
            outcome = Verdict::Cancelled;
        }
        if self.prepared.plan.action == Action::Transfer && outcome == Verdict::Verified {
            let result = self.reviews.with_checks(self.key, |runs, snapshot, _| {
                let review = &mut runs.inspection;
                if review.written.is_some()
                    || review
                        .latest
                        .as_ref()
                        .is_none_or(|r| r.active.ticket != active.ticket)
                {
                    return Err(Reason::Unapproved);
                }
                let undo = self.prepared.install(snapshot, &stop)?;
                review.written = Some(Written {
                    ticket: active.ticket.clone(),
                    plan: self.prepared.plan.clone(),
                    undo,
                });
                self.report.lock().written = true;
                Ok(())
            });
            if let Err(problem) = result {
                self.report.lock().issue = Some(problem);
                outcome = match problem {
                    Reason::Unconfirmed => Verdict::Unconfirmed,
                    Reason::Revoked => Verdict::Cancelled,
                    _ => Verdict::Changed,
                };
            }
        }
        let mut view = self.report.lock();
        view.verdict = Some(outcome);
        let summary = if let Some(pass) = view.checks.last().filter(|pass| pass.complete) {
            format!(
                "{} · {}/{}",
                view.plan.language.label(),
                pass.files.len() - pass.issues.len(),
                pass.files.len()
            )
        } else {
            format!("{} · ?", view.plan.language.label())
        };
        match outcome {
            // A completed review can return useful diagnostics. No write may
            // depend on that status without a separate verified repair.
            Verdict::Verified | Verdict::AlreadyPassing | Verdict::Failed => {
                Ok(ToolOutput::new(summary))
            }
            Verdict::Cancelled => Err(ToolError::Cancelled),
            _ => Err(ToolError::Failed(summary)),
        }
    }
}

fn ready(runs: &ProjectRuns) -> Result<(), Reason> {
    if runs.is_running() {
        return Err(Reason::Busy);
    }
    if runs.unconfirmed() {
        return Err(Reason::Unconfirmed);
    }
    Ok(())
}

impl ProjectReviews {
    pub fn plan_inspection(&self, key: u64, profile: usize) -> Result<Plan, Reason> {
        self.select_inspection(key, profile, false)
    }

    pub fn plan_typecheck(&self, key: u64, profile: usize) -> Result<Plan, Reason> {
        self.select_inspection(key, profile, true)
    }

    fn select_inspection(&self, key: u64, profile: usize, typed: bool) -> Result<Plan, Reason> {
        self.with_checks(key, |runs, snapshot, _| {
            ready(runs)?;
            runs.inspection.pending = None;
            let profiles = runs.profiles(snapshot)?;
            let prepared = Prepared::scan(snapshot, &profiles, profile, typed)?;
            runs.inspection.prepare(prepared)
        })
    }

    pub fn plan_repair(&self, key: u64, run: &str, files: &[usize]) -> Result<Plan, Reason> {
        self.with_checks(key, |runs, _, _| {
            ready(runs)?;
            let review = &mut runs.inspection;
            review.pending = None;
            let record = review.latest.as_ref().ok_or(Reason::Unapproved)?;
            record.complete(run, Action::Scan, Verdict::Failed)?;
            let findings = record
                .report
                .lock()
                .checks
                .first()
                .ok_or(Reason::Unapproved)?
                .issues
                .clone();
            let prepared = (*record.prepared).clone().repair(&findings, files)?;
            review.prepare(prepared)
        })
    }

    pub fn plan_inspection_transfer(&self, key: u64, run: &str) -> Result<Plan, Reason> {
        self.with_checks(key, |runs, snapshot, _| {
            ready(runs)?;
            let review = &mut runs.inspection;
            review.pending = None;
            let record = review.latest.as_ref().ok_or(Reason::Unapproved)?;
            record.complete(run, Action::Repair, Verdict::Verified)?;
            let prepared = (*record.prepared).clone().transfer(snapshot)?;
            review.prepare(prepared)
        })
    }

    pub fn start_inspection(
        &self,
        key: u64,
        ticket: &str,
        approved: bool,
        board: JobBoard,
    ) -> Result<JobId, Reason> {
        self.start_inspection_guarded(key, ticket, approved, board, || false)
    }

    pub fn start_inspection_guarded(
        &self,
        key: u64,
        ticket: &str,
        approved: bool,
        board: JobBoard,
        cancelled: impl Fn() -> bool + Send + 'static,
    ) -> Result<JobId, Reason> {
        self.with_checks(key, |runs, snapshot, close| {
            ready(runs)?;
            let current = &mut runs.inspection;
            if current
                .pending
                .as_ref()
                .is_none_or(|p| p.plan.ticket != ticket)
            {
                return Err(Reason::Unapproved);
            }
            let prepared = current.pending.take().ok_or(Reason::Unapproved)?;
            if !approved || prepared.created.elapsed() > TICKET_TTL {
                return Err(Reason::Unapproved);
            }
            let plan = &prepared.plan;
            if cancelled() {
                return Err(Reason::Revoked);
            }
            if !prepared.current() || !prepared.runtime.unchanged() {
                return Err(Reason::Changed);
            }
            if plan.action == Action::Transfer {
                if current.written.is_some() {
                    return Err(Reason::Conflict);
                }
                super::transfer::clear_editors(snapshot, plan)?;
            }
            for file in plan.files.iter().chain(&plan.configs) {
                snapshot.read_file(file.id)?;
            }
            let report = Arc::new(Mutex::new(Report {
                job: 0,
                plan: plan.clone(),
                phase: None,
                verdict: None,
                probes: vec![],
                build: None,
                product_sha256: None,
                checks: vec![],
                written: false,
                restored: false,
                issue: None,
            }));
            let active = Active::new(ticket, &close);
            let worker = Worker {
                key,
                cancelled: Box::new(cancelled),
                reviews: self.clone(),
                drained: Drain(active.clone()),
                prepared: prepared.clone(),
                report: report.clone(),
            };
            let spec = JobSpec::queued(
                "project_checks",
                format!("{} · {}", plan.language.label(), plan.files.len()),
            );
            let submitted = board
                .submit_local(
                    spec,
                    Box::new(move |ctx| {
                        Box::pin(async move {
                            tokio::task::spawn_blocking(move || worker.run(ctx))
                                .await
                                .unwrap_or_else(|_| Err(ToolError::Failed("?".into())))
                        })
                    }),
                )
                .map_err(|_| Reason::Busy)?;
            let job = submitted.job.id;
            report.lock().job = job;
            runs.replace_lesson();
            runs.inspection.latest = Some(Record {
                active,
                board,
                job,
                prepared,
                report,
            });
            Ok(job)
        })
    }

    pub fn inspection_status(&self, key: u64) -> Result<Option<Report>, Reason> {
        self.with_checks(key, |runs, _, _| {
            let Some(record) = &runs.inspection.latest else {
                return Ok(None);
            };
            let mut view = record.report.lock().clone();
            if !record.active.drained.is_cancelled()
                || record
                    .board
                    .get(record.job)
                    .is_some_and(|j| j.state.active())
            {
                view.verdict = None;
            } else if matches!(
                view.verdict,
                Some(Verdict::Verified | Verdict::AlreadyPassing | Verdict::Failed)
            ) && !view.written
                && !record.prepared.current()
            {
                view.issue = Some(Reason::Changed);
            }
            Ok(Some(view))
        })
    }

    pub fn inspection_source(
        &self,
        key: u64,
        run: &str,
        phase: Phase,
        id: usize,
    ) -> Result<SourceView, Reason> {
        self.with_checks(key, |runs, _, _| {
            let record = runs
                .inspection
                .latest
                .as_ref()
                .filter(|record| record.active.ticket == run)
                .ok_or(Reason::Changed)?;
            if !record
                .report
                .lock()
                .checks
                .iter()
                .any(|p| p.phase == phase && p.files.contains(&id))
            {
                return Err(Reason::Outside);
            }
            let file = record
                .prepared
                .files(phase)
                .into_iter()
                .find(|src| src.meta.id == id)
                .ok_or(Reason::Outside)?;
            Ok(SourceView {
                id,
                sha256: file.meta.sha256.clone(),
                path: file.meta.path.clone(),
                text: (*file.text).clone(),
            })
        })
    }

    pub fn stop_inspection(&self, key: u64, ticket: &str) -> Result<bool, Reason> {
        self.with_checks(key, |runs, _, _| {
            if runs
                .inspection
                .pending
                .as_ref()
                .is_some_and(|p| p.plan.ticket == ticket)
            {
                runs.inspection.pending = None;
                return Ok(true);
            }
            Ok(runs.inspection.stop(ticket))
        })
    }

    /// Preserve access to the undo receipt when another root is being
    /// reviewed. A receipt cannot grant a second write or replay a process.
    pub fn inspection_receipt(&self, key: u64, profile: usize) -> Result<Option<Plan>, Reason> {
        self.with_checks(key, |runs, _, _| {
            Ok(runs
                .inspection
                .written
                .as_ref()
                .filter(|item| item.plan.profile == profile)
                .map(|item| item.plan.clone()))
        })
    }

    pub fn undo_inspection(&self, key: u64, ticket: &str) -> Result<(), Reason> {
        self.with_checks(key, |runs, snapshot, _| {
            ready(runs)?;
            let current = &mut runs.inspection;
            let installed = current
                .written
                .as_ref()
                .filter(|r| r.ticket == ticket)
                .ok_or(Reason::Unapproved)?;
            super::transfer::clear_editors(snapshot, &installed.plan)?;
            let scope = snapshot.source_scope();
            for relative in installed.undo.paths() {
                write::target(&scope, installed.plan.root, relative)?;
            }
            installed.undo.restore(&scope)?;
            current.written = None;
            if let Some(record) = current
                .latest
                .as_ref()
                .filter(|r| r.active.ticket == ticket)
            {
                record.report.lock().restored = true;
            }
            Ok(())
        })
    }
}
