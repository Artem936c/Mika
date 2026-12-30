//! Each frame requires its own owner gesture in a single active playthrough.
//! A party owns its hints, evidence and picker. No gameplay input or model.
use crate::{
    game_scene::{Choice, Evidence, Observation, Picker, Probe},
    ToolEnv,
};
use mika_core::{
    playthrough::{
        Cue, Depth, Diary, Fault, Guide, Hint, Notes, Origin, PlaythroughKey, Saved, SceneRef,
    },
    storage::Db,
    work_order::{LocalRequest, WorkOrders},
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
#[cfg(test)]
mod tests;
type Result<T> = std::result::Result<T, Fault>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Blocked,
    Notes,
    Screen,
}
pub struct Desk<'a> {
    pub env: &'a ToolEnv,
    pub orders: &'a WorkOrders,
    pub db: &'a Db,
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Menu,
    Places {
        key: PlaythroughKey,
        chapter: u16,
    },
    Start {
        key: PlaythroughKey,
        scene: SceneRef,
    },
    Current,
    Save {
        previous: Option<u64>,
        notes: Notes,
    },
    Forget {
        stamp: u64,
    },
    Windows,
    Look {
        token: u64,
        probe: Probe,
    },
    Verify {
        ticket: u64,
    },
    Practice,
    Clear,
    Hint {
        depth: Depth,
    },
    Confirm {
        once: u64,
    },
    Cancel,
    End,
}
#[derive(Serialize, Default)]
pub struct View {
    pub task: u64,
    pub screen: bool,
    pub keys: Option<Vec<PlaythroughKey>>,
    pub places: Option<Vec<SceneRef>>,
    pub windows: Option<Vec<Choice>>,
    pub saved: Option<Saved>,
    pub seen: Option<Cue>,
    pub evidence: Option<Evidence>,
    pub hint: Option<Hint>,
    pub offer: Option<u64>,
}
#[derive(Default, Clone)]
pub struct Host(Arc<Mutex<Table>>);
#[derive(Default)]
struct Table {
    epoch: u64,
    live: Option<Live>,
}
struct Live {
    id: u64,
    lease: LocalRequest,
    last: Instant,
    key: PlaythroughKey,
    scene: SceneRef,
    guide: Guide,
    choice: Picker,
    revision: u64,
    seen: Option<Cue>,
    observation: Option<Observation>,
    hint: Option<Hint>,
    offer: Option<Instant>,
}
impl Live {
    fn clear(&mut self) {
        self.guide.clear();
        self.choice = Picker::default();
        self.revision += 1;
        self.seen = None;
        self.observation = None;
        self.hint = None;
        self.offer = None;
    }
    fn revoke(&mut self) {
        if !self.key.practice {
            if self.observation.is_some() {
                self.clear()
            } else {
                self.revision += 1;
                self.choice = Picker::default();
            }
        }
    }
    fn check(&mut self, access: Access, env: &ToolEnv) {
        if access != Access::Screen {
            self.revoke()
        }
        if self.observation.as_ref().is_some_and(|o| !o.current(env)) {
            self.clear()
        }
        if self
            .offer
            .is_some_and(|t| t.elapsed() >= Duration::from_secs(45))
        {
            self.offer = None;
        }
    }
    fn observe(&mut self, cue: Cue, origin: Origin) -> Result<()> {
        self.clear();
        self.guide.observe(&self.key, &self.scene, cue, origin)?;
        self.seen = Some(cue);
        Ok(())
    }
    fn snapshot(&self, book: &Diary<'_>, access: Access) -> Result<View> {
        Ok(View {
            task: self.id,
            saved: book.recall_run(&self.key, &self.scene)?,
            seen: self.seen,
            evidence: self.observation.as_ref().map(Observation::evidence),
            hint: self.hint,
            offer: self.offer.and_then(|_| self.guide.offer()),
            screen: access == Access::Screen && !self.key.practice,
            ..Default::default()
        })
    }
    fn apply(
        &mut self,
        book: &Diary<'_>,
        access: Access,
        env: &ToolEnv,
        request: Request,
    ) -> Result<View> {
        let was_observing = self.observation.is_some();
        self.check(access, env);
        match request {
            Request::Current => (),
            Request::Save { previous, notes } => {
                book.save(&self.key, &self.scene, previous, notes)?;
                if self.key.practice && self.seen.is_some() {
                    self.observe(Cue::Reflection, Origin::Practice)?;
                } else {
                    self.clear()
                }
            }
            Request::Forget { stamp } => {
                book.forget(&self.key, &self.scene, stamp)?;
                self.clear();
            }
            Request::Practice if self.key.practice => {
                self.observe(Cue::Reflection, Origin::Practice)?;
            }
            Request::Hint { depth } => {
                if was_observing && self.observation.as_ref().is_none_or(Observation::pending) {
                    return Err(Fault::Unknown);
                }
                self.offer = None;
                match self.guide.hint(book, &self.key, &self.scene, depth) {
                    Ok(h) => self.hint = Some(h),
                    Err(Fault::Confirm) => self.offer = Some(Instant::now()),
                    Err(e) => {
                        self.hint = None;
                        return Err(e);
                    }
                }
            }
            Request::Confirm { once } => {
                self.offer.take().ok_or(Fault::Stale)?;
                self.hint = Some(self.guide.confirm(book, &self.key, &self.scene, once)?);
            }
            Request::Clear => self.clear(),
            Request::Cancel if self.observation.as_ref().is_some_and(Observation::pending) => {
                self.clear()
            }
            Request::Cancel => {
                self.offer = None;
                self.choice = Picker::default();
                self.revision += 1;
            }
            _ => return Err(Fault::Invalid),
        }
        self.snapshot(book, access)
    }
}
impl Table {
    fn close(&mut self) {
        if self.live.take().is_some() {
            self.epoch += 1;
        }
    }
    fn prune(&mut self) {
        if self
            .live
            .as_ref()
            .is_some_and(|s| s.last.elapsed() > Duration::from_secs(120) || !s.lease.is_current())
        {
            self.close()
        }
    }
    fn get(&mut self, task: u64) -> Result<&mut Live> {
        self.prune();
        let active = self
            .live
            .as_mut()
            .filter(|s| s.id == task)
            .ok_or(Fault::Stopped)?;
        active.last = Instant::now();
        Ok(active)
    }
}

impl Host {
    pub fn stop(&self) {
        self.0.lock().close()
    }
    pub fn revoke(&self) {
        if let Some(active) = self.0.lock().live.as_mut() {
            active.revoke()
        }
    }
    pub fn task(&self) -> Option<u64> {
        let mut t = self.0.lock();
        t.prune();
        t.live.as_ref().map(|s| s.id)
    }
    /// Any change of slot invalidates old remarks, even if the game has ended.
    pub fn background(&self) -> Option<u64> {
        let mut t = self.0.lock();
        t.prune();
        t.live.is_none().then_some(t.epoch)
    }
    fn fresh(&self, task: u64, revision: u64) -> bool {
        self.0
            .lock()
            .get(task)
            .is_ok_and(|s| s.revision == revision)
    }
    pub async fn ask(
        &self,
        desk: Desk<'_>,
        task: u64,
        request: Request,
        allowed: impl Fn() -> Access + Send + Sync + 'static,
    ) -> Result<View> {
        let allowed = Arc::new(allowed);
        let effective = || match allowed() {
            Access::Screen
                if !desk
                    .env
                    .shared
                    .screen_enabled
                    .load(std::sync::atomic::Ordering::Acquire) =>
            {
                Access::Notes
            }
            access => access,
        };
        let access = effective();
        if access == Access::Blocked || !desk.orders.control_available() {
            self.stop();
            return Err(Fault::Blocked);
        }
        let book = Diary::new(desk.db);
        let screen = access == Access::Screen;
        let response = match request {
            Request::Menu => Ok(View {
                task: self.task().unwrap_or(0),
                screen,
                keys: Some(book.keys()?),
                ..Default::default()
            }),
            Request::Places { key, chapter } => Ok(View {
                task,
                screen,
                places: Some(book.places(&key, chapter)?),
                ..Default::default()
            }),
            Request::Start { key, scene } => {
                if !key.valid() || !scene.valid() {
                    return Err(Fault::Invalid);
                }
                let lease = desk.orders.queue_local();
                let mut table = self.0.lock();
                table.prune();
                if task != table.live.as_ref().map_or(0, |s| s.id) || !lease.is_current() {
                    return Err(Fault::Stopped);
                }
                table.close();
                table.epoch += 1;
                let mut active = Live {
                    id: table.epoch,
                    lease,
                    last: Instant::now(),
                    key,
                    scene,
                    guide: Guide::default(),
                    choice: Picker::default(),
                    revision: 0,
                    seen: None,
                    observation: None,
                    hint: None,
                    offer: None,
                };
                if task == 0 && active.key.practice {
                    active.observe(Cue::Reflection, Origin::Practice)?;
                }
                let result = active.snapshot(&book, access)?;
                table.live = Some(active);
                Ok(result)
            }
            Request::End => {
                let mut table = self.0.lock();
                table.get(task)?;
                table.close();
                Ok(View::default())
            }
            Request::Windows | Request::Look { .. } | Request::Verify { .. } => {
                let (revision, read) = {
                    let mut table = self.0.lock();
                    let s = table.get(task)?;
                    s.check(access, desk.env);
                    if !screen || s.key.practice {
                        return Err(Fault::Screen);
                    }
                    let read = match request {
                        Request::Look { token, probe } => Some(s.choice.take(token, probe)?),
                        Request::Verify { ticket } => {
                            if !s.observation.as_ref().is_some_and(Observation::pending) {
                                return Err(Fault::Stale);
                            }
                            let candidate = s.observation.take().ok_or(Fault::Stale)?;
                            Some(candidate.recheck(ticket, desk.orders)?)
                        }
                        _ => None,
                    };
                    s.clear();
                    (s.revision, read)
                };
                let (mut windows, mut choices, mut observation) = (None, Picker::default(), None);
                if let Some(shot) = read {
                    let host = self.clone();
                    let check = allowed.clone();
                    observation = Some(
                        shot.look(desk.env, move || {
                            check() == Access::Screen && host.fresh(task, revision)
                        })
                        .await?,
                    );
                } else {
                    windows = Some(choices.list(desk.env, desk.orders));
                }
                if effective() != Access::Screen {
                    return Err(Fault::Screen);
                }
                let mut table = self.0.lock();
                let s = table.get(task)?;
                if s.revision != revision {
                    return Err(Fault::Stopped);
                }
                s.choice = choices;
                if let Some(o) = observation {
                    if !o.current(desk.env) {
                        return Err(Fault::Window);
                    }
                    if !o.pending() {
                        s.observe(o.evidence().cue, Origin::Screen)?;
                    }
                    s.observation = Some(o);
                }
                Ok(View {
                    windows,
                    ..s.snapshot(&book, access)?
                })
            }
            _ => self
                .0
                .lock()
                .get(task)?
                .apply(&book, access, desk.env, request),
        };
        let now = effective();
        if now == Access::Blocked || !desk.orders.control_available() {
            self.stop();
            return Err(Fault::Blocked);
        }
        if screen && now != Access::Screen {
            self.revoke();
            return Err(Fault::Screen);
        }
        response
    }
}
