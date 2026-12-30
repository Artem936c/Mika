//! One-shot, order-local subscriptions. No polling of other windows or
//! queues. A dropped receiver, command stop or timeout removes the lease.
use crate::{flow::Signal, work_order::OrderContext};
use parking_lot::Mutex;
use std::{collections::BTreeMap, sync::Arc, time::Duration};
use tokio::{sync::oneshot, time::Instant};
#[cfg(test)]
mod tests;

#[derive(Default, Clone)]
pub struct WaitHub(Arc<Mutex<Registry>>);
#[derive(Default)]
struct Registry {
    last: u64,
    items: BTreeMap<u64, Record>,
}
struct Record {
    order: OrderContext,
    source: u64,
    signal: Signal,
    deadline: Instant,
    tx: oneshot::Sender<bool>,
}
pub struct Subscription {
    hub: WaitHub,
    order: OrderContext,
    id: u64,
    deadline: Instant,
    rx: oneshot::Receiver<bool>,
}
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum WaitResult {
    Ready,
    Failed,
    Timeout,
    Stopped,
}
impl WaitHub {
    pub fn pending(&self) -> usize {
        self.0.lock().items.len()
    }
    pub fn observe(
        &self,
        order: &OrderContext,
        source: u64,
        signal: Signal,
        timeout: Duration,
    ) -> Option<Subscription> {
        if source == 0
            || timeout.is_zero()
            || timeout > Duration::from_secs(600)
            || !order.is_live()
        {
            return None;
        }
        let (tx, rx) = oneshot::channel();
        let deadline = Instant::now() + timeout;
        let mut r = self.0.lock();
        if r.items.len() >= 120 {
            return None;
        }
        r.last = r.last.checked_add(1)?;
        let id = r.last;
        r.items.insert(
            id,
            Record {
                order: order.clone(),
                source,
                signal,
                deadline,
                tx,
            },
        );
        Some(Subscription {
            hub: self.clone(),
            order: order.clone(),
            id,
            deadline,
            rx,
        })
    }
    pub fn finish(&self, order: &OrderContext, source: u64, signal: Signal, success: bool) -> bool {
        if !order.is_live() {
            return false;
        }
        let mut r = self.0.lock();
        let matching = r
            .items
            .iter()
            .filter_map(|(&id, item)| {
                (item.source == source
                    && item.order.same_order(order)
                    && item.signal == signal
                    && Instant::now() < item.deadline)
                    .then_some(id)
            })
            .collect::<Vec<_>>();
        let mut sent = false;
        for id in matching {
            if let Some(item) = r.items.remove(&id) {
                sent |= item.tx.send(success).is_ok()
            }
        }
        sent
    }
}
impl Drop for Subscription {
    fn drop(&mut self) {
        self.hub.0.lock().items.remove(&self.id);
    }
}
impl Subscription {
    pub async fn receive(mut self) -> WaitResult {
        let result = tokio::select! {biased;
            _=self.order.revoked()=>WaitResult::Stopped,
            _=tokio::time::sleep_until(self.deadline)=>WaitResult::Timeout,
            r=&mut self.rx=>match r{
                Ok(true)=>WaitResult::Ready,
                Ok(false)=>WaitResult::Failed,
                Err(_)=>WaitResult::Stopped
            }
        };
        if !self.order.is_live() {
            WaitResult::Stopped
        } else if Instant::now() >= self.deadline {
            WaitResult::Timeout
        } else {
            result
        }
    }
}
