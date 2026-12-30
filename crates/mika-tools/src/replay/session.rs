//! A visual run keeps inputs and live element handles only in native memory.
//! A token allows just the decision on the current card. The GUI rotates it
//! after each call and holds cancellation separately from the provider.
use super::*;
use mika_core::storage::Db;
use mika_core::{
    control::InputLease,
    demo::same_source,
    flow::{Library, Version},
    work_order::{LocalRequest, VisualOrder},
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub trait Runtime {
    fn observe(&self, expected: &WindowSource, step: DemoStep) -> Result<WindowSource, Error>;
    fn send(&mut self, op: Operation) -> Result<Reply, Error>;
    fn db(&self) -> &Db;
    fn book(&self) -> Library<'_> {
        Library::new(self.db())
    }
    fn copy_allowed(&self) -> bool;
    fn pick(
        &self,
        owner: &OrderContext,
        mode: copy::Mode,
        hint: Option<&str>,
    ) -> Result<(PathBuf, PathBuf), copy::Error>;
}
#[derive(Deserialize, Debug, Clone, Copy)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Decision {
    Next,
    Retry,
    Resume,
    Verify,
    Choose { number: usize, remember: bool },
    Replace,
    ManualDone,
    PrepareCopy,
    VerifyCopy,
    Publish,
    DiscardCopy,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Ready,
    Missing,
    Choose,
    Occupied,
    Manual,
    Review,
    Uncertain,
    Paused,
    Done,
}
#[derive(Serialize)]
pub struct Choice {
    pub number: usize,
    pub region: [i32; 4],
    pub remember: bool,
}
#[derive(Serialize)]
pub struct View {
    pub phase: Phase,
    pub version: Version,
    pub step: Option<String>,
    pub total: usize,
    pub verified: usize,
    pub manual: usize,
    pub choices: Vec<Choice>,
    pub checking: bool,
    pub can_copy: bool,
    pub verify_only: bool,
    pub copy: Option<copy::Summary>,
    pub saved: Option<copy::Summary>,
    pub copy_error: Option<copy::Error>,
}
pub struct Run {
    version: Version,
    task: VisualOrder,
    windows: BTreeMap<String, WindowSource>,
    steps: Vec<Step>,
    cursor: usize,
    manual: usize,
    phase: Phase,
    scan: Option<Box<Scan>>,
    occupied: Option<(Box<Picked>, bool)>,
    paused_manual: bool,
    verify_only: bool,
    checking: bool,
    lease: Option<InputLease>,
    pending: Option<Box<copy::CopyPlan>>,
    saved: Option<copy::Summary>,
    copy_error: Option<copy::Error>,
}
impl Run {
    pub fn launch(
        env: &impl Runtime,
        version: Version,
        permit: LocalRequest,
        mut windows: BTreeMap<String, WindowSource>,
        inputs: BTreeMap<String, String>,
    ) -> Result<Self, Error> {
        let book = env.book();
        if !book.current(version).unwrap_or(false) {
            return Err(Error::Stale);
        }
        let flow = book.read(version).map_err(|_| Error::Stale)?;
        let plan = Plan::new(&flow)?;
        if plan.windows().iter().ne(windows.keys()) {
            return Err(Error::Window);
        }
        let mut unique = std::collections::HashSet::new();
        if !windows.values().all(|w| unique.insert(w.id.handle)) {
            return Err(Error::Window);
        }
        let steps = plan.bind(inputs)?;
        let task = permit
            .visual(&flow.name, flow.no_search)
            .ok_or(Error::Stopped)?;
        let owner = task.current().ok_or(Error::Stopped)?;
        for step in &steps {
            let window = windows.get_mut(step.window()).ok_or(Error::Window)?;
            let fresh = env.observe(window, step.expected())?;
            if !same_source(window, &fresh)
                || !owner.orders.allow_source(owner.stamp, fresh.clone())
            {
                return Err(Error::Window);
            }
            *window = fresh;
        }
        Ok(Self {
            version,
            task,
            windows,
            steps,
            cursor: 0,
            manual: 0,
            phase: Phase::Ready,
            scan: None,
            occupied: None,
            paused_manual: false,
            verify_only: false,
            checking: false,
            lease: None,
            pending: None,
            saved: None,
            copy_error: None,
        })
    }
    pub fn owner(&self) -> Option<OrderContext> {
        self.task.current()
    }
    pub fn view(&self) -> View {
        let mut choices = Vec::new();
        if let Some(scan) = self.scan.as_deref() {
            if let Match::Choose(keys) = scan.found() {
                for (index, &key) in keys.iter().enumerate() {
                    if let (Ok(pick), Some(region)) = (scan.choose(key), scan.region(key)) {
                        choices.push(Choice {
                            number: index + 1,
                            region,
                            remember: pick.selection().can_remember() && !self.checking,
                        });
                    }
                }
            }
        }
        View {
            phase: self.phase,
            version: self.version,
            step: self.steps.get(self.cursor).map(|s| s.id.clone()),
            total: self.steps.len(),
            verified: self.cursor - self.manual,
            manual: self.manual,
            choices,
            checking: self.checking,
            can_copy: self.can_copy(),
            verify_only: self.verify_only,
            copy: self.pending.as_ref().map(|p| p.summary()),
            saved: self.saved.clone(),
            copy_error: self.copy_error,
        }
    }
    fn current(&self, env: &impl Runtime) -> Result<(), Error> {
        if !env.book().current(self.version).unwrap_or(false) {
            return Err(Error::Stale);
        }
        Ok(())
    }
    fn source(
        &mut self,
        env: &impl Runtime,
        owner: &OrderContext,
        step: &Step,
    ) -> Result<WindowSource, Error> {
        self.current(env)?;
        let source = self.windows.get_mut(step.window()).ok_or(Error::Window)?;
        let fresh = env.observe(source, step.expected())?;
        if !same_source(source, &fresh) {
            return Err(Error::Window);
        }
        if fresh != *source {
            if !owner.orders.allow_source(owner.stamp, fresh.clone()) {
                return Err(Error::Stopped);
            }
            *source = fresh.clone();
        }
        check_scope(owner, &fresh, step.expected.target == Target::Search)?;
        Ok(fresh)
    }
    fn resume(&mut self, env: &impl Runtime) -> Result<(), Error> {
        let target = self.task.paused().ok_or(Error::Stopped)?;
        let (id, window) = self
            .windows
            .iter_mut()
            .find(|(_, w)| w.id == target)
            .ok_or(Error::Window)?;
        let step = self
            .steps
            .iter()
            .find(|s| s.window() == id)
            .ok_or(Error::Input)?;
        let fresh = env.observe(window, step.expected())?;
        if !same_source(window, &fresh) || !self.task.resume(fresh.clone()) {
            return Err(Error::Window);
        }
        *window = fresh;
        Ok(())
    }
    fn can_copy(&self) -> bool {
        self.steps.get(self.cursor).is_some_and(|step| {
            step.expected().action == Action::Press
                && matches!(
                    step.expected().target,
                    Target::Save | Target::SaveCopy | Target::Export
                )
        })
    }
    fn copy(
        &mut self,
        env: &impl Runtime,
        owner: &OrderContext,
        decision: Decision,
    ) -> Result<Phase, copy::Error> {
        if !env.copy_allowed() || !owner.is_live() {
            return Err(copy::Error::Stopped);
        }
        let step = self.steps.get(self.cursor).ok_or(copy::Error::Stale)?;
        let saved = match decision {
            Decision::PrepareCopy | Decision::VerifyCopy => {
                let mode = if matches!(decision, Decision::VerifyCopy) {
                    copy::Mode::Verify
                } else {
                    copy::Mode::Create
                };
                let hint = self.steps[..self.cursor]
                    .iter()
                    .rev()
                    .find_map(|s| match &s.intent {
                        Intent::Text(t)
                            if s.expected().target == Target::FileName
                                && s.window() == step.window() =>
                        {
                            Some(t.as_str())
                        }
                        _ => None,
                    });
                let (source, dest) = env.pick(owner, mode, hint)?;
                if !env.copy_allowed() || !owner.is_live() {
                    return Err(copy::Error::Stopped);
                }
                match copy::review(env.db(), owner, self.version, step.id(), source, dest, mode)? {
                    copy::Review::Ready(p) => {
                        self.pending = Some(p);
                        return Ok(Phase::Review);
                    }
                    copy::Review::Verified(info) => info,
                }
            }
            Decision::Publish => {
                let p = self.pending.take().ok_or(copy::Error::Stale)?;
                let _watch = owner
                    .orders
                    .watch_intervention(owner.stamp, self.windows[step.window()].id)
                    .map_err(|_| copy::Error::Stopped)?;
                p.publish(env.db(), || env.copy_allowed() && owner.is_live())?
            }
            Decision::DiscardCopy => {
                self.pending = None;
                return Ok(Phase::Manual);
            }
            _ => return Err(copy::Error::Stale),
        };
        self.saved = Some(saved);
        Ok(self.next(false))
    }
    fn next(&mut self, manual: bool) -> Phase {
        self.cursor += 1;
        self.copy_error = None;
        self.verify_only = false;
        self.paused_manual = false;
        self.manual += usize::from(manual);
        self.checking = false;
        if self.cursor == self.steps.len() {
            Phase::Done
        } else {
            Phase::Ready
        }
    }
    fn attempt(
        &mut self,
        env: &mut impl Runtime,
        owner: &OrderContext,
        decision: Decision,
    ) -> Result<Phase, Error> {
        let step = self.steps.get(self.cursor).ok_or(Error::Stale)?.clone();
        let source = self.source(env, owner, &step)?;
        let (pick, remember) = match (self.phase, decision) {
            (Phase::Choose, Decision::Choose { number, remember }) => {
                let scan = self.scan.take().ok_or(Error::Stale)?;
                let Match::Choose(keys) = scan.found() else {
                    return Err(Error::Choice);
                };
                let id = number
                    .checked_sub(1)
                    .and_then(|i| keys.get(i))
                    .ok_or(Error::Choice)?;
                let pick = scan.choose(*id)?;
                if remember && (self.checking || !pick.selection().can_remember()) {
                    return Err(Error::Consent);
                }
                (pick, remember)
            }
            (Phase::Occupied, Decision::Replace) => {
                let (picked, remember) = self.occupied.take().ok_or(Error::Stale)?;
                (*picked, remember)
            }
            (Phase::Ready, Decision::Next)
            | (Phase::Missing, Decision::Retry)
            | (Phase::Uncertain, Decision::Verify)
            | (Phase::Paused, Decision::Resume) => {
                let op = step.inspect(owner, &source)?;
                let Reply::Found(scan) = env.send(op)? else {
                    return Err(Error::Incomplete);
                };
                match scan.found() {
                    Match::Missing => return Ok(Phase::Missing),
                    Match::Choose(_) => {
                        self.scan = Some(scan);
                        return Ok(Phase::Choose);
                    }
                    Match::Exact(id) => (scan.choose(*id)?, false),
                }
            }
            _ => return Err(Error::Choice),
        };
        self.source(env, owner, &step)?;
        let op = if self.checking {
            pick.verify()
        } else {
            pick.apply()
        };
        let writing = op.writes();
        let was_checking = self.checking;
        self.checking |= writing;
        let reply = match env.send(op) {
            Ok(Reply::Rescan) => {
                self.checking = was_checking;
                return Ok(Phase::Missing);
            }
            Ok(reply) => reply,
            Err(_) if self.checking => return Ok(Phase::Uncertain),
            Err(e) => return Err(e),
        };
        if matches!(reply, Reply::Occupied(_) | Reply::Manual) {
            self.checking = false;
        }
        self.source(env, owner, &step)?;
        if remember && matches!(reply, Reply::Applied | Reply::Already | Reply::Manual) {
            self.version = pick.selection().remember(&env.book(), self.version, true)?;
        }
        Ok(match reply {
            Reply::Applied | Reply::Already => self.next(false),
            Reply::Uncertain => Phase::Uncertain,
            Reply::Occupied(p) => {
                self.occupied = Some((p, remember));
                Phase::Occupied
            }
            Reply::Manual => Phase::Manual,
            Reply::Found(_) | Reply::Rescan => return Err(Error::Input),
        })
    }
    pub fn advance(&mut self, env: &mut impl Runtime, decision: Decision) -> Result<View, Error> {
        self.current(env)?;
        if self.phase == Phase::Done {
            return Err(Error::Stale);
        }
        self.lease.take();
        if self.phase == Phase::Manual && matches!(decision, Decision::ManualDone) {
            self.task.current().ok_or(Error::Stopped)?;
            self.phase = self.next(true);
            return Ok(self.view());
        }
        if matches!(
            decision,
            Decision::PrepareCopy
                | Decision::VerifyCopy
                | Decision::Publish
                | Decision::DiscardCopy
        ) {
            if !self.can_copy()
                || self.verify_only && matches!(decision, Decision::PrepareCopy)
                || !matches!(
                    (self.phase, decision),
                    (Phase::Manual, Decision::PrepareCopy | Decision::VerifyCopy)
                        | (Phase::Review, Decision::Publish | Decision::DiscardCopy)
                )
            {
                return Err(Error::Choice);
            }
            let owner = self.task.current().ok_or(Error::Stopped)?;
            self.copy_error = None;
            match self.copy(env, &owner, decision) {
                Ok(phase) => self.phase = phase,
                Err(e) => {
                    self.pending = None;
                    self.verify_only |= matches!(
                        e,
                        copy::Error::Uncertain | copy::Error::Earlier | copy::Error::Gone
                    );
                    self.copy_error = Some(e);
                    if self.task.paused().is_some() {
                        self.paused_manual = true;
                        self.phase = Phase::Paused;
                        return Ok(self.view());
                    }
                    self.phase = Phase::Manual;
                }
            }
            self.current(env)?;
            if !owner.is_live() {
                return Err(Error::Stopped);
            }
            return Ok(self.view());
        }
        if self.phase == Phase::Paused && matches!(decision, Decision::Resume) {
            self.resume(env)?;
            if std::mem::take(&mut self.paused_manual) {
                self.phase = Phase::Manual;
                return Ok(self.view());
            }
        }
        self.copy_error = None;
        let attempt = (|| {
            let order = self.task.current().ok_or(Error::Stopped)?;
            let step = self.steps.get(self.cursor).ok_or(Error::Input)?;
            let target = self.windows.get(step.window()).ok_or(Error::Window)?.id;
            self.lease = Some(
                order
                    .orders
                    .watch_intervention(order.stamp, target)
                    .map_err(|_| Error::Window)?,
            );
            order.during_blocking(|| self.attempt(env, &order, decision))
        })();
        if self.task.paused().is_some() && self.cursor < self.steps.len() {
            self.phase = Phase::Paused;
            self.scan = None;
            self.occupied = None;
        } else {
            self.phase = attempt?;
            if self.task.current().is_none() {
                return Err(Error::Stopped);
            }
        }
        if self.phase != Phase::Ready {
            self.lease.take();
        }
        Ok(self.view())
    }
    pub fn finish(self) {
        self.task.finish(self.phase == Phase::Done)
    }
}
