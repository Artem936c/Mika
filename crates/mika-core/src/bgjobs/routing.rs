//! Project output never enters the game, prompt or command chooser.
use super::{JobBoard, JobId};
use crate::{task_router::TaskRef, work_order::Stamp};
impl JobBoard {
    pub fn last_issued(&self) -> JobId {
        self.inner.board.lock().last_id
    }
    /// Return immutable identities, never names, prompts, logs, paths or output.
    /// Only an open local project may contribute a project report.
    pub fn report_keys(&self, current: Option<(JobId, Stamp)>, after: JobId) -> Vec<TaskRef> {
        let b = self.inner.board.lock();
        if b.closed {
            return vec![];
        }
        b.jobs
            .values()
            .filter_map(|entry| {
                let job = &entry.view;
                if job.remote {
                    return None;
                }
                let mark = job.mark.as_ref()?;
                match job.kind.as_str() {
                    "project_checks" => {
                        let (_, stamp) = current.filter(|(id, _)| *id == job.id)?;
                        Some(TaskRef::Project {
                            job: job.id,
                            run: mark.run.clone(),
                            task: stamp.task_id.0,
                            epoch: stamp.epoch,
                        })
                    }
                    "av_folder" if job.id > after => Some(TaskRef::Batch {
                        job: job.id,
                        run: mark.run.clone(),
                    }),
                    _ => None,
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use crate::{
        task_router::TaskRef,
        work_order::{Stamp, TaskId},
    };
    #[tokio::test]
    async fn local_report_picker_sees_no_names_remote_work_or_released_copies() {
        let board = JobBoard::new(EventBus::new(12));
        let enqueue = |kind: &str| {
            board
                .submit(
                    JobSpec::queued(kind, "private-path"),
                    Box::new(|_| Box::pin(async { Ok(ToolOutput::new("secret-output")) })),
                )
                .unwrap()
                .job
                .id
        };
        let p = enqueue("project_checks");
        let batch = enqueue("av_folder");
        enqueue("audio_convert");
        board.follow_origin(|| true);
        let remote = enqueue("av_folder");
        board.wait(remote, Duration::from_secs(3)).await.unwrap();
        let stamp = Stamp {
            task_id: TaskId(9),
            epoch: 1,
        };
        let active = board.report_keys(Some((p, stamp)), 0);
        assert_eq!(active.len(), 2);
        assert!(matches!(&active[0],TaskRef::Project{job,task:9,epoch:1,..} if *job==p));
        assert!(matches!(&active[1],TaskRef::Batch{job,..} if *job==batch));
        let shown = serde_json::to_string(&active).unwrap();
        assert!(!shown.contains("private") && !shown.contains("secret"));
        assert_eq!(board.report_keys(None, 0), active[1..]);
        assert!(board.report_keys(None, board.last_issued()).is_empty());
        assert!(board.report_keys(Some((remote, stamp)), batch).is_empty());
        board.shutdown(Duration::from_secs(2)).await;
    }
}
