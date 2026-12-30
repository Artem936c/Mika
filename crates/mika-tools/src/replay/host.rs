//! One-use local choices. Even a stale UI sharing a webview cannot resume
//! a new session. No lock is held while waiting for a native provider.
use super::{
    session::{Decision, Phase, Run, Runtime, View},
    *,
};
use crate::widget_region::hub::Choice;
use mika_core::{flow::Version, work_order::LocalRequest};
use parking_lot::Mutex;
use serde::Serialize;
use std::time::{Duration, Instant};

const TTL: Duration = Duration::from_secs(120);
#[derive(Serialize)]
pub struct Response {
    pub session: u64,
    pub turn: u64,
    pub choices: Vec<Choice>,
    pub view: Option<View>,
}
#[derive(Default)]
pub struct Host(Mutex<State>);
#[derive(Default)]
struct State {
    issued: u64,
    active: Option<Active>,
}
enum Mode {
    Picker(LocalRequest, BTreeMap<u64, WindowSource>),
    Running(Box<Run>),
}
struct Active {
    session: u64,
    turn: u64,
    touched: Instant,
    version: Version,
    mode: Option<Mode>,
    cancellation: Option<OrderContext>,
}
impl State {
    fn issue(&mut self) -> Result<u64, Error> {
        if self.issued >= 9_007_199_254_740_990 {
            return Err(Error::Stopped);
        }
        self.issued += 1;
        Ok(self.issued)
    }
}
impl Active {
    fn expired(&self) -> bool {
        self.touched.elapsed() >= TTL
            || self
                .cancellation
                .as_ref()
                .is_some_and(|o| o.orders.stamp(o.stamp.task_id).is_none())
            || matches!(&self.mode,Some(Mode::Picker(p,_)) if !p.is_current())
    }
    fn abort(self) {
        if let Some(c) = self.cancellation {
            c.orders.cancel_order(c.stamp.task_id);
        }
    }
}
impl Host {
    pub fn changed(&self, id: u64) {
        let active = self.0.lock().active.take_if(|a| a.version.id == id);
        if let Some(active) = active {
            active.abort()
        }
    }
    pub fn stop(&self) {
        let prior = self.0.lock().active.take();
        if let Some(active) = prior {
            active.abort();
        }
    }
    pub fn close(&self, session: u64) -> bool {
        let mut state = self.0.lock();
        let Some(prior) = state.active.take_if(|a| a.session == session) else {
            return false;
        };
        drop(state);
        prior.abort();
        true
    }
    pub fn valid(&self, session: u64) -> bool {
        let mut state = self.0.lock();
        if !state.active.as_ref().is_some_and(|a| a.session == session) {
            return false;
        }
        if let Some(old) = state.active.take_if(|a| a.expired()) {
            drop(state);
            old.abort();
            return false;
        }
        true
    }
    pub fn version(&self, session: u64) -> Option<Version> {
        self.0
            .lock()
            .active
            .as_ref()
            .filter(|a| a.session == session)
            .map(|a| a.version)
    }
    pub fn open(
        &self,
        version: Version,
        permit: LocalRequest,
        options: Vec<WindowSource>,
    ) -> Result<Response, Error> {
        let mut state = self.0.lock();
        if !permit.is_current() || options.len() > 96 || !version.valid() {
            return Err(Error::Window);
        }
        if let Some(old) = state.active.take_if(|a| a.expired()) {
            old.abort();
        }
        if state.active.is_some() {
            return Err(Error::Choice);
        }
        let session = state.issue()?;
        let mut trusted = BTreeMap::new();
        let mut choices = vec![];
        for item in options {
            let token = state.issue()?;
            choices.push(Choice {
                token,
                title: item.title.clone(),
                process: item.process.clone(),
            });
            trusted.insert(token, item);
        }
        state.active = Some(Active {
            session,
            turn: 1,
            touched: Instant::now(),
            version,
            mode: Some(Mode::Picker(permit, trusted)),
            cancellation: None,
        });
        Ok(Response {
            session,
            turn: 1,
            choices,
            view: None,
        })
    }
    fn take(&self, session: u64, turn: u64) -> Result<(Mode, Version), Error> {
        if !self.valid(session) {
            return Err(Error::Stopped);
        }
        let mut state = self.0.lock();
        let active = state
            .active
            .as_mut()
            .filter(|a| a.session == session && a.turn == turn)
            .ok_or(Error::Stale)?;
        let mode = active.mode.take().ok_or(Error::Stale)?;
        active.turn += 1;
        active.touched = Instant::now();
        Ok((mode, active.version))
    }
    fn next(&self, session: u64, result: Result<Box<Run>, Error>) -> Result<Response, Error> {
        let run = match result {
            Ok(r) => r,
            Err(e) => {
                self.close(session);
                return Err(e);
            }
        };
        let view = run.view();
        let mut state = self.0.lock();
        let a = state
            .active
            .as_mut()
            .filter(|a| a.session == session)
            .ok_or(Error::Stopped)?;
        let turn = a.turn;
        if view.phase == Phase::Done {
            state.active.take();
            drop(state);
            run.finish();
        } else {
            if let Some(c) = run.owner() {
                a.cancellation = Some(c)
            } else if a.cancellation.is_none() || view.phase != Phase::Paused {
                state.active.take();
                return Err(Error::Stopped);
            }
            a.version = view.version;
            a.mode = Some(Mode::Running(run));
            a.touched = Instant::now();
        }
        Ok(Response {
            session,
            turn,
            choices: vec![],
            view: Some(view),
        })
    }
    pub fn begin(
        &self,
        env: &impl Runtime,
        session: u64,
        turn: u64,
        windows: BTreeMap<String, u64>,
        inputs: BTreeMap<String, String>,
    ) -> Result<Response, Error> {
        let (mode, v) = self.take(session, turn)?;
        let result = (|| {
            let Mode::Picker(permit, mut trusted) = mode else {
                return Err(Error::Choice);
            };
            let mut selected = BTreeMap::new();
            for (id, token) in windows {
                selected.insert(id, trusted.remove(&token).ok_or(Error::Window)?);
            }
            Ok(Box::new(Run::launch(env, v, permit, selected, inputs)?))
        })();
        self.next(session, result)
    }
    /// Terminal, read-only route for the owner who already completed a
    /// copy. Never loads input values or dispatches a UIA operation.
    pub fn verify(
        &self,
        env: &impl Runtime,
        session: u64,
        turn: u64,
        step: &str,
    ) -> Result<copy::Summary, copy::Error> {
        let (mode, v) = self.take(session, turn).map_err(|_| copy::Error::Stale)?;
        let result = (|| {
            let Mode::Picker(permit, _) = mode else {
                return Err(copy::Error::Selection);
            };
            if !env.copy_allowed() {
                return Err(copy::Error::Stopped);
            }
            let book = env.book();
            if !book.current(v).unwrap_or(false) {
                return Err(copy::Error::Stale);
            }
            let def = book.read(v).map_err(|_| copy::Error::Stale)?;
            Plan::new(&def).map_err(|_| copy::Error::Unsupported)?;
            let Some(mika_core::flow::Op::Element { step: button, .. }) =
                def.node(step).map(|n| &n.op)
            else {
                return Err(copy::Error::Unsupported);
            };
            if button.action != Action::Press
                || !matches!(
                    button.target,
                    Target::Save | Target::SaveCopy | Target::Export
                )
            {
                return Err(copy::Error::Unsupported);
            }
            let task = permit
                .visual(&def.name, def.no_search)
                .ok_or(copy::Error::Stopped)?;
            let owner = task.current().ok_or(copy::Error::Stopped)?;
            {
                let mut slot = self.0.lock();
                slot.active
                    .as_mut()
                    .filter(|a| a.session == session)
                    .ok_or(copy::Error::Stopped)?
                    .cancellation = Some(owner.clone());
            }
            let (source, destination) = env.pick(&owner, copy::Mode::Verify, None)?;
            if !env.copy_allowed() || !owner.is_live() {
                return Err(copy::Error::Stopped);
            }
            let copy::Review::Verified(info) = copy::review(
                env.db(),
                &owner,
                v,
                step,
                source,
                destination,
                copy::Mode::Verify,
            )?
            else {
                return Err(copy::Error::Selection);
            };
            if !env.copy_allowed() || !owner.is_live() {
                return Err(copy::Error::Stopped);
            }
            task.finish(true);
            Ok(info)
        })();
        self.close(session);
        result
    }
    pub fn advance(
        &self,
        env: &mut impl Runtime,
        session: u64,
        turn: u64,
        decision: Decision,
    ) -> Result<Response, Error> {
        let (mode, _) = self.take(session, turn)?;
        let result = (|| {
            let Mode::Running(mut run) = mode else {
                return Err(Error::Choice);
            };
            run.advance(env, decision)?;
            Ok(run)
        })();
        self.next(session, result)
    }
}
