//! A local utterance must start and finish with the same visible draft.
//! A late visibility event cannot reactivate an older voice capture.
use super::*;
use parking_lot::Mutex;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

pub fn says_send(raw: &str) -> bool {
    let line = raw.trim().trim_end_matches(['.', '!']).to_lowercase();
    let line = line
        .strip_prefix("мика, ")
        .or_else(|| line.strip_prefix("мика "))
        .or_else(|| line.strip_prefix("mika, "))
        .or_else(|| line.strip_prefix("mika "))
        .unwrap_or(&line);
    matches!(
        line.split_whitespace().collect::<Vec<_>>().as_slice(),
        ["отправь", "этот", "черновик"] | ["send", "this", "draft"]
    )
}

#[derive(Clone, Default)]
pub struct Preview(Arc<Mutex<Visibility>>);
#[derive(Default)]
struct Visibility {
    sequence: u64,
    epoch: u64,
    ticket: Option<u64>,
    seen: Option<Instant>,
}
impl Visibility {
    fn current(&self) -> Option<u64> {
        self.seen
            .filter(|t| t.elapsed() <= Duration::from_millis(2500))
            .and(self.ticket)
    }
}
impl Preview {
    pub fn pulse(&self, sequence: u64, ticket: Option<u64>) {
        let mut v = self.0.lock();
        if sequence <= v.sequence {
            return;
        }
        if v.current() != ticket || ticket.is_none() {
            v.epoch = serial()
        }
        v.sequence = sequence;
        v.ticket = ticket;
        v.seen = Some(Instant::now());
    }
    pub fn capture(&self) -> Option<VoiceLease> {
        let v = self.0.lock();
        Some(VoiceLease {
            visible: self.clone(),
            epoch: v.epoch,
            ticket: v.current()?,
            cancel: CancellationToken::new(),
        })
    }
}
pub struct VoiceLease {
    visible: Preview,
    epoch: u64,
    ticket: u64,
    cancel: CancellationToken,
}
impl VoiceLease {
    pub fn cancellation(&self) -> CancellationToken {
        self.cancel.clone()
    }
    pub fn ticket(&self) -> u64 {
        self.ticket
    }
    pub(super) fn active(&self) -> bool {
        let v = self.visible.0.lock();
        !self.cancel.is_cancelled() && v.current() == Some(self.ticket) && v.epoch == self.epoch
    }
}
impl Overview {
    pub fn voice_reply(&mut self, lease: VoiceLease) -> Result<Reply> {
        if !lease.active() {
            return Err(Error::Changed);
        }
        let mut reply = self.take_reply(lease.ticket)?;
        reply.lease = Some(lease);
        Ok(reply)
    }
}
