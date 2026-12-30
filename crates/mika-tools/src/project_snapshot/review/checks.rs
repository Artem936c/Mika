//! Bridge IDs map only to the current snapshot. Nothing here accepts a disk
//! path, process ID, command, environment variable, or candidate text.
use super::*;
use crate::{
    project_examples::exercise,
    project_profiles::{Language, Profile},
    project_run::{Plan, ProjectRuns, RunView},
};
use mika_core::{
    bgjobs::{JobBoard, JobId},
    work_order::Stamp,
};

impl ProjectReviews {
    /// A local intent may route to this job without reading a file or waiting
    /// behind SDK inspection. A busy or revoked selection has no usable route.
    pub fn current_job_owner(&self) -> Option<(JobId, Stamp)> {
        let lock = self.0.try_lock()?;
        let session = lock.as_ref().filter(|s| !s.close.is_cancelled())?;
        let snapshot = session.snapshot.as_ref().filter(|s| s.active())?;
        Some((session.runs.latest_job()?, snapshot.scope.owner()))
    }

    pub fn current_job(&self) -> Option<JobId> {
        self.current_job_owner().map(|(job, _)| job)
    }

    pub async fn open_exercise(&self, orders: WorkOrders, key: u64, language: Language) -> Reply {
        self.open_generated(orders, key, move |parent| {
            exercise(language).write(parent)?;
            Ok(parent.to_owned())
        })
        .await
    }

    pub(crate) async fn open_generated(
        &self,
        orders: WorkOrders,
        key: u64,
        generate: impl FnOnce(&Path) -> Result<PathBuf, Reason> + Send + 'static,
    ) -> Reply {
        let keep = Arc::new(Mutex::new(None));
        let created = keep.clone();
        let result = self
            .open(orders, key, move || {
                let temp = private_folder(&std::env::temp_dir(), "mika-example-")?;
                let path = generate(temp.path())?;
                if !path.starts_with(temp.path()) || !ordinary(&path)?.is_dir() {
                    return Err(Reason::InvalidRoot);
                }
                *created.lock() = Some(temp);
                Ok(Some((vec![path], vec![])))
            })
            .await?;
        let mut lock = self.0.lock();
        let session = lock
            .as_mut()
            .filter(|s| s.key == key && !s.close.is_cancelled())
            .ok_or(Reason::Revoked)?;
        session.exercise = keep.lock().take();
        Ok(result)
    }

    pub(crate) fn with_checks<T>(
        &self,
        key: u64,
        operation: impl FnOnce(
            &mut ProjectRuns,
            &ProjectSnapshot,
            CancellationToken,
        ) -> Result<T, Reason>,
    ) -> Result<T, Reason> {
        let mut lock = self.0.lock();
        let session = lock
            .as_mut()
            .filter(|s| s.key == key && !s.close.is_cancelled())
            .ok_or(Reason::Revoked)?;
        let snapshot = session
            .snapshot
            .as_ref()
            .filter(|s| s.active())
            .ok_or(Reason::Revoked)?;
        let answer = operation(&mut session.runs, snapshot, session.close.clone())?;
        if !snapshot.active() || session.close.is_cancelled() {
            return Err(Reason::Revoked);
        }
        Ok(answer)
    }

    /// Page navigation carries only a transient handle. The new view must
    /// retrieve current, still authorized metadata from the service.
    pub fn resume_copy(&self, key: u64) -> Result<Overview, Reason> {
        self.with_checks(key, |_, snapshot, _| Ok(snapshot.overview().clone()))
    }

    pub fn profiles(&self, key: u64) -> Result<Vec<Profile>, Reason> {
        self.with_checks(key, |runs, snapshot, _| runs.profiles(snapshot))
    }

    pub fn plan_checks(&self, key: u64, profile: usize) -> Result<Plan, Reason> {
        self.with_checks(key, |runs, snapshot, _| runs.prepare(snapshot, profile))
    }

    pub fn begin_checks(&self, key: u64, ticket: &str, board: JobBoard) -> Result<JobId, Reason> {
        self.with_checks(key, |runs, snapshot, close| {
            runs.begin(snapshot, ticket, board, close)
        })
    }

    pub fn check_status(&self, key: u64) -> Result<Option<RunView>, Reason> {
        self.with_checks(key, |runs, snapshot, _| Ok(runs.status(snapshot)))
    }

    pub fn stop_checks(&self, key: u64, run: &str) -> Result<bool, Reason> {
        self.with_checks(key, |runs, _, _| Ok(runs.stop(run)))
    }

    /// Verification proves a particular change, never permission to transfer it.
    pub fn verified_change(
        &self,
        key: u64,
        file: usize,
        base_sha: &str,
        proposed_sha: &str,
    ) -> bool {
        self.verified_text(key, file, base_sha)
            .is_some_and(|text| hash(text.as_bytes()) == proposed_sha)
    }

    pub fn verified_text(&self, key: u64, file: usize, base_sha: &str) -> Option<String> {
        self.with_checks(key, |runs, snapshot, _| {
            let file_record = snapshot.overview().files.get(file).ok_or(Reason::Outside)?;
            if file_record.active.sha256 != base_sha || snapshot.read_file(file).is_err() {
                return Err(Reason::Changed);
            }
            Ok(runs.verified_text(snapshot, file, base_sha))
        })
        .ok()
        .flatten()
    }
}
