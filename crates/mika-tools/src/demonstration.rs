//! Typed UI Automation events from an explicitly selected window.
//! No document text, value, mouse position or clipboard is ever requested.
use crate::observation::probe;
use crate::sys::Windows;
use mika_core::{
    demo::{
        same_source, Action, Activity, DemoStep, ObservedInput, Permit, Recorder, Role, Status,
        Target,
    },
    work_order::{Stamp, WindowSource, WorkOrders},
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Deserialize, Clone, Copy)]
#[serde(tag = "edit", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    Pause,
    Resume,
    Remove { index: usize },
    Repeat { index: usize },
}
#[derive(Clone, Serialize)]
pub struct View {
    pub task: u64,
    pub status: Status,
    pub active: Option<u8>,
    pub repeat: Option<usize>,
    pub steps: Vec<DemoStep>,
    pub revision: u64,
}
#[derive(Clone, Copy)]
pub struct Ticket {
    handle: u64,
    serial: u64,
    epoch: u64,
}
struct Inner {
    recorder: Recorder,
    permit: Option<Permit>,
    active: Option<u8>,
    epoch: u64,
    last: u64,
    revision: u64,
    closed: bool,
}
pub struct Feed {
    windows: Arc<dyn Windows>,
    activity: Activity,
    task: u64,
    sources: Vec<WindowSource>,
    inner: Mutex<Inner>,
}
impl Feed {
    pub fn new(
        windows: Arc<dyn Windows>,
        orders: WorkOrders,
        stamp: Stamp,
        sources: Vec<WindowSource>,
    ) -> Option<Self> {
        let task = stamp.task_id.0;
        let activity = orders.demo_activity.clone();
        let permit = activity.arm(task)?;
        if sources.iter().any(|s| {
            s.id.pid == std::process::id()
                || s.process.eq_ignore_ascii_case(&crate::own_process())
                || probe(&*windows, s.id.handle).is_none_or(|w| !same_source(s, &w))
        }) {
            return None;
        }
        let recorder = Recorder::start(orders, stamp, sources.clone())?;
        Some(Self {
            windows,
            activity,
            sources,
            task,
            inner: Mutex::new(Inner {
                recorder,
                permit: Some(permit),
                active: None,
                epoch: 0,
                last: 0,
                revision: 1,
                closed: false,
            }),
        })
    }
    pub fn view(&self) -> View {
        let i = self.inner.lock();
        View {
            task: self.task,
            status: if i.closed {
                Status::Stopped
            } else {
                i.recorder.status()
            },
            active: if i.closed { None } else { i.recorder.active() },
            repeat: i.recorder.repeating(),
            steps: i.recorder.steps().to_vec(),
            revision: i.revision,
        }
    }
    pub fn edit(&self, edit: Edit) -> bool {
        self.edit_at(None, edit)
    }
    pub fn edit_at(&self, revision: Option<u64>, edit: Edit) -> bool {
        let mut state = self.inner.lock();
        if state.closed || revision.is_some_and(|r| r != state.revision) {
            return false;
        }
        let ok = match edit {
            Edit::Pause => state.recorder.pause(),
            Edit::Resume => state.recorder.resume(),
            Edit::Repeat { index } => state.recorder.repeat(index),
            Edit::Remove { index } => state.recorder.remove(index),
        };
        if ok {
            if let Some(p) = &state.permit {
                p.enable(false)
            }
            state.active = None;
            state.epoch += 1;
            state.revision += 1;
        }
        ok
    }
    pub fn close(&self) {
        let mut state = self.inner.lock();
        state.closed = true;
        state.active = None;
        state.permit = None;
    }
    pub fn live(&self) -> bool {
        let i = self.inner.lock();
        !i.closed && !matches!(i.recorder.status(), Status::Stopped | Status::Replaced)
    }
    #[cfg(windows)]
    pub(crate) fn selected(&self) -> impl Iterator<Item = u64> + '_ {
        self.sources.iter().map(|s| s.id.handle)
    }
    pub fn focus_boundary(&self, handle: u64) {
        let mut state = self.inner.lock();
        if !state.closed
            && state
                .recorder
                .active()
                .is_some_and(|s| self.sources[usize::from(s) - 1].id.handle == handle)
        {
            state.recorder.focus_boundary();
        }
    }
    fn status(&self) -> Status {
        let state = self.inner.lock();
        if state.closed {
            Status::Stopped
        } else {
            state.recorder.status()
        }
    }
    #[cfg(any(windows, test))]
    pub(crate) fn fresh(&self, handle: u64) -> bool {
        matches!(self.status(), Status::Watching | Status::Waiting)
            && self
                .sources
                .iter()
                .find(|s| s.id.handle == handle)
                .is_some_and(|s| probe(&*self.windows, handle).is_some_and(|w| same_source(s, &w)))
    }
    /// Ignore the title of any unselected foreground window. Only compare
    /// its native identity to the in-memory selection.
    pub fn observe(&self, handle: u64) -> Status {
        let status = self.status();
        if !matches!(status, Status::Waiting | Status::Watching) {
            return status;
        }
        let next = self
            .sources
            .iter()
            .find(|s| s.id.handle == handle)
            .and_then(|_| probe(&*self.windows, handle));
        let mut state = self.inner.lock();
        if state.closed {
            return Status::Stopped;
        }
        let status = state.recorder.enter(next.as_ref());
        let active = state.recorder.active();
        if state.active != active {
            state.active = active;
            state.epoch += 1;
            if let Some(p) = &state.permit {
                p.enable(active.is_some())
            }
        }
        status
    }
    pub fn ticket(&self, handle: u64, pid: u32) -> Option<Ticket> {
        let serial = self.activity.recent_interaction(self.task)?;
        let state = self.inner.lock();
        let source = &self.sources[usize::from(state.recorder.active()?) - 1];
        if state.closed
            || source.id.handle != handle
            || source.id.pid != pid
            || serial <= state.last
        {
            return None;
        }
        Some(Ticket {
            handle,
            serial,
            epoch: state.epoch,
        })
    }
    pub fn record(
        &self,
        ticket: Ticket,
        foreground: u64,
        role: Role,
        action: Action,
        target: Target,
    ) -> bool {
        {
            let state = self.inner.lock();
            if foreground != ticket.handle
                || state.closed
                || state.epoch != ticket.epoch
                || state.last >= ticket.serial
                || state.recorder.status() != Status::Watching
            {
                return false;
            }
        }
        let Some(window) = probe(&*self.windows, foreground) else {
            self.observe(0);
            return false;
        };
        let mut state = self.inner.lock();
        if state.closed
            || state.epoch != ticket.epoch
            || state.last >= ticket.serial
            || self.activity.recent_interaction(self.task) != Some(ticket.serial)
            || state.recorder.enter(Some(&window)) != Status::Watching
        {
            return false;
        }
        let ok = state.recorder.push(ObservedInput {
            window,
            role,
            action,
            target,
            protected: false,
            injected: false,
        });
        if ok {
            state.last = ticket.serial;
            state.revision += 1;
            if state.recorder.active().is_none() {
                state.active = None;
                if let Some(p) = &state.permit {
                    p.enable(false)
                }
            }
        }
        ok
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        sys::{Rect, WindowInfo},
        testing::env,
    };
    use mika_core::work_order::{Goal, Scope};

    #[test]
    fn passive_demo_rechecks_origin_discards_late_events_and_stays_outside_a_third_window() {
        let (env, f) = env();
        for id in [7, 9, 11] {
            f.windows.lock().push(WindowInfo {
                id,
                process: "studio.exe".into(),
                title: format!("ПРОЕКТ {id}"),
            });
            f.window_bounds.lock().insert(
                id,
                Rect {
                    x: 50,
                    y: 50,
                    w: 380,
                    h: 280,
                },
            );
        }
        *f.monitor_bounds.lock() = vec![Rect {
            x: 0,
            y: 0,
            w: 1200,
            h: 800,
        }];
        let orders = WorkOrders::new(env.shared.bus.clone());
        let task = orders.begin(Goal::new("Демонстрация"), Scope::default());
        let stamp = orders.stamp(task).unwrap();
        let source = |id| crate::observation::probe(&*env.windows, id).unwrap();
        let feed = Feed::new(
            env.windows.clone(),
            orders.clone(),
            stamp,
            vec![source(7), source(9)],
        )
        .unwrap();
        assert_eq!(feed.observe(11), Status::Waiting);
        assert_eq!(feed.observe(7), Status::Watching);
        assert!(feed.fresh(7));
        *f.monitor_bounds.lock() = vec![Rect {
            x: 0,
            y: 0,
            w: 1400,
            h: 880,
        }];
        assert!(
            feed.fresh(7),
            "moving a window does not change its identity"
        );
        assert!(feed.ticket(7, 120).is_none());
        orders.demo_activity.note_interaction();
        assert!(feed.ticket(11, 120).is_none());
        assert!(feed.ticket(7, 123).is_none());
        let ticket = feed.ticket(7, 120).unwrap();
        assert!(feed.record(ticket, 7, Role::Button, Action::Press, Target::Export));
        assert!(!feed.record(ticket, 7, Role::Button, Action::Press, Target::Export));
        orders.demo_activity.note_interaction();
        let previous = feed.ticket(7, 120).unwrap();
        assert_eq!(feed.observe(9), Status::Watching);
        assert!(!feed.record(previous, 7, Role::Button, Action::Press, Target::Save));
        assert!(feed.ticket(9, 120).is_none());
        orders.demo_activity.note_interaction();
        assert!(feed.record(
            feed.ticket(9, 120).unwrap(),
            9,
            Role::Edit,
            Action::Fill,
            Target::FileName
        ));
        feed.focus_boundary(9);
        orders.demo_activity.note_interaction();
        assert!(feed.record(
            feed.ticket(9, 120).unwrap(),
            9,
            Role::Edit,
            Action::Fill,
            Target::FileName
        ));
        assert_eq!(feed.view().steps.len(), 3);
        assert_eq!(feed.observe(11), Status::Outside);
        assert!(!feed.fresh(7));
        orders.demo_activity.note_interaction();
        assert!(feed.ticket(11, 120).is_none());
        assert_eq!(feed.observe(7), Status::Outside);
        assert!(feed.edit(Edit::Resume));
        assert_eq!(feed.observe(7), Status::Watching);
        orders.demo_activity.note_interaction();
        let late = feed.ticket(7, 120).unwrap();
        f.windows.lock()[0].title = "Другая книга".into();
        assert!(!feed.record(late, 7, Role::Button, Action::Press, Target::Save));
        assert_eq!(feed.view().status, Status::Replaced);
        orders.stop_control();
        assert_eq!(feed.view().steps.len(), 3);
        assert!(f.tree_reads.lock().is_empty());
        let json = serde_json::to_string(&feed.view()).unwrap();
        assert!(
            !json.contains("ПРОЕКТ") && !json.contains("книга") && !json.contains("studio.exe")
        );
    }
}
