//! The existing local runner holds at most one live input sheet.
//! This receiver never persists and never survives an order revision.
use super::*;
use crate::work_order::OrderContext;
use parking_lot::Mutex;
use std::{sync::Arc, time::Duration};
use tokio::sync::oneshot;
#[derive(Clone, Default)]
pub struct Gate(Arc<Mutex<Option<Slot>>>);
struct Slot {
    owner: OrderContext,
    permit: Permit,
    tx: oneshot::Sender<()>,
}
pub struct Wait {
    gate: Gate,
    owner: OrderContext,
    rule: u64,
    receiver: oneshot::Receiver<()>,
}

impl Gate {
    pub fn stop(&self) {
        self.0.lock().take();
    }
    pub fn target(&self) -> Option<Target> {
        self.0
            .lock()
            .as_ref()
            .filter(|s| s.live())
            .map(|s| s.permit.signal.clone())
    }
    pub fn close_target(&self, target: &Target) {
        let mut slot = self.0.lock();
        if slot.as_ref().is_some_and(|s| &s.permit.signal == target) {
            *slot = None
        }
    }
    pub fn expire(&self, now: Clock) {
        let mut slot = self.0.lock();
        if slot
            .as_ref()
            .is_some_and(|s| matches!(s.permit.signal,Target::Clock(t) if now.elapsed_since(t)>0))
        {
            *slot = None
        }
    }

    pub fn arm(&self, order: &OrderContext, rule: &Rule, signal: Target) -> Result<Wait> {
        let mut slot = self.0.lock();
        if slot.as_ref().is_some_and(Slot::live) || !order.is_live() || !rule.config.enabled {
            return Err(Error::Blocked);
        }
        match &signal {
            Target::Job { job, run }
                if *job > 0 && !run.is_empty() && rule.config.job.is_some() => {}
            Target::Clock(_) if rule.config.schedule.is_some() => {}
            _ => return Err(Error::Format),
        }
        let (tx, receiver) = oneshot::channel();
        let permit = Permit {
            rule: rule.id,
            version: rule.version,
            signal,
            live: true,
        };
        *slot = Some(Slot {
            owner: order.clone(),
            permit,
            tx,
        });
        Ok(Wait {
            gate: self.clone(),
            owner: order.clone(),
            rule: rule.id,
            receiver,
        })
    }
    pub fn retain(&self, rules: &[Rule]) {
        let mut slot = self.0.lock();
        if slot.as_ref().is_some_and(|s| {
            !s.live()
                || !rules.iter().any(|r| {
                    r.id == s.permit.rule && r.config.enabled && r.version == s.permit.version
                })
        }) {
            *slot = None
        }
    }
    pub fn notify(&self, book: &Book<'_>, signal: &Signal, can_run: bool) -> Result<Route> {
        let mut slot = self.0.lock();
        let same = slot
            .as_ref()
            .filter(|s| s.permit.rule == signal.rule && s.permit.signal == signal.signal);
        let allowed = same.filter(|s| can_run && s.live()).map(|s| &s.permit);
        let result = book.receive(signal, allowed)?;
        if same.is_some() {
            // A late or refused matching event closes this one wait.
            // It must not silently arm the next day's execution.
            if let Some(w) = slot.take().filter(|w| result == Route::Run && w.live()) {
                let _ = w.tx.send(());
            }
        }
        Ok(result)
    }
}
impl Slot {
    fn live(&self) -> bool {
        !self.tx.is_closed() && self.owner.is_live()
    }
}
impl Wait {
    pub async fn ready(mut self, book: &Book<'_>) -> Result<()> {
        tokio::select! {biased;
            _=self.owner.revoked()=>return Err(Error::Blocked),
            _=tokio::time::sleep(Duration::from_secs(8*86400))=>return Err(Error::Stale),
            ready=&mut self.receiver=>ready.map_err(|_|Error::Blocked)?,
        };
        book.binding(self.rule)?;
        self.owner.is_live().then_some(()).ok_or(Error::Blocked)
    }
}
impl Drop for Wait {
    fn drop(&mut self) {
        self.receiver.close();
        let mut slot = self.gate.0.lock();
        if slot
            .as_ref()
            .is_some_and(|s| s.owner.same_order(&self.owner) && s.tx.is_closed())
        {
            *slot = None
        }
    }
}
