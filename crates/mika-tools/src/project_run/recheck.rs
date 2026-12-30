//! A successful full run establishes a source proposal. It does not prove a
//! subset or a merge with owner text. Each requested destination gets fresh
//! checks on the exact selected source in another private directory.
use super::*;
use crate::{
    project_apply::{Destination, Projection},
    project_contracts::{Check, Observed, Trial},
    project_examples::Tree,
    project_review::review_patch,
};

impl ProjectRuns {
    pub(crate) fn change_basis(
        &self,
        snapshot: &ProjectSnapshot,
        profile: usize,
    ) -> Result<(Profile, Lesson), Reason> {
        let record = self.latest.as_ref().ok_or(Reason::Unapproved)?;
        if !record.drained.is_cancelled()
            || record.stopped.is_cancelled()
            || !record.input.scope.active()
            || !record
                .board
                .get(record.job)
                .is_some_and(|job| job.state == mika_core::bgjobs::JobState::Done)
        {
            return Err(Reason::Unapproved);
        }
        let report = record.report.lock();
        let view = snapshot.overview();
        if report.profile != profile
            || report.task_id != view.task_id
            || report.epoch != view.epoch
            || !matches!(report.verdict, Some(Verdict::Verified | Verdict::Changed))
        {
            return Err(Reason::Unapproved);
        }
        // Only the *owner's disk* may have diverged since the successful
        // run. Any overlay invalidates the record. Never substitute another
        // lesson or a later run with a similar-looking diff.
        let lesson = recognize(snapshot, &record.profile)?.ok_or(Reason::Untrusted)?;
        if lesson.suite != report.suite
            || lesson.diff.is_none()
            || lesson.diff.as_ref().map(|d| (&d.before, &d.after))
                != report.diff.as_ref().map(|d| (&d.before, &d.after))
            || lesson.after.0.get(lesson.source) != record.candidate.as_ref()
            || (lesson.contract.is_some()
                && !report
                    .contract
                    .as_ref()
                    .is_some_and(ContractReport::complete))
            || review_patch(
                &report.version,
                &lesson.before.version(),
                &lesson.after.version(),
                &report.suite,
                &report.tests,
            ) != Verdict::Verified
        {
            return Err(Reason::Changed);
        }
        Ok((record.profile.clone(), lesson))
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct SelectedTree {
    pub kind: Destination,
    pub version: String,
    pub suite: String,
    pub paths: Vec<String>,
    pub commands: Vec<Program>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CheckedTree {
    pub kind: Destination,
    pub version: String,
    pub suite: String,
    pub tests: Vec<TestResult>,
    pub extra: Vec<Observed>,
}

pub(crate) struct Recheck(Prepared);

impl Recheck {
    pub(crate) fn prepare(
        snapshot: &ProjectSnapshot,
        index: usize,
        profile: Profile,
    ) -> Result<Self, Reason> {
        prepare_project(snapshot, index, profile).map(Self)
    }

    pub(crate) fn runtime(&self) -> &Runtime {
        &self.0.runtime
    }

    pub(crate) fn probe(&self, stop: &impl Fn() -> bool) -> Result<Vec<CommandLog>, Verdict> {
        let mut logs = vec![];
        evaluate::probe(&self.0, |entry| logs.push(entry), stop)?;
        Ok(logs)
    }

    pub(crate) fn probes(&self) -> &[Program] {
        &self.0.plan.probes
    }
    pub(crate) fn tools(&self) -> &[Tool] {
        &self.0.plan.tools
    }

    fn suite(&self, tree: &Tree) -> String {
        let lesson = &self.0.lesson;
        tree.suite(lesson.source, lesson.language, lesson.contract.is_some())
    }
    fn batches(&self) -> impl Iterator<Item = &Batch> {
        self.0
            .plan
            .batches
            .iter()
            .filter(|s| matches!(s.phase, Phase::Full | Phase::Audit))
    }

    fn extras(&self, tree: &Tree) -> Vec<Trial> {
        self.0
            .plan
            .contract
            .iter()
            .flat_map(|p| &p.steps)
            .filter(|step| {
                step.kind == Check::ClientAfter
                    || (step.kind == Check::RegressionAfter
                        && tree.0.contains_key("tests/contract.rs"))
            })
            .map(|s| Trial {
                version: tree.version(),
                ..s.clone()
            })
            .collect()
    }

    pub(crate) fn descriptions(&self, projection: &Projection) -> Vec<SelectedTree> {
        projection
            .trees()
            .map(|(kind, tree)| SelectedTree {
                kind,
                version: tree.version(),
                suite: self.suite(tree),
                paths: tree.0.keys().cloned().collect(),
                commands: self
                    .batches()
                    .flat_map(|b| b.commands.iter().cloned())
                    .chain(self.extras(tree).into_iter().map(|s| s.command))
                    .collect(),
            })
            .collect()
    }

    pub(crate) fn verify(
        &self,
        projection: &Projection,
        stop: impl Fn() -> bool,
    ) -> Result<(Vec<CommandLog>, Vec<CheckedTree>), Verdict> {
        let prepared = &self.0;
        let stopped = || stop() || !prepared.input.scope.active();
        let probes = self.probe(&stopped)?;
        let mut evidence = vec![];
        for (kind, tree) in projection.trees() {
            let mut proof = CheckedTree {
                kind,
                version: tree.version(),
                suite: self.suite(tree),
                tests: vec![],
                extra: vec![],
            };
            for batch in self.batches() {
                if stopped() {
                    return Err(Verdict::Cancelled);
                }
                let mut result = evaluate::test_result(prepared, batch.phase, tree);
                result.suite.clone_from(&proof.suite);
                evaluate::batch(prepared, batch, tree, &mut result, &stopped)?;
                if !result.complete() || result.failed() > 0 || result.exit != Some(0) {
                    return Err(Verdict::Failed);
                }
                proof.tests.push(result);
            }
            if !proof
                .tests
                .iter()
                .map(|test| test.phase)
                .eq([Phase::Full, Phase::Audit])
            {
                return Err(Verdict::Incomplete);
            }
            for step in self.extras(tree) {
                let observation = evaluate::trial(prepared, &step, tree, &stopped)?;
                if !observation.accepted {
                    return Err(Verdict::Failed);
                }
                proof.extra.push(observation);
            }
            evidence.push(proof);
        }
        if stopped() {
            return Err(Verdict::Cancelled);
        }
        if !prepared.runtime.unchanged() {
            return Err(Verdict::ToolChanged);
        }
        Ok((probes, evidence))
    }
}
