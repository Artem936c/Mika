//! A small in-memory status journal, updated under the same lock as the
//! snapshot and event. It includes no titles, paths, filenames or error text.
use super::{Job, JobBoard, JobHandle, JobId, JobState};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) const TRAIL_LIMIT: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobCounts {
    pub passed: u32,
    pub failed: u32,
    pub total: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunMark {
    pub run: String,
    pub seq: u64,
    pub updated_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counts: Option<JobCounts>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RunPoint {
    pub seq: u64,
    pub updated_ms: i64,
    pub state: JobState,
    pub share: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counts: Option<JobCounts>,
}

#[derive(Debug, Serialize)]
pub struct JobTrail {
    pub id: JobId,
    pub run: String,
    pub omitted: u64,
    pub points: Vec<RunPoint>,
}

impl RunMark {
    pub(super) fn new() -> Self {
        // A correlation id, never an authority. Numeric job ids are recycled
        // at process restart. A separate sequence disambiguates coarse clocks.
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let run = format!(
            "{:x}-{:x}-{:x}",
            chrono::Utc::now().timestamp_micros(),
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        Self {
            run,
            seq: 0,
            updated_ms: 0,
            counts: None,
        }
    }
}

impl Job {
    pub(super) fn record(&mut self) {
        let Some(mark) = self.view.mark.as_mut() else {
            return;
        };
        mark.seq += 1;
        mark.updated_ms = chrono::Utc::now().timestamp_millis();
        if self.points.len() >= TRAIL_LIMIT {
            self.points.pop_front();
        }
        self.points.push_back(RunPoint {
            seq: mark.seq,
            updated_ms: mark.updated_ms,
            state: self.view.state,
            share: self.view.share,
            counts: mark.counts,
        });
    }
}

impl JobBoard {
    pub fn trail(&self, id: JobId, run: &str) -> Option<JobTrail> {
        let b = self.inner.board.lock();
        let job = b.jobs.get(&id)?;
        let mark = job.view.mark.as_ref().filter(|m| m.run == run)?;
        Some(JobTrail {
            id,
            run: mark.run.clone(),
            omitted: mark.seq - job.points.len() as u64,
            points: job.points.iter().cloned().collect(),
        })
    }
}

impl JobHandle {
    /// Outcomes of items already checked, independent of the tool's progress
    /// percentage. A partial batch may have a usable result and still errors.
    pub fn set_counts(&self, passed: usize, failed: usize, total: usize) {
        let (Ok(passed), Ok(failed), Ok(total)) = (
            u32::try_from(passed),
            u32::try_from(failed),
            u32::try_from(total),
        ) else {
            return;
        };
        if total == 0 || passed > total || failed > total - passed {
            return;
        }
        let counts = JobCounts {
            passed,
            failed,
            total,
        };
        self.board.change(self.id, |view| {
            let Some(mark) = view.mark.as_mut() else {
                return false;
            };
            if mark.counts.is_some_and(|c| {
                c == counts || c.total != total || c.passed > passed || c.failed > failed
            }) {
                return false;
            }
            mark.counts = Some(counts);
            true
        });
    }
}

impl super::JobView {
    /// A folder can finish with useful outputs even when one item failed.
    pub fn incomplete(&self) -> bool {
        self.mark
            .as_ref()
            .and_then(|m| m.counts)
            .is_some_and(|c| c.passed < c.total)
    }
}
