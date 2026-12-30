//! In-app stop exercise. The sole effect is an in-memory counter on this
//! window. It never types, reads a chat, calls a provider, or sends a message.
use crate::control::{ActionKind, Admission, InputLease};
use crate::escape::{EscapeTracker, KeyEdge};
use crate::work_order::{Goal, Outcome, Phase, Scope, Stamp, WindowSource, WorkOrders};
use serde::Serialize;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::{Duration, Instant};

#[cfg(test)]
mod tests;

const STEP: Duration = Duration::from_millis(380);
const DELAY: Duration = Duration::from_millis(1500);
const MAX_STEPS: u32 = 48;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Scrolling,
    Paused,
    Waiting,
    Passed,
    Failed,
    Cancelled,
    Finished,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Report {
    pub key: u64,
    pub phase: Stage,
    pub count: u32,
    pub stopped_at: Option<u32>,
    pub escaped: bool,
    pub synthetic_ignored: bool,
    pub reply_denied: bool,
    pub shared: bool,
}

pub struct Run {
    orders: WorkOrders,
    stamp: Stamp,
    source: WindowSource,
    lease: Option<InputLease>,
    escaped: Arc<AtomicBool>,
    report: Report,
    next: Instant,
    /// This action is prepared before the interruption. Once frozen, a
    /// later poll presents the old revision to the regular admission gate.
    pending: Stamp,
}

impl Run {
    /// Called only after an explicit "scroll the list" in this window.
    /// This is a test surface, so no external window selector is accepted.
    pub fn begin(
        orders: WorkOrders,
        source: WindowSource,
        shared: bool,
        now: Instant,
    ) -> Result<Self, Admission> {
        if !orders.control_available() {
            return Err(Admission::Ended);
        }
        if !orders.active().is_empty() {
            return Err(Admission::Focus);
        }
        let escaped = Arc::new(AtomicBool::new(false));
        let scope = Scope::lab(escaped.clone());
        let task = orders.begin(
            Goal::new("Проверка остановки · пролистай учебный список"),
            scope,
        );
        let stamp = orders.stamp(task).ok_or(Admission::Ended)?;
        let mut run = Self {
            orders,
            source,
            stamp,
            escaped,
            lease: None,
            next: now + STEP,
            pending: stamp,
            report: Report {
                key: task.0,
                phase: Stage::Scrolling,
                count: 0,
                stopped_at: None,
                escaped: false,
                synthetic_ignored: false,
                reply_denied: false,
                shared,
            },
        };
        if !run.orders.allow_source(stamp, run.source.clone()) {
            return Err(Admission::Scope);
        }
        if shared {
            if !run.orders.allow_focus(stamp) {
                return Err(Admission::Focus);
            }
            run.lease = Some(run.orders.share(stamp, run.source.id)?);
        }
        // Two program-generated press/release pairs, passed only to the
        // classifier. No injected input is sent to any foreground program.
        let mut tracker = EscapeTracker::default();
        run.report.synthetic_ignored = [0, 10, 160, 170]
            .into_iter()
            .all(|at| !tracker.dispatch(&run.orders, KeyEdge::Injected, at))
            && run.allowed(stamp) == Admission::Allowed;
        Ok(run)
    }

    pub fn key(&self) -> u64 {
        self.report.key
    }
    pub fn active(&self) -> bool {
        matches!(
            self.report.phase,
            Stage::Scrolling | Stage::Paused | Stage::Waiting
        )
    }
    pub fn report(&self) -> Report {
        self.report
    }
    fn allowed(&self, stamp: Stamp) -> Admission {
        let command = if self.report.shared {
            ActionKind::Shared(self.source.id)
        } else {
            ActionKind::Window(self.source.id)
        };
        self.orders.admit(stamp.task_id, stamp.epoch, command)
    }
    fn scroll(&mut self, stamp: Stamp) -> bool {
        if self.allowed(stamp) != Admission::Allowed {
            return false;
        }
        // Both the effect and ownership check are under the stop lock.
        // The stop cannot interleave between admission and the increment.
        self.orders.update(stamp, |entry| {
            if self.report.shared && entry.shared != Some(self.source.id) {
                return false;
            }
            self.report.count += 1;
            entry.view.phase = Phase::Doing;
            entry.view.step_id = self.report.count as u64;
            true
        })
    }
    fn freeze(&mut self, now: Instant) {
        self.lease = None;
        self.report.escaped = self.escaped.load(Ordering::Acquire);
        self.report.stopped_at = Some(self.report.count);
        if self.report.escaped {
            self.report.phase = Stage::Waiting;
            self.next = now + DELAY;
        } else {
            self.report.phase = Stage::Cancelled;
        }
    }
    pub fn cancel(&mut self) {
        self.orders.cancel_order(self.stamp.task_id);
        self.lease = None;
        if self.active() {
            self.report.phase = Stage::Cancelled;
        }
    }
    pub fn resume(&mut self, fresh: &WindowSource, now: Instant) -> bool {
        if self.report.phase != Stage::Paused || *fresh != self.source {
            return false;
        }
        let Some(paused) = self.orders.stamp(self.stamp.task_id) else {
            return false;
        };
        if !self.orders.resume_source(paused, fresh.clone()) {
            return false;
        }
        self.reacquire(now)
    }
    fn reacquire(&mut self, now: Instant) -> bool {
        let Some(current) = self.orders.stamp(self.stamp.task_id) else {
            return false;
        };
        if current == self.stamp
            || self.orders.source(current, self.source.id.handle).as_ref() != Some(&self.source)
        {
            return false;
        }
        if self.report.shared {
            let Ok(lease) = self.orders.share(current, self.source.id) else {
                return false;
            };
            self.lease = Some(lease);
        }
        self.stamp = current;
        self.pending = current;
        self.report.phase = Stage::Scrolling;
        self.next = now + STEP;
        true
    }

    pub fn advance(&mut self, now: Instant) -> Report {
        if self.report.phase == Stage::Waiting {
            if now >= self.next {
                let denied = self.allowed(self.pending) == Admission::Ended;
                let executed = self.scroll(self.pending);
                self.report.reply_denied = denied && !executed;
                self.report.phase = if self.report.escaped
                    && self.report.synthetic_ignored
                    && self.report.reply_denied
                    && self.report.stopped_at == Some(self.report.count)
                    && self.report.count > 0
                {
                    Stage::Passed
                } else {
                    Stage::Failed
                };
            }
        } else if self.active() {
            match self.allowed(self.stamp) {
                Admission::Allowed => {
                    if now >= self.next {
                        if self.scroll(self.stamp) {
                            self.pending = self.stamp;
                            self.next = now + STEP;
                            if self.report.count >= MAX_STEPS
                                && self.orders.finish(self.stamp, Outcome::Completed)
                            {
                                self.lease = None;
                                self.report.phase = Stage::Finished;
                            }
                        } else if self.orders.stamp(self.stamp.task_id).is_none() {
                            self.freeze(now)
                        }
                    }
                }
                Admission::Paused => {
                    self.report.phase = Stage::Paused;
                    self.lease = None;
                }
                Admission::Stale => {
                    // The user may also have resumed from the island card.
                    if !self.reacquire(now) {
                        self.cancel();
                    }
                }
                Admission::Ended => self.freeze(now),
                _ => self.cancel(),
            }
        }
        self.report
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        self.cancel();
    }
}
