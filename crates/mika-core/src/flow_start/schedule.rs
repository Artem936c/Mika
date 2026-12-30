use super::*;
use crate::bgjobs::{JobState, JobView};

impl Clock {
    pub fn now() -> Self {
        let local = chrono::Local::now();
        Self::at(local.naive_local(), local.timestamp_millis())
    }
    pub fn at(value: NaiveDateTime, ms: i64) -> Self {
        Self {
            wall: i64::from(value.num_days_from_ce()) * 1440
                + i64::from(value.hour() * 60 + value.minute()),
            ms,
        }
    }
    pub fn elapsed_since(&self, wall: i64) -> i64 {
        self.wall - wall
    }
}
impl When {
    fn on(self, date: i64) -> bool {
        // The first day in the proleptic Gregorian calendar was Monday.
        self.days & (1 << (date - 1).rem_euclid(7)) != 0
    }
    pub(super) fn valid(self) -> bool {
        (1..=127).contains(&self.days) && self.minute < 1440
    }
    fn slot(self, date: i64) -> i64 {
        date * 1440 + i64::from(self.minute)
    }
}
impl Completed {
    pub fn from_job(job: &JobView) -> Option<Self> {
        if job.remote || !matches!(job.state, JobState::Done | JobState::Failed) {
            return None;
        }
        let mark = job.mark.as_ref()?;
        Some(Self {
            job: job.id,
            run: mark.run.clone(),
            seq: mark.seq,
            at: mark.updated_ms,
            failed: job.state == JobState::Failed,
        })
    }
}
impl Rule {
    pub fn event(&self, job: &Completed) -> Option<Signal> {
        let event = self.config.job?;
        if !self.config.enabled
            || event == Event::Failed && !job.failed
            || job.seq == 0
            || job.job == 0
            || job.run.is_empty()
            || job.run.len() > 120
            || job.at <= self.armed.ms
        {
            return None;
        }
        Some(Signal {
            rule: self.id,
            version: self.version,
            origin: Origin::Job,
            signal: Target::Job {
                job: job.job,
                run: job.run.clone(),
            },
            late: false,
            at: job.at,
        })
    }
    pub fn next_clock(&self, now: Clock) -> Option<i64> {
        let schedule = self
            .config
            .schedule
            .filter(|s| s.valid() && self.config.enabled)?;
        let current = now.wall.max(self.armed.wall);
        let day = current.div_euclid(1440);
        (day..=day + 7)
            .filter(|d| schedule.on(*d))
            .map(|d| schedule.slot(d))
            .find(|slot| *slot > current)
    }
    pub fn due(&self, now: Clock) -> Option<Signal> {
        let schedule = self
            .config
            .schedule
            .filter(|s| s.valid() && self.config.enabled)?;
        let day = now.wall.div_euclid(1440);
        // One recent missed minute produces a suggestion. No catch-up loop.
        let slot = [day, day - 1]
            .into_iter()
            .filter(|d| schedule.on(*d))
            .map(|d| schedule.slot(d))
            .find(|slot| *slot > self.armed.wall && (0..1440).contains(&(now.wall - *slot)))?;
        let late = now.wall > slot;
        Some(Signal {
            rule: self.id,
            version: self.version,
            origin: Origin::Clock,
            signal: Target::Clock(slot),
            late,
            at: now.ms.saturating_sub((now.wall - slot) * 60_000),
        })
    }
}
