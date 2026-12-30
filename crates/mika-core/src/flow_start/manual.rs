//! One short-lived grant for an explicit local gesture, shared by voice,
//! the chat composer, a system shortcut and a widget.
use super::{Book, Error, Origin, Rule, Version};
use crate::work_order::LocalRequest;
use parking_lot::Mutex;
use serde::Serialize;
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};
#[derive(Serialize)]
pub struct Launch {
    pub ticket: u64,
    pub origin: Origin,
    pub rule: Rule,
}
struct Pending {
    id: u64,
    selected: bool,
    origin: Origin,
    at: Instant,
    choices: Vec<Rule>,
    grant: LocalRequest,
}
#[derive(Default)]
pub struct Manual {
    counter: AtomicU64,
    request: Mutex<Option<Pending>>,
}

impl Pending {
    fn live(&self, id: u64, selected: bool) -> bool {
        self.id == id
            && self.selected == selected
            && self.at.elapsed() < Duration::from_secs(30)
            && self.grant.is_current()
    }
}

impl Manual {
    pub fn stop(&self) {
        self.request.lock().take();
    }
    fn next(&self) -> u64 {
        self.counter.fetch_add(1, Ordering::Relaxed) + 1
    }
    pub fn store(&self, grant: LocalRequest, origin: Origin, choices: Vec<Rule>) -> u64 {
        let id = self.next();
        *self.request.lock() = Some(Pending {
            id,
            origin,
            choices,
            grant,
            selected: false,
            at: Instant::now(),
        });
        id
    }
    pub fn candidates(&self, book: &Book<'_>, id: u64) -> Result<(Origin, Vec<Rule>), Error> {
        let (origin, matches) = {
            let state = self.request.lock();
            let x = state
                .as_ref()
                .filter(|x| x.live(id, false))
                .ok_or(Error::Stale)?;
            (x.origin, x.choices.clone())
        };
        for rule in &matches {
            book.manual(rule.id, origin)?;
        }
        Ok((origin, matches))
    }
    pub fn choose(&self, book: &Book<'_>, id: u64, rule: u64) -> Result<Launch, Error> {
        let mut state = self.request.lock();
        let x = state
            .as_mut()
            .filter(|x| x.live(id, false) && x.choices.iter().any(|v| v.id == rule))
            .ok_or(Error::Stale)?;
        let row = book.manual(rule, x.origin)?;
        x.selected = true;
        x.choices = vec![row.clone()];
        x.id = self.next();
        Ok(Launch {
            ticket: x.id,
            origin: x.origin,
            rule: row,
        })
    }
    pub fn take(
        &self,
        book: &Book<'_>,
        ticket: u64,
        v: Version,
    ) -> Result<(LocalRequest, u64), Error> {
        let x = {
            let mut state = self.request.lock();
            if !state.as_ref().is_some_and(|x| x.live(ticket, true)) {
                return Err(Error::Stale);
            }
            state.take().ok_or(Error::Stale)?
        };
        let rule = x.choices.first().ok_or(Error::Stale)?;
        if book.manual(rule.id, x.origin)?.version != v {
            return Err(Error::Stale);
        }
        Ok((x.grant, rule.id))
    }
}
