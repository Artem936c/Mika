//! A temporary boolean proof of recent human interaction for UI Automation.
//! It cannot be queried for a key, position or input history.
use parking_lot::Mutex;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Instant,
};

#[derive(Default, Clone)]
pub struct Activity(Arc<Source>);
#[derive(Default)]
struct Source {
    armed: AtomicBool,
    state: Mutex<Option<Session>>,
}
struct Session {
    id: u64,
    since: Instant,
    serial: u64,
    last: Option<u64>,
}
pub struct Permit {
    source: Activity,
    id: u64,
}

impl Activity {
    pub fn arm(&self, id: u64) -> Option<Permit> {
        let mut session = self.0.state.lock();
        if id == 0 || session.is_some() {
            return None;
        }
        *session = Some(Session {
            id,
            since: Instant::now(),
            serial: 0,
            last: None,
        });
        Some(Permit {
            source: self.clone(),
            id,
        })
    }
    fn update(&self, time: Option<u64>) {
        if !self.0.armed.load(Ordering::Relaxed) {
            return;
        }
        // Never block the low-level stop path behind an observer.
        let Some(mut state) = self.0.state.try_lock() else {
            return;
        };
        if let Some(s) = state.as_mut() {
            s.last = Some(time.unwrap_or_else(|| s.since.elapsed().as_millis() as u64));
            s.serial = s.serial.wrapping_add(1);
        }
    }
    pub fn note_interaction(&self) {
        self.update(None)
    }
    fn lookup(&self, id: Option<u64>, at: Option<u64>) -> Option<u64> {
        if !self.0.armed.load(Ordering::Relaxed) {
            return None;
        }
        let state = self.0.state.lock();
        let s = state.as_ref()?;
        if id.is_some_and(|n| s.id != n) {
            return None;
        }
        let now = at.unwrap_or_else(|| s.since.elapsed().as_millis() as u64);
        (now.checked_sub(s.last?)? <= 700).then_some(s.serial)
    }
    pub fn recent_interaction(&self, id: u64) -> Option<u64> {
        self.lookup(Some(id), None)
    }
    #[cfg(test)]
    pub(super) fn human(&self, at: u64) {
        self.update(Some(at))
    }
    #[cfg(test)]
    pub(super) fn recent(&self, at: u64) -> Option<u64> {
        self.lookup(None, Some(at))
    }
}
impl Permit {
    pub fn enable(&self, enabled: bool) {
        let mut state = self.source.0.state.lock();
        if let Some(s) = state.as_mut().filter(|s| s.id == self.id) {
            s.last = None;
            self.source.0.armed.store(enabled, Ordering::Release);
        }
    }
}
impl Drop for Permit {
    fn drop(&mut self) {
        let mut state = self.source.0.state.lock();
        if state.as_ref().is_some_and(|s| s.id == self.id) {
            self.source.0.armed.store(false, Ordering::Release);
            *state = None;
        }
    }
}
