//! A visual loop cannot receive fresh time or scrolls after a resume.
//! Count every movement, including the initial walk to the top and the
//! return to a candidate after checking for namesakes.

use std::{
    sync::{
        atomic::{AtomicBool, AtomicU16, Ordering},
        Arc, OnceLock,
    },
    time::{Duration, Instant},
};

#[derive(Clone, Debug)]
pub struct ScrollBudget(Arc<Budget>);

#[derive(Debug)]
struct Budget {
    limit: u16,
    seconds: u16,
    start: OnceLock<Instant>,
    used: AtomicU16,
    exhausted: AtomicBool,
}

impl ScrollBudget {
    pub(super) fn new(limit: u16, seconds: u16) -> Self {
        Self(Arc::new(Budget {
            limit,
            seconds,
            start: OnceLock::new(),
            used: AtomicU16::new(0),
            exhausted: AtomicBool::new(false),
        }))
    }
    pub fn open(&self, now: Instant) -> bool {
        self.0.start.get_or_init(|| now);
        self.active(now)
    }
    pub fn active(&self, now: Instant) -> bool {
        if self.exhausted() {
            return false;
        }
        if self.0.start.get().is_some_and(|start| {
            now.saturating_duration_since(*start) >= Duration::from_secs(u64::from(self.0.seconds))
        }) {
            self.0.exhausted.store(true, Ordering::Release);
            return false;
        }
        true
    }
    pub fn reserve(&self, now: Instant) -> bool {
        if self.0.start.get().is_none() || !self.active(now) {
            return false;
        }
        let mut used = self.used();
        while used < self.0.limit {
            match self
                .0
                .used
                .compare_exchange(used, used + 1, Ordering::AcqRel, Ordering::Acquire)
            {
                Ok(_) => return true,
                Err(actual) => used = actual,
            }
        }
        self.0.exhausted.store(true, Ordering::Release);
        false
    }
    pub fn used(&self) -> u16 {
        self.0.used.load(Ordering::Acquire)
    }
    pub fn exhausted(&self) -> bool {
        self.0.exhausted.load(Ordering::Acquire)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resuming_a_walk_uses_the_same_scroll_count_and_deadline() {
        let walk = ScrollBudget::new(2, 3);
        let before = Instant::now();
        assert!(walk.open(before));
        assert!(walk.reserve(before));
        let resumed = walk.clone();
        assert!(resumed.open(before + Duration::from_secs(1)));
        assert!(resumed.reserve(before + Duration::from_secs(2)));
        assert_eq!(walk.used(), 2);
        assert!(!walk.reserve(before + Duration::from_secs(2)));
        assert!(walk.exhausted());
        assert_eq!(resumed.used(), 2);

        let short = ScrollBudget::new(10, 2);
        assert!(!short.reserve(before));
        let short = ScrollBudget::new(10, 2);
        assert!(short.open(before));
        assert!(!short.clone().open(before + Duration::from_secs(2)));
        assert!(!short.reserve(before + Duration::from_secs(2)));
        assert_eq!(short.used(), 0);
    }

    #[test]
    fn competing_observers_do_not_each_get_the_last_move() {
        let now = Instant::now();
        let walk = ScrollBudget::new(1, 5);
        assert!(walk.open(now));
        let tasks = (0..12)
            .map(|_| {
                let copy = walk.clone();
                std::thread::spawn(move || copy.reserve(now))
            })
            .collect::<Vec<_>>();
        assert_eq!(
            tasks
                .into_iter()
                .map(|h| h.join().unwrap())
                .filter(|&r| r)
                .count(),
            1
        );
        assert_eq!(walk.used(), 1);
    }
}
