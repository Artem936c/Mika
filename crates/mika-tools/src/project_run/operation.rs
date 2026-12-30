//! Keep a blocking operation attached to its review through cancellation.
//! The owner can drop the copy only after the worker releases the drain.
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use tokio_util::sync::CancellationToken;

#[derive(Clone)]
pub(crate) struct Active {
    pub ticket: String,
    pub stop: CancellationToken,
    pub drained: CancellationToken,
    pub unknown: Arc<AtomicBool>,
}
impl Active {
    pub(crate) fn new(ticket: &str, close: &CancellationToken) -> Self {
        Self {
            ticket: ticket.into(),
            stop: close.child_token(),
            drained: CancellationToken::new(),
            unknown: Default::default(),
        }
    }
}

pub(crate) struct Drain(pub Active);
impl Drop for Drain {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.unknown.store(true, Ordering::Release);
        }
        self.0.drained.cancel();
    }
}
