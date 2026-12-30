//! One explicit approval for a frozen source set, runtime and sequence.
//! Jobs expose counts to the shared board. Only the active local copy holds
//! test names, logs, command lines and the checked candidate text.
use crate::{
    document_probe::digest,
    project_commands::{Program, Runtime, Tool},
    project_contracts::{ContractPlan, ContractReport},
    project_examples::{recognize, Diff, Lesson},
    project_profiles::{discover_profiles, Language, Profile},
    project_review::{CommandLog, Phase, TestResult, Verdict},
    project_snapshot::{Overview, ProjectSnapshot, Reason},
};
use mika_core::{
    bgjobs::{JobBoard, JobCtx, JobId, JobSpec},
    project_scope::ProjectScope,
    tools::{ToolError, ToolOutput},
};
use parking_lot::Mutex;
use ring::rand::{SecureRandom, SystemRandom};
use serde::Serialize;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

mod evaluate;
mod operation;
pub(crate) use evaluate::{blocked, check_cargo_parents, invoke};
pub(crate) use operation::{Active, Drain};
mod recheck;
pub(crate) use recheck::Recheck;
pub use recheck::{CheckedTree, SelectedTree};
#[cfg(test)]
mod tests;

const MAX_PHASE: u64 = 90;
pub(crate) const TICKET_TTL: Duration = Duration::from_secs(300);

pub(crate) fn new_ticket() -> Result<String, Reason> {
    let mut key = [0; 18];
    SystemRandom::new()
        .fill(&mut key)
        .map_err(|_| Reason::Unapproved)?;
    Ok(digest(&key))
}

#[derive(Clone, Serialize)]
pub struct Batch {
    phase: Phase,
    commands: Vec<Program>,
}

#[derive(Clone, Serialize)]
pub struct Plan {
    pub ticket: String,
    pub task_id: u64,
    pub epoch: u64,
    pub language: Language,
    pub root: usize,
    pub profile: usize,
    pub version: String,
    pub suite: String,
    pub source: String,
    pub files: Vec<String>,
    pub tools: Vec<Tool>,
    pub probes: Vec<Program>,
    pub batches: Vec<Batch>,
    pub timeout: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contract: Option<ContractPlan>,
    pub diff: Option<Diff>,
}

#[derive(Clone, Debug, Serialize)]
pub struct History {
    pub run: String,
    pub verdict: Verdict,
    pub fixed: usize,
    pub failed: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RunView {
    pub run: String,
    pub job: JobId,
    pub task_id: u64,
    pub epoch: u64,
    pub profile: usize,
    pub language: Language,
    pub version: String,
    pub suite: String,
    pub phase: Option<Phase>,
    pub verdict: Option<Verdict>,
    pub probes: Vec<CommandLog>,
    #[serde(skip)]
    pub(crate) runtime: Option<Tool>,
    pub samples: Vec<crate::project_review::Sample>,
    pub tests: Vec<TestResult>,
    pub diff: Option<Diff>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contract: Option<ContractReport>,
    pub history: Vec<History>,
}

impl RunView {
    fn summary(&self) -> Option<History> {
        Some(History {
            run: self.run.clone(),
            verdict: self.verdict?,
            fixed: self
                .tests
                .iter()
                .find(|t| t.phase == Phase::Full)
                .map_or(0, TestResult::passed),
            failed: self
                .tests
                .iter()
                .filter(|t| t.phase != Phase::Before)
                .flat_map(|t| {
                    t.cases
                        .iter()
                        .filter(|c| c.state == crate::project_review::CaseState::Failed)
                        .map(|c| c.id.clone())
                })
                .collect(),
        })
    }
}

/// Bind to disk and Git independently of the active editor overlay. Buffer
/// changes invalidate the entire run slot via OpenReview::update_copy.
#[derive(Clone)]
struct Input {
    scope: ProjectScope,
    root: usize,
    identity: String,
}

pub(crate) fn original(view: &Overview, root: usize) -> Option<String> {
    let repo = view.git.get(root)?;
    let versions: Vec<_> = view
        .files
        .iter()
        .filter(|f| f.root == root)
        .filter_map(|file| file.disk.as_ref().map(|disk| (&file.path, &disk.sha256)))
        .collect();
    Some(digest(&serde_json::to_vec(&(repo, versions)).ok()?))
}

impl Input {
    fn current(&self) -> bool {
        self.scope.active()
            && crate::project_snapshot::current_overview(self.scope.clone())
                .is_ok_and(|v| original(&v, self.root).as_deref() == Some(self.identity.as_str()))
            && self.scope.active()
    }
}

struct Prepared {
    plan: Plan,
    input: Input,
    profile: Profile,
    lesson: Lesson,
    runtime: Runtime,
    created: Instant,
}

fn prepare_project(
    snapshot: &ProjectSnapshot,
    index: usize,
    profile: Profile,
) -> Result<Prepared, Reason> {
    let lesson = recognize(snapshot, &profile)?.ok_or(Reason::Untrusted)?;
    let view = snapshot.overview();
    let runtime = Runtime::resolve(&profile, &view.roots).ok_or(Reason::MissingRuntime)?;
    let input = Input {
        scope: snapshot.source_scope(),
        root: profile.root,
        identity: original(view, profile.root).ok_or(Reason::Changed)?,
    };
    if !snapshot.active() {
        return Err(Reason::Revoked);
    }
    let plan = Plan {
        ticket: new_ticket()?,
        task_id: view.task_id,
        epoch: view.epoch,
        language: profile.language,
        profile: index,
        root: profile.root,
        version: lesson.before.version(),
        suite: lesson.suite.clone(),
        source: lesson.source.to_string(),
        files: lesson.before.0.keys().cloned().collect(),
        tools: runtime.tools.clone(),
        probes: runtime.probes.clone(),
        batches: Phase::ALL
            .into_iter()
            .filter(|p| lesson.diff.is_some() || matches!(p, Phase::Before | Phase::Audit))
            .map(|phase| Batch {
                phase,
                commands: runtime.commands_for(phase, lesson.regression()),
            })
            .collect(),
        timeout: MAX_PHASE,
        contract: ContractPlan::build(&lesson, &runtime)?,
        diff: lesson.diff.clone(),
    };
    Ok(Prepared {
        plan,
        input,
        profile,
        lesson,
        runtime,
        created: Instant::now(),
    })
}

struct Record {
    board: JobBoard,
    job: JobId,
    report: Arc<Mutex<RunView>>,
    input: Input,
    profile: Profile,
    candidate: Option<String>,
    stopped: CancellationToken,
    drained: CancellationToken,
}

impl Record {
    fn stop(&self) {
        if !self.drained.is_cancelled() {
            self.stopped.cancel();
            let _ = self.board.stop(self.job);
        }
    }

    fn current(&self, snapshot: &ProjectSnapshot) -> bool {
        if !self.input.current() {
            return false;
        }
        let Ok(Some(lesson)) = recognize(snapshot, &self.profile) else {
            return false;
        };
        let report = self.report.lock();
        lesson.before.version() == report.version
            && lesson.suite == report.suite
            && lesson.diff.as_ref().map(|d| (&d.before, &d.after))
                == report.diff.as_ref().map(|d| (&d.before, &d.after))
    }

    fn verify(&self, snapshot: &ProjectSnapshot) -> bool {
        if !self.drained.is_cancelled()
            || self.stopped.is_cancelled()
            || !self.input.scope.active()
            || !self
                .board
                .get(self.job)
                .is_some_and(|j| j.state == mika_core::bgjobs::JobState::Done)
        {
            return false;
        }
        if self.report.lock().verdict != Some(Verdict::Verified) {
            return false;
        }
        if !self.current(snapshot) {
            self.report.lock().verdict = Some(Verdict::Changed);
            return false;
        }
        true
    }
}

/// Dropped even when a queued job is removed before its first poll. On the
/// running path it is moved *into* spawn_blocking, so cancelling an async
/// waiter cannot allow a new task to inherit the old worker's directory.
struct Finish {
    drained: CancellationToken,
    stopped: CancellationToken,
    report: Arc<Mutex<RunView>>,
}

impl Drop for Finish {
    fn drop(&mut self) {
        let mut view = self.report.lock();
        if self.stopped.is_cancelled() && view.verdict != Some(Verdict::Unconfirmed) {
            view.verdict = Some(Verdict::Cancelled);
        } else if view.verdict.is_none() {
            view.verdict = Some(if view.phase.is_none() {
                Verdict::Cancelled
            } else {
                Verdict::Unconfirmed
            });
        }
        self.drained.cancel();
    }
}

#[derive(Default)]
pub(crate) struct ProjectRuns {
    pub(crate) inspection: crate::project_inspect::Inspection,
    pub(crate) publication: crate::project_release::Publication,
    pub(crate) transfer: crate::project_apply::TransferSession,
    pub(crate) filters: std::collections::BTreeMap<usize, String>,
    profiles: Option<Vec<Profile>>,
    pending: Option<Prepared>,
    latest: Option<Record>,
}

impl ProjectRuns {
    pub(crate) fn latest_job(&self) -> Option<JobId> {
        self.inspection
            .job()
            .or_else(|| self.latest.as_ref().map(|record| record.job))
    }

    pub(crate) fn is_running(&self) -> bool {
        self.inspection.running()
            || self.transfer.is_running()
            || self.publication.is_running()
            || self
                .latest
                .as_ref()
                .is_some_and(|r| !r.drained.is_cancelled())
    }

    pub(crate) fn invalidate(&mut self) {
        debug_assert!(!self.is_running());
        self.inspection.invalidate();
        self.replace_lesson();
        self.profiles = None;
    }

    pub(crate) fn replace_lesson(&mut self) {
        self.transfer.invalidate();
        self.transfer.selected = None;
        self.publication.invalidate();
        self.filters.clear();
        self.pending = None;
        self.latest = None;
    }

    pub(crate) fn profiles(&mut self, snap: &ProjectSnapshot) -> Result<Vec<Profile>, Reason> {
        if self.profiles.is_none() {
            self.profiles = Some(discover_profiles(snap)?);
        }
        self.profiles.clone().ok_or(Reason::Unreadable)
    }

    pub(crate) fn prepare(&mut self, snap: &ProjectSnapshot, index: usize) -> Result<Plan, Reason> {
        if self.is_running() {
            return Err(Reason::Busy);
        }
        self.pending = None;
        let profile = self
            .profiles(snap)?
            .get(index)
            .cloned()
            .ok_or(Reason::Outside)?;
        let prepared = prepare_project(snap, index, profile)?;
        let plan = prepared.plan.clone();
        self.pending = Some(prepared);
        Ok(plan)
    }

    pub(crate) fn begin(
        &mut self,
        snapshot: &ProjectSnapshot,
        ticket: &str,
        board: JobBoard,
        close: CancellationToken,
    ) -> Result<JobId, Reason> {
        if self.unconfirmed() {
            return Err(Reason::Unconfirmed);
        }
        if self.is_running() {
            return Err(Reason::Busy);
        }
        if self
            .pending
            .as_ref()
            .is_none_or(|p| p.plan.ticket != ticket)
        {
            return Err(Reason::Unapproved);
        }
        self.transfer.invalidate();
        self.publication.invalidate();
        let prepared = self.pending.take().ok_or(Reason::Unapproved)?;
        if prepared.created.elapsed() > TICKET_TTL {
            return Err(Reason::Unapproved);
        }
        let proposed = recognize(snapshot, &prepared.profile)?.ok_or(Reason::Untrusted)?;
        if proposed.before.version() != prepared.plan.version
            || proposed.after.version() != prepared.lesson.after.version()
        {
            return Err(Reason::Changed);
        }
        if !prepared.input.current() || !prepared.runtime.unchanged() {
            return Err(Reason::Changed);
        }
        if close.is_cancelled() || !prepared.input.scope.active() {
            return Err(Reason::Revoked);
        }
        let plan = &prepared.plan;
        let previous = self
            .latest
            .as_ref()
            .map(|s| s.report.lock().clone())
            .filter(|v| {
                v.profile == plan.profile && v.version == plan.version && v.suite == plan.suite
            });
        let mut history = previous
            .as_ref()
            .map(|v| v.history.clone())
            .unwrap_or_default();
        if let Some(old) = previous.as_ref().and_then(RunView::summary) {
            if history.len() >= 8 {
                history.remove(0);
            }
            history.push(old);
        }
        let report = Arc::new(Mutex::new(RunView {
            run: ticket.to_string(),
            job: 0,
            task_id: plan.task_id,
            epoch: plan.epoch,
            profile: plan.profile,
            language: plan.language,
            version: plan.version.clone(),
            suite: plan.suite.clone(),
            phase: None,
            verdict: None,
            probes: vec![],
            runtime: plan.tools.first().cloned(),
            samples: crate::project_review::required(Phase::Full)
                .iter()
                .chain(crate::project_review::required(Phase::Audit))
                .cloned()
                .collect(),
            tests: vec![],
            contract: plan.contract.clone().map(|plan| ContractReport {
                plan,
                checks: vec![],
            }),
            diff: None,
            history,
        }));
        let input = prepared.input.clone();
        let profile = prepared.profile.clone();
        let candidate = prepared.lesson.after.0.get(prepared.lesson.source).cloned();
        let stopped = close.child_token();
        let drained = CancellationToken::new();
        let finish = Finish {
            drained: drained.clone(),
            stopped: stopped.clone(),
            report: report.clone(),
        };
        let spec = JobSpec::queued("project_checks", format!("{} · Esc", plan.language.label()));
        let submitted = board
            .submit_local(
                spec,
                Box::new(move |ctx| {
                    Box::pin(async move {
                        tokio::task::spawn_blocking(move || check(prepared, ctx, finish, previous))
                            .await
                            .unwrap_or_else(|_| Err(ToolError::Failed("Esc · ?".into())))
                    })
                }),
            )
            .map_err(|_| Reason::Busy)?;
        let job = submitted.job.id;
        report.lock().job = job;
        self.inspection.invalidate();
        self.latest = Some(Record {
            board,
            job,
            report,
            input,
            profile,
            candidate,
            stopped,
            drained,
        });
        Ok(job)
    }

    pub(crate) fn status(&self, snapshot: &ProjectSnapshot) -> Option<RunView> {
        let record = self.latest.as_ref()?;
        if record.drained.is_cancelled()
            && matches!(
                record.report.lock().verdict,
                Some(Verdict::Verified | Verdict::AlreadyPassing)
            )
            && !record.current(snapshot)
        {
            record.report.lock().verdict = Some(Verdict::Changed);
        }
        let view = record.report.lock().clone();
        Some(view)
    }

    pub(crate) fn stop(&self, run: &str) -> bool {
        if self.inspection.stop(run) {
            return true;
        }
        if let Some(record) = self.latest.as_ref().filter(|r| r.report.lock().run == run) {
            record.stop();
            return true;
        }
        false
    }

    pub(crate) fn unconfirmed(&self) -> bool {
        self.inspection.unconfirmed()
            || self.transfer.unconfirmed()
            || self.publication.unconfirmed()
            || self
                .latest
                .as_ref()
                .is_some_and(|r| r.report.lock().verdict == Some(Verdict::Unconfirmed))
    }

    pub(crate) fn shutdown(&mut self) -> Option<CancellationToken> {
        self.pending = None;
        if let Some(drained) = self.inspection.shutdown() {
            return Some(drained);
        }
        if let Some(drained) = self.publication.shutdown() {
            return Some(drained);
        }
        if let Some(drained) = self.transfer.shutdown() {
            return Some(drained);
        }
        let record = self.latest.as_ref()?;
        record.stop();
        Some(record.drained.clone())
    }

    pub(crate) fn proposal_current(&self, snapshot: &ProjectSnapshot) -> bool {
        self.latest.as_ref().is_some_and(|r| r.verify(snapshot))
    }

    pub(crate) fn verified_text(
        &self,
        snapshot: &ProjectSnapshot,
        file: usize,
        base: &str,
    ) -> Option<String> {
        let record = self.latest.as_ref()?;
        if !record.verify(snapshot) {
            return None;
        }
        let report = record.report.lock();
        let change = report
            .diff
            .as_ref()
            .filter(|d| d.file == file && d.before == base)?;
        record
            .candidate
            .clone()
            .filter(|v| digest(v.as_bytes()) == change.after)
    }
}

fn check(
    prepared: Prepared,
    ctx: JobCtx,
    finish: Finish,
    previous: Option<RunView>,
) -> Result<ToolOutput, ToolError> {
    let stop = || {
        finish.stopped.is_cancelled() || ctx.cancel.is_cancelled() || !prepared.input.scope.active()
    };
    let mut verdict = evaluate::execute(&prepared, &finish.report, &ctx, stop);
    if stop() && verdict != Verdict::Unconfirmed {
        verdict = Verdict::Cancelled;
    }
    let mut view = finish.report.lock();
    if let Some(previous) = previous {
        let inconsistent = previous.tests.iter().any(|old| {
            view.tests.iter().any(|current| {
                old.report_complete
                    && current.report_complete
                    && old.phase == current.phase
                    && old.version == current.version
                    && old.suite == current.suite
                    && old.cases != current.cases
            })
        });
        if inconsistent
            && matches!(
                verdict,
                Verdict::Verified
                    | Verdict::Failed
                    | Verdict::NotReproduced
                    | Verdict::AlreadyPassing
            )
        {
            verdict = Verdict::Unstable;
        }
    }
    view.verdict = Some(verdict);
    let counts = view
        .tests
        .iter()
        .find(|t| t.phase == Phase::Full)
        .or_else(|| view.tests.first());
    let score = counts.map_or_else(
        || "Esc · ?".to_owned(),
        |t| {
            ctx.handle.set_counts(t.passed(), t.failed(), 48);
            format!("Esc · {}/48", t.passed())
        },
    );
    drop(view);
    match verdict {
        Verdict::Verified | Verdict::AlreadyPassing => Ok(ToolOutput::new(score)),
        Verdict::Cancelled => Err(ToolError::Cancelled),
        Verdict::Unconfirmed => Err(ToolError::Failed("Esc · ?".into())),
        _ => Err(ToolError::Failed(score)),
    }
}
