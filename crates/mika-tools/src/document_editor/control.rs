//! Keep one visual order for the review, possible manual pause and undo.
//! Only the final insertion borrows the intervention monitor. No operation
//! borrows focus, keys or mouse, and no source is acquired by name.
use super::*;
use crate::papers;
use mika_core::{
    demo::same_source,
    work_order::{VisualOrder, WindowSource},
};
use std::path::Path;

pub(crate) struct Live<B> {
    order: VisualOrder,
    source: WindowSource,
    session: Session<B>,
}
type Probe<'a> = dyn Fn() -> Option<WindowSource> + 'a;
type Enabled<'a> = dyn Fn() -> bool + 'a;
impl<B: Bridge> Live<B> {
    pub(crate) fn open(
        order: VisualOrder,
        source: WindowSource,
        probe: &Probe<'_>,
        enabled: &Enabled<'_>,
        open: impl FnOnce() -> Result<B>,
    ) -> Result<Self> {
        if !enabled() {
            return Err(Error::Stopped);
        }
        let owner = order.current().ok_or(Error::Stopped)?;
        if probe().as_ref() != Some(&source) {
            return Err(Error::Unavailable);
        }
        if !owner.orders.allow_source(owner.stamp, source.clone()) {
            return Err(Error::Stopped);
        }
        let bridge = open()?;
        if !enabled() || !owner.is_live() {
            return Err(Error::Stopped);
        }
        let session = Session::open(bridge)?;
        if !enabled() || !owner.is_live() {
            return Err(Error::Stopped);
        }
        if probe().as_ref() != Some(&source) || session.original.window != source.id {
            return Err(Error::Unavailable);
        }
        Ok(Self {
            order,
            source,
            session,
        })
    }
    pub(crate) fn active(&self) -> bool {
        self.order.current().is_some() || self.order.paused() == Some(self.source.id)
    }
    pub(crate) fn view(&self) -> View {
        self.session.view()
    }

    pub(crate) fn step(
        &mut self,
        revision: u64,
        step: Step,
        probe: &Probe<'_>,
        enabled: &Enabled<'_>,
    ) -> Result<View> {
        if !enabled() || !self.active() {
            return Err(Error::Stopped);
        }
        if self.session.view.revision != revision {
            return Err(Error::Stale);
        }
        let resume = matches!(step, Step::Continue | Step::Verify);
        if self.order.paused().is_some() && !resume {
            return Err(Error::Manual);
        }
        if resume || !matches!(step, Step::Insert { .. }) {
            let Some(now) = probe().filter(|w| same_source(&self.source, w)) else {
                return self.detached();
            };
            if self.order.paused().is_some() && !self.order.resume(now.clone()) {
                return Err(Error::Stopped);
            }
            if self.source.display != now.display {
                let owner = self.order.current().ok_or(Error::Stopped)?;
                if !owner.orders.allow_source(owner.stamp, now.clone()) {
                    return Err(Error::Stopped);
                }
                self.source = now;
            }
        }
        let owner = self.order.current().ok_or(Error::Stopped)?;
        let watch = if matches!(step, Step::Insert { .. }) {
            Some(
                owner
                    .orders
                    .watch_intervention(owner.stamp, self.source.id)
                    .map_err(|_| Error::Busy)?,
            )
        } else {
            None
        };
        let guard = || {
            if !enabled() {
                return Err(Error::Stopped);
            }
            let target = probe().ok_or(Error::Unavailable)?;
            if !same_source(&target, &self.source) {
                return Err(Error::Unavailable);
            }
            if self.order.paused() == Some(self.source.id) || target.display != self.source.display
            {
                return Err(Error::Manual);
            }
            if !owner.is_live() || self.order.current().is_none() {
                return Err(Error::Stopped);
            }
            Ok(())
        };
        let result = self.session.step(revision, step, &guard);
        drop(watch);
        if !enabled() || !self.active() {
            return Err(Error::Stopped);
        }
        if let Ok(v) = &result {
            if matches!(v.stage, Stage::Applied | Stage::Undone) {
                if self.order.paused().is_some() {
                    self.session.view.stage = Stage::Unverified;
                    self.session.view.reason = Some(Error::Manual);
                    self.session.inverse = None;
                    return Ok(self.session.view());
                }
                self.session.draft = None;
            }
        }
        match result {
            Err(Error::Unavailable) => self.detached(),
            Err(Error::Manual)
                if self.session.draft.is_some() && self.session.view.stage == Stage::Review =>
            {
                self.session.pause();
                self.session.view.revision += 1;
                Ok(self.session.view())
            }
            other => other,
        }
    }
    fn detached(&mut self) -> Result<View> {
        self.session.detached(Error::Unavailable);
        self.session.view.revision += 1;
        Ok(self.session.view())
    }

    // Check twice, before the picker and again after the user returns.
    pub(crate) fn fragment(&self, revision: u64, which: Fragment) -> Result<&str> {
        if self.order.paused().is_some() {
            return Err(Error::Manual);
        }
        self.order.current().ok_or(Error::Stopped)?;
        self.session.fragment(revision, which)
    }
    pub(crate) fn save(
        &self,
        revision: u64,
        which: Fragment,
        path: &Path,
        enabled: &Enabled<'_>,
    ) -> Result<papers::Saved> {
        if !enabled() {
            return Err(Error::Stopped);
        }
        let text = self.fragment(revision, which)?;
        let active = || enabled() && self.order.current().is_some();
        papers::save::fresh(path, "txt", text.as_bytes(), |actual| {
            if !active() {
                return Err(papers::Error::Stopped);
            }
            if actual != text.as_bytes() {
                return Err(papers::Error::Write);
            }
            Ok(())
        })
        .map_err(|e| match e {
            papers::Error::Stopped => Error::Stopped,
            _ => Error::Destination,
        })
    }
    pub(crate) fn finish(self, success: bool) {
        self.order.finish(success)
    }
}
