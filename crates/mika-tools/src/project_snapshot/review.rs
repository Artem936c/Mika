//! Keep a copy only while its local viewer owns the source selection.
//! The display receives file numbers and metadata, never a write handle.
use super::*;
use mika_core::{
    policy::gate::selected_project,
    work_order::{current, WorkOrders},
};
use parking_lot::Mutex;
use std::sync::Arc;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

mod checks;
pub(crate) mod ide;

pub type Selection = Option<(Vec<PathBuf>, Vec<PathBuf>)>;
type Reply = Result<Option<Overview>, Reason>;

struct OpenReview {
    key: u64,
    close: CancellationToken,
    finished: CancellationToken,
    failed: Arc<Mutex<Option<Reason>>>,
    runs: crate::project_run::ProjectRuns,
    exercise: Option<TempDir>,
    snapshot: Option<ProjectSnapshot>,
}

impl OpenReview {
    /// Keep the review lock until the new copy version and report are both visible.
    fn update_copy(&mut self) -> Result<&mut ProjectSnapshot, Reason> {
        if self.close.is_cancelled() {
            return Err(Reason::Revoked);
        }
        if self.runs.is_running() {
            return Err(Reason::Busy);
        }
        self.runs.invalidate();
        self.snapshot
            .as_mut()
            .filter(|snapshot| snapshot.active())
            .ok_or(Reason::Revoked)
    }
}

#[derive(Clone, Default)]
pub struct ProjectReviews(
    Arc<Mutex<Option<OpenReview>>>,
    Arc<Mutex<Option<CloseFailure>>>,
);

struct CloseFailure {
    key: u64,
    reason: Reason,
}
impl ProjectReviews {
    pub async fn open(
        &self,
        orders: WorkOrders,
        key: u64,
        select: impl FnOnce() -> Result<Selection, Reason> + Send + 'static,
    ) -> Reply {
        let request = orders.queue_local();
        let finishing = self
            .0
            .lock()
            .as_ref()
            .filter(|previous| {
                previous.close.is_cancelled()
                    || previous.snapshot.as_ref().is_some_and(|p| !p.active())
            })
            .map(|previous| previous.finished.clone());
        if let Some(finished) = finishing {
            finished.cancelled().await;
        }
        let close = CancellationToken::new();
        {
            let mut current = self.0.lock();
            if current.is_some() {
                return Err(Reason::Busy);
            }
            *current = Some(OpenReview {
                key,
                close: close.clone(),
                finished: CancellationToken::new(),
                failed: Default::default(),
                runs: Default::default(),
                exercise: None,
                snapshot: None,
            });
        }
        let (tx, rx) = oneshot::channel::<Reply>();
        let hub = self.clone();
        tokio::spawn(async move {
            let mut answer = Some(tx);
            // A dropped spawn_blocking handle would detach the copy job.
            // Keep its owner alive across cancellation and wait for cleanup.
            let mut building = None;
            let result = request
                .run(
                    "Просмотр локальной копии проекта",
                    async {
                        let ctx = current().ok_or(Reason::Revoked)?;
                        let prepare = async {
                            let Some((roots, exclude)) = tokio::task::spawn_blocking(
                                mika_core::work_order::captured(select),
                            )
                            .await
                            .map_err(|_| Reason::Unreadable)??
                            else {
                                return Ok(None);
                            };
                            let scope =
                                selected_project(ctx, roots, exclude).ok_or(Reason::InvalidRoot)?;
                            let job = building.insert(tokio::task::spawn_blocking(move || {
                                snapshot_project(scope, &[])
                            }));
                            let built = job.await;
                            building = None;
                            let snap = built.map_err(|_| Reason::CopyFailed)??;
                            if !snap.active() {
                                return Err(Reason::Revoked);
                            }
                            Ok(Some(snap))
                        };
                        let next = tokio::select! {
                            biased;
                            _=close.cancelled()=>return Err(Reason::Revoked),
                            result=prepare=>result?,
                        };
                        let Some(snap) = next else {
                            return Ok(());
                        };
                        let view = snap.overview().clone();
                        {
                            let mut slot = hub.0.lock();
                            let session = slot
                                .as_mut()
                                .filter(|s| s.key == key)
                                .ok_or(Reason::Revoked)?;
                            session.snapshot = Some(snap);
                            session.update_copy()?;
                        }
                        if answer
                            .take()
                            .is_some_and(|reply| reply.send(Ok(Some(view))).is_ok())
                        {
                            close.cancelled().await;
                        }
                        Ok(())
                    },
                )
                .await
                .unwrap_or(Err(Reason::Revoked));
            let queued = if let Some(job) = building {
                job.await.ok().and_then(Result::ok)
            } else {
                None
            };
            // Keep the slot reserved until the temporary directory is gone.
            let released = hub.0.lock().as_mut().map(|session| {
                session.close.cancel();
                (
                    session.failed.clone(),
                    session.snapshot.take().or(queued),
                    session.runs.shutdown(),
                    session.exercise.take(),
                )
            });
            if let Some((failed, snapshot, drained, exercise)) = released {
                if let Some(drained) = drained {
                    drained.cancelled().await;
                    if hub.0.lock().as_ref().is_some_and(|s| s.runs.unconfirmed()) {
                        *failed.lock() = Some(Reason::Unconfirmed);
                    }
                }
                if let Some(lesson) = exercise {
                    if !matches!(
                        tokio::task::spawn_blocking(move || lesson.close()).await,
                        Ok(Ok(()))
                    ) {
                        failed.lock().get_or_insert(Reason::CopyFailed);
                    }
                }
                if let Some(snapshot) = snapshot {
                    if !matches!(
                        tokio::task::spawn_blocking(move || snapshot.close()).await,
                        Ok(Ok(()))
                    ) {
                        failed.lock().get_or_insert(Reason::CopyFailed);
                        log::warn!("temporary project copy could not be removed");
                    }
                }
                if let Some(session) = hub.0.lock().take() {
                    if let Some(reason) = *failed.lock() {
                        *hub.1.lock() = Some(CloseFailure {
                            key: session.key,
                            reason,
                        });
                    }
                    session.finished.cancel();
                }
            }
            if let Some(reply) = answer {
                let _ = reply.send(result.map(|()| None));
            }
        });
        rx.await.map_err(|_| Reason::Revoked)?
    }

    pub fn is_open(&self, key: u64) -> bool {
        self.0.lock().as_ref().is_some_and(|s| {
            s.key == key
                && !s.close.is_cancelled()
                && s.snapshot.as_ref().is_some_and(ProjectSnapshot::active)
        })
    }

    pub fn read(&self, key: u64, file: usize) -> Result<Preview, Reason> {
        let state = self.0.lock();
        let slot = state
            .as_ref()
            .filter(|s| s.key == key && !s.close.is_cancelled())
            .ok_or(Reason::Revoked)?;
        slot.snapshot.as_ref().ok_or(Reason::Revoked)?.preview(file)
    }

    /// Native window destruction may bypass a webview's onDestroy hook.
    pub async fn shutdown(&self) -> Result<(), Reason> {
        let key = self.0.lock().as_ref().map(|s| s.key);
        if let Some(key) = key {
            self.close(key).await?;
        }
        Ok(())
    }

    pub async fn close(&self, key: u64) -> Result<bool, Reason> {
        let (finished, failed) = {
            let state = self.0.lock();
            let Some(slot) = state.as_ref().filter(|s| s.key == key) else {
                if let Some(failure) = self.1.lock().as_ref().filter(|f| f.key == key) {
                    return Err(failure.reason);
                }
                return Ok(false);
            };
            slot.close.cancel();
            (slot.finished.clone(), slot.failed.clone())
        };
        finished.cancelled().await;
        if let Some(reason) = *failed.lock() {
            return Err(reason);
        }
        Ok(true)
    }

    #[cfg(test)]
    pub(super) fn test_path(&self) -> Option<PathBuf> {
        self.0
            .lock()
            .as_ref()?
            .snapshot
            .as_ref()
            .map(|s| s.copy_path().to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mika_core::EventBus;

    #[tokio::test]
    async fn copy_update_rechecks_the_current_task_before_mutation() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().to_owned();
        let orders = WorkOrders::new(EventBus::new(16));
        let reviews = ProjectReviews::default();
        reviews
            .open(orders.clone(), 7, move || Ok(Some((vec![path], vec![]))))
            .await
            .unwrap()
            .unwrap();
        {
            let mut slot = reviews.0.lock();
            let session = slot.as_mut().unwrap();
            assert!(session.update_copy().is_ok());
            assert_eq!(orders.stop_control(), 1);
            assert!(matches!(session.update_copy(), Err(Reason::Revoked)));
        }
        reviews.shutdown().await.unwrap();
    }
}
