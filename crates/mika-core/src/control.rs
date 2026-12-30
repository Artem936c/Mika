//! Computer control belongs to a particular revision of a request. A focus
//! permission may live for the request, the actual input lease for one step.

use std::sync::atomic::Ordering;

use tokio_util::sync::CancellationToken;

use crate::work_order::{current, Phase, Stamp, State, TaskId, WindowId, WorkOrders};

/// There is only one owner of revisions and grants, also used by the planner.
pub type Control = WorkOrders;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionKind {
    Window(WindowId),
    Shared(WindowId),
    Search(WindowId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Admission {
    Allowed,
    Ended,
    Paused,
    Stale,
    Scope,
    Focus,
    Method,
}

pub struct InputLease {
    control: Control,
    stamp: Stamp,
}

impl Drop for InputLease {
    fn drop(&mut self) {
        let mut state = self.control.state.lock();
        if let Some(e) = state.entries.iter_mut().find(|e| e.stamp() == self.stamp) {
            e.shared = None;
            e.monitoring = None;
            self.control.sharing.store(false, Ordering::Release);
        }
    }
}

impl WorkOrders {
    pub async fn settle_input(&self, stamp: Stamp) -> Result<(), Admission> {
        let Some(c) = &self.confirmations else {
            return Ok(());
        };
        let delay = c.input_delay();
        if delay.is_zero() {
            return Ok(());
        }
        let revision = self
            .state
            .lock()
            .entries
            .iter()
            .find(|e| e.accepts(stamp))
            .ok_or(Admission::Stale)?
            .revision
            .clone();
        tokio::select! {
            biased;
            _ = revision.cancelled() => Err(Admission::Stale),
            _ = tokio::time::sleep(delay) => Ok(()),
        }
    }

    pub fn admit(&self, id: TaskId, epoch: u64, action: ActionKind) -> Admission {
        let state = self.state.lock();
        let Some(e) = state.entries.iter().find(|e| e.view.task_id == id) else {
            return Admission::Ended;
        };
        let target = match action {
            ActionKind::Window(w) | ActionKind::Shared(w) | ActionKind::Search(w) => w,
        };
        if e.token.is_cancelled() {
            return Admission::Ended;
        }
        if e.view.phase == Phase::Paused {
            return Admission::Paused;
        }
        if e.view.epoch != epoch {
            return Admission::Stale;
        }
        if !crate::gate::permits_window(target) || !e.scope.windows.contains(&target) {
            return Admission::Scope;
        }
        if matches!(action, ActionKind::Search(_)) && e.goal.no_search {
            return Admission::Method;
        }
        if matches!(action, ActionKind::Shared(_))
            && (!e.scope.permits_focus(e.stamp(), target) || e.shared != Some(target))
        {
            return Admission::Focus;
        }
        Admission::Allowed
    }

    pub fn share(&self, stamp: Stamp, target: WindowId) -> Result<InputLease, Admission> {
        self.lease(stamp, target, true)
    }

    /// A sequence of non-activating moves yields to the user just like
    /// foreground input. Monitoring confers no input or focus capability.
    pub fn watch_intervention(
        &self,
        stamp: Stamp,
        target: WindowId,
    ) -> Result<InputLease, Admission> {
        self.lease(stamp, target, false)
    }
    fn lease(
        &self,
        stamp: Stamp,
        target: WindowId,
        take_focus: bool,
    ) -> Result<InputLease, Admission> {
        let mut state = self.state.lock();
        if state
            .entries
            .iter()
            .any(|e| e.shared.is_some() || e.monitoring.is_some())
        {
            return Err(Admission::Focus);
        }
        let e = state
            .entries
            .iter_mut()
            .find(|e| e.accepts(stamp))
            .ok_or(Admission::Stale)?;
        if !crate::gate::permits_window(target) || !e.scope.windows.contains(&target) {
            return Err(Admission::Scope);
        }
        if take_focus {
            if !e.scope.permits_focus(stamp, target) {
                return Err(Admission::Focus);
            }
            e.shared = Some(target);
        } else {
            e.monitoring = Some(target);
        }
        self.sharing.store(true, Ordering::Release);
        Ok(InputLease {
            control: self.clone(),
            stamp,
        })
    }

    /// A launched application did not have a window at assessment time.
    /// Starting it does not give authority over the first window to appear.
    pub async fn request_window(
        &self,
        stamp: Stamp,
        source: crate::work_order::WindowSource,
    ) -> Result<(), Admission> {
        use crate::confirm::{Answer, DecidedBy, CONFIRM_TIMEOUT};
        use crate::tools::{Assessment, Permission, RiskLevel};
        if !crate::gate::permits_source(&source) {
            return Err(Admission::Stale);
        }
        let (revision, unattended) = {
            let state = self.state.lock();
            let e = state
                .entries
                .iter()
                .find(|e| e.accepts(stamp))
                .ok_or(Admission::Stale)?;
            if e.scope.sources.contains(&source) {
                return Ok(());
            }
            (e.revision.clone(), e.goal.unattended)
        };
        let ask = Assessment::new(
            RiskLevel::Medium,
            "Разрешить работу в открывшемся окне?",
            format!("{} · {}", source.title, source.process),
            "Только до конца поручения. Для мыши и клавиатуры спрошу отдельно.",
        )
        .temporary(Permission::Window);
        let confirms = self.confirmations.as_ref().ok_or(Admission::Scope)?;
        if unattended || !confirms.automatic() {
            let (answer, by) = tokio::select! {
                biased;
                _=revision.cancelled()=>return Err(Admission::Stale),
                result=confirms.ask("desktop_window",&ask,CONFIRM_TIMEOUT)=>result,
            };
            if answer != Answer::Once
                || !matches!(by, DecidedBy::Button | DecidedBy::Voice | DecidedBy::Chat)
            {
                return Err(Admission::Scope);
            }
        }
        if revision.is_cancelled() {
            return Err(Admission::Stale);
        }
        if self
            .probe()
            .is_some_and(|probe| probe(source.id.handle).as_ref() != Some(&source))
            || !self.allow_source(stamp, source)
        {
            return Err(Admission::Stale);
        }
        Ok(())
    }

    /// Remember a refusal as well as a grant, so the planner cannot repeatedly
    /// ask the same question. A later order starts with neither decision.
    pub async fn request_focus(
        &self,
        stamp: Stamp,
        target: WindowId,
        reason: &str,
    ) -> Result<(), Admission> {
        use crate::confirm::{Answer, CONFIRM_TIMEOUT};
        use crate::tools::{Assessment, RiskLevel};

        let (source, revision, unattended) = {
            let mut state = self.state.lock();
            let e = state
                .entries
                .iter_mut()
                .find(|e| e.accepts(stamp))
                .ok_or(Admission::Stale)?;
            let source = e
                .scope
                .sources
                .iter()
                .find(|s| s.id == target)
                .cloned()
                .ok_or(Admission::Scope)?;
            if !crate::gate::permits_source(&source) {
                return Err(Admission::Scope);
            }
            if e.scope.permits_focus(stamp, target) {
                return Ok(());
            }
            if e.scope.focus_asked {
                return Err(Admission::Focus);
            }
            e.scope.focus_asked = true;
            (source, e.revision.clone(), e.goal.unattended)
        };
        let confirms = self.confirmations.as_ref().ok_or(Admission::Focus)?;
        let ask = Assessment::new(
            RiskLevel::Medium,
            "Разрешить мышь, клавиатуру и переключение окон?",
            format!("{} · {}", source.title, source.process),
            format!("{reason} Твой ввод — пауза. Дважды Esc — остановить."),
        )
        .temporary(crate::tools::Permission::Focus)
        .with_spoken("Разрешить управление до конца поручения");
        if unattended || !confirms.automatic() {
            let (answer, _) = tokio::select! {
                biased;
                _ = revision.cancelled() => return Err(Admission::Stale),
                result = confirms.ask("desktop_focus", &ask, CONFIRM_TIMEOUT) => result,
            };
            if answer != Answer::Once {
                return Err(Admission::Focus);
            }
        }
        if revision.is_cancelled() {
            return Err(Admission::Stale);
        }
        if self.source(stamp, target.handle) != Some(source) || !self.allow_focus(stamp) {
            return Err(Admission::Stale);
        }
        Ok(())
    }

    /// The process and birth time saved at the start of the currently borrowed step.
    pub fn input_target(&self, stamp: Stamp) -> Result<Option<WindowId>, Admission> {
        let state = self.state.lock();
        let Some(e) = state.entries.iter().find(|e| e.accepts(stamp)) else {
            return Err(Admission::Stale);
        };
        Ok(e.shared)
    }

    /// Inactive mouse motion never acquires a lock, stores text, or sends IPC.
    pub fn human_input(&self) -> usize {
        if !self.sharing.load(Ordering::Acquire) {
            return 0;
        }
        self.pause_control(None)
    }

    pub fn pause_order(&self, stamp: Stamp) -> bool {
        self.pause_control(Some(stamp)) == 1
    }

    fn pause_control(&self, manual: Option<Stamp>) -> usize {
        let mut state = self.state.lock();
        let State { entries, seq, .. } = &mut *state;
        let mut count = 0;
        for entry in entries {
            if let Some(stamp) = manual {
                if !entry.accepts(stamp) {
                    continue;
                }
            } else if entry.shared.is_none() && entry.monitoring.is_none() {
                continue;
            }
            let Some(target) = entry
                .shared
                .or(entry.monitoring)
                .or_else(|| entry.scope.windows.last().copied())
                // Pausing a watch revokes the field. It cannot be resumed as an input task.
                .or_else(|| entry.scope.field.take().map(|s| s.id))
            else {
                continue;
            };
            if entry.shared.take().is_some() || entry.monitoring.take().is_some() {
                self.sharing.store(false, Ordering::Release);
            }
            entry.paused_for = Some(target);
            entry.scope.inbox.clear();
            entry.scope.documents.clear();
            entry.view.phase = Phase::Paused;
            entry.view.epoch += 1;
            entry.revision.cancel();
            self.publish(entry, seq);
            count += 1;
        }
        count
    }

    pub fn paused_target(&self, stamp: Stamp) -> Option<WindowId> {
        self.state
            .lock()
            .entries
            .iter()
            .find(|e| {
                e.stamp() == stamp && e.view.phase == Phase::Paused && !e.token.is_cancelled()
            })
            .and_then(|entry| entry.paused_for)
    }

    /// `fresh` comes from the local window probe, never the model or the UI.
    /// The planner starts a new revision and the old input lease stays invalid.
    pub(crate) fn resume_source(
        &self,
        stamp: Stamp,
        fresh: crate::work_order::WindowSource,
    ) -> bool {
        self.resume_if(stamp, fresh.id, Some(&fresh), false)
    }

    /// Only an explicit visual run can reacquire a moved display after
    /// a fresh OS probe. All general-purpose grants stay exact.
    pub(crate) fn resume_visual(
        &self,
        stamp: Stamp,
        fresh: crate::work_order::WindowSource,
    ) -> bool {
        self.resume_if(stamp, fresh.id, Some(&fresh), true)
    }

    #[cfg(test)]
    fn resume_checked(&self, stamp: Stamp, fresh: WindowId) -> bool {
        self.resume_if(stamp, fresh, None, false)
    }

    fn resume_if(
        &self,
        stamp: Stamp,
        fresh: WindowId,
        source: Option<&crate::work_order::WindowSource>,
        moved: bool,
    ) -> bool {
        let mut state = self.state.lock();
        let State { entries, seq, .. } = &mut *state;
        let Some(e) = entries.iter_mut().find(|e| e.stamp() == stamp) else {
            return false;
        };
        if e.view.phase != Phase::Paused
            || e.token.is_cancelled()
            || e.paused_for != Some(fresh)
            || !e.scope.windows.contains(&fresh)
        {
            return false;
        }
        let bound = e.scope.sources.iter_mut().find(|s| s.id == fresh);
        if moved {
            let (Some(bound), Some(source)) = (bound, source) else {
                return false;
            };
            if !crate::demo::same_source(bound, source)
                || source.display[2] <= 0
                || source.display[3] <= 0
            {
                return false;
            }
            bound.display = source.display;
        } else if bound.as_deref() != source {
            return false;
        }
        e.revision = e.token.child_token();
        e.paused_for = None;
        e.view.epoch += 1;
        e.view.phase = Phase::Checking;
        self.publish(e, seq);
        true
    }
}

/// Cancellation of a partial batch may only send the missing releases, in
/// reverse press order. Never release a modifier merely because it is down.
pub struct Held<K>(Vec<K>);
impl<K> Default for Held<K> {
    fn default() -> Self {
        Self(Vec::new())
    }
}
impl<K: Eq> Held<K> {
    pub fn down(&mut self, key: K) {
        if !self.0.contains(&key) {
            self.0.push(key);
        }
    }
    pub fn up(&mut self, key: &K) {
        self.0.retain(|held| held != key);
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn release(&mut self, mut up: impl FnMut(K)) {
        while let Some(key) = self.0.pop() {
            up(key);
        }
    }
}

/// Replace only the *planner's* copy of the stamp. Workers dispatched before
/// the pause retain their old snapshot even if they finish after a resume.
pub(crate) async fn wait_for_replan(cancel: &CancellationToken) -> bool {
    let Some(mut order) = current() else {
        return false;
    };
    let mut events = order.orders.bus.subscribe();
    loop {
        let next = {
            let state = order.orders.state.lock();
            let Some(e) = state
                .entries
                .iter()
                .find(|e| e.view.task_id == order.stamp.task_id)
            else {
                return false;
            };
            if e.token.is_cancelled() || cancel.is_cancelled() {
                return false;
            }
            if e.view.phase == Phase::Paused {
                None
            } else {
                Some(e.stamp())
            }
        };
        if let Some(stamp) = next {
            if stamp == order.stamp {
                return false;
            }
            order.stamp = stamp;
            return crate::work_order::replace_planner(order);
        }
        tokio::select! {
            _ = cancel.cancelled() => return false,
            _ = events.recv() => {}
        }
    }
}

pub(crate) fn revision_token(parent: &CancellationToken) -> CancellationToken {
    let Some(order) = current() else {
        return parent.clone();
    };
    let state = order.orders.state.lock();
    if let Some(e) = state.entries.iter().find(|e| e.accepts(order.stamp)) {
        return e.revision.clone();
    }
    let late = CancellationToken::new();
    late.cancel();
    late
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work_order::{current, Goal, Scope};
    use crate::EventBus;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn window() -> WindowId {
        WindowId {
            handle: 7,
            pid: 101,
            started: 999,
        }
    }

    #[test]
    fn moving_a_layout_yields_to_input_without_borrowing_focus() {
        let c = Control::new(EventBus::new(64));
        let id = c.begin(Goal::new("Место"), Scope::default());
        let s = c.stamp(id).unwrap();
        assert!(c.watch_intervention(s, window()).is_err());
        assert!(c.allow_window(s, window()));
        let _watch = c.watch_intervention(s, window()).unwrap();
        assert_eq!(c.input_target(s), Ok(None));
        assert_eq!(
            c.admit(id, s.epoch, ActionKind::Shared(window())),
            Admission::Focus
        );
        assert!(c.share(s, window()).is_err());
        assert_eq!(c.human_input(), 1);
        assert!(!c.can_access(s, window(), false));
        assert_eq!(c.human_input(), 0);
    }
    #[test]
    fn widget_field_only_cannot_grant_input_or_retarget_another_document() {
        use crate::work_order::WindowSource;
        let c = Control::new(EventBus::new(64));
        let id = c.begin(Goal::new("Одно поле"), Scope::default());
        let s = c.stamp(id).unwrap();
        let source = WindowSource {
            id: window(),
            title: "Ролик".into(),
            process: "studio.exe".into(),
            display: [0, 0, 1920, 1080],
        };
        let mut moved = source.clone();
        moved.display = [-1440, 100, 1440, 990];
        assert!(c.watch_field(s, source.clone()));
        assert!(c.is_field_source(s, &source));
        assert_eq!(c.active()[0].windows, 1);
        assert!(!c.can_access(s, window(), false));
        assert!(!c.allow_window(s, window()));
        assert!(!c.allow_source(s, source.clone()));
        assert!(!c.allow_focus(s));
        assert!(c.share(s, window()).is_err());
        for kind in [
            ActionKind::Window(window()),
            ActionKind::Search(window()),
            ActionKind::Shared(window()),
        ] {
            assert_eq!(c.admit(id, s.epoch, kind), Admission::Scope);
        }
        let mut other = moved.clone();
        other.title = "Чужой ролик".into();
        assert!(!c.watch_field(s, other.clone()));
        assert!(!c.move_field(s, &source, &other));
        assert!(c.move_field(s, &source, &moved));
        assert!(c.is_field_source(s, &moved));
        assert!(!c.move_field(s, &source, &moved));
        assert_eq!(c.stop_control(), 1);
        assert!(!c.move_field(s, &moved, &source));
        assert!(!c.watch_field(s, source.clone()));
        assert!(!c.is_field_source(s, &moved));
        let full = ready(&c);
        assert!(!c.watch_field(full, source));
    }

    fn ready(c: &Control) -> Stamp {
        let id = c.begin(Goal::new("Листай без поиска"), Scope::default());
        let stamp = c.stamp(id).unwrap();
        assert!(c.allow_window(stamp, window()));
        assert!(c.allow_focus(stamp));
        stamp
    }

    #[tokio::test]
    async fn automatic_input_still_checks_target_pauses_on_input_and_expires_on_stop() {
        use crate::confirm::{ConfirmationMode, Confirmations};
        use crate::work_order::{OrderContext, WindowSource};
        let bus = EventBus::new(64);
        let confirms = Confirmations::new(bus.clone(), crate::StateHandle::new(bus.clone()));
        confirms.set_mode(ConfirmationMode::AllowAll);
        let orders = Control::new(bus).with_confirmations(confirms.clone());
        let id = orders.begin(Goal::new("test"), Scope::default());
        let stamp = orders.stamp(id).unwrap();
        let ctx = OrderContext {
            stamp,
            orders: orders.clone(),
        };
        let source = WindowSource {
            id: window(),
            title: "Test".into(),
            process: "example.exe".into(),
            display: [0, 0, 480, 360],
        };
        ctx.during(async {
            assert_eq!(
                orders.request_focus(stamp, window(), "test").await,
                Err(Admission::Scope)
            );
            orders.request_window(stamp, source.clone()).await.unwrap();
            orders.request_focus(stamp, window(), "test").await.unwrap();
            assert!(confirms.pending().is_none());
            let _lease = orders.share(stamp, window()).unwrap();
            assert_eq!(orders.human_input(), 1);
            assert!(orders.share(stamp, window()).is_err());
            assert!(orders.request_window(stamp, source).await.is_err());
        })
        .await;
        orders.stop_all();
        assert!(orders.active().is_empty());
    }

    #[tokio::test]
    async fn late_plan_cannot_resume_stopped_input() {
        let c = Control::new(EventBus::new(64));
        let stamp = ready(&c);
        let _lease = c.share(stamp, window()).unwrap();
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let check = c.clone();
        let pending = tokio::spawn(async move {
            rx.await.unwrap();
            check.admit(stamp.task_id, stamp.epoch, ActionKind::Shared(window()))
        });
        assert_eq!(c.stop_control(), 1);
        tx.send(()).unwrap();
        assert_eq!(pending.await.unwrap(), Admission::Ended);
        assert!(!c.resume_checked(stamp, window()));
        assert!(c.active().is_empty());
        assert!(c
            .history()
            .last()
            .is_some_and(|s| s.phase == Phase::Stopped && !s.focus));
    }

    #[test]
    fn a_real_input_pauses_only_the_borrowed_pointer_and_requires_a_new_check() {
        let c = Control::new(EventBus::new(64));
        let stamp = ready(&c);
        let other = ready(&c);
        assert_eq!(c.human_input(), 0); // permission alone does not borrow the pointer
        let lease = c.share(stamp, window()).unwrap();
        assert!(c.share(other, window()).is_err());
        assert_eq!(c.human_input(), 1);
        assert_eq!(c.human_input(), 0);
        let paused = c.stamp(stamp.task_id).unwrap();
        assert!(paused.epoch > stamp.epoch);
        assert_eq!(
            c.admit(paused.task_id, paused.epoch, ActionKind::Window(window())),
            Admission::Paused
        );
        assert_eq!(
            c.admit(other.task_id, other.epoch, ActionKind::Window(window())),
            Admission::Allowed
        );
        assert_eq!(c.paused_target(paused), Some(window()));
        assert!(!c.resume_checked(
            paused,
            WindowId {
                started: 1000,
                ..window()
            }
        ));
        assert!(c.resume_checked(paused, window()));
        let fresh = c.stamp(stamp.task_id).unwrap();
        assert!(fresh.epoch > paused.epoch);
        assert_eq!(
            c.admit(stamp.task_id, stamp.epoch, ActionKind::Window(window())),
            Admission::Stale
        );
        let next = c.share(fresh, window()).unwrap();
        drop(lease);
        assert_eq!(
            c.admit(fresh.task_id, fresh.epoch, ActionKind::Shared(window())),
            Admission::Allowed
        );
        drop(next);
        assert_eq!(
            c.admit(fresh.task_id, fresh.epoch, ActionKind::Shared(window())),
            Admission::Focus
        );
    }

    #[tokio::test]
    async fn resume_replaces_only_the_planner_stamp_and_cannot_revive_old_workers() {
        let c = Control::new(EventBus::new(64));
        let parent = CancellationToken::new();
        let turn = c.start_turn("Открой Telegram", &c.queue(&parent));
        turn.during(async {
            let worker = current().unwrap();
            let revision = revision_token(&parent);
            c.allow_window(worker.stamp, window());
            c.allow_focus(worker.stamp);
            let _lease = c.share(worker.stamp, window()).unwrap();
            assert_eq!(c.human_input(), 1);
            assert!(revision.is_cancelled());
            assert!(!parent.is_cancelled());
            let paused = c.stamp(worker.stamp.task_id).unwrap();
            let (yes, changed) = tokio::join!(
                async {
                    tokio::task::yield_now().await;
                    c.resume_checked(paused, window())
                },
                wait_for_replan(&parent)
            );
            assert!(yes && changed);
            assert!(!worker.claim_control());
            assert!(current().unwrap().claim_control());
            assert!(!revision_token(&parent).is_cancelled());
        })
        .await;
        turn.finish(true);
        assert!(c.active().is_empty());
        assert_eq!(c.history().last().unwrap().phase, Phase::Completed);
    }

    #[test]
    fn a_pause_interrupts_a_batch_and_releases_only_our_unmatched_keys() {
        let c = Control::new(EventBus::new(64));
        let stamp = ready(&c);
        let _lease = c.share(stamp, window()).unwrap();
        let count = AtomicUsize::new(0);
        let mut pressed = Held::default();
        let mut released = Vec::new();
        for vk in [17u16, 16, 70, 80] {
            if c.admit(stamp.task_id, stamp.epoch, ActionKind::Shared(window()))
                != Admission::Allowed
            {
                break;
            }
            pressed.down(vk);
            count.fetch_add(1, Ordering::Relaxed);
            if vk == 16 {
                c.stop_control();
            }
        }
        pressed.release(|vk| released.push(vk));
        pressed.release(|vk| released.push(vk));
        assert_eq!(released, [16, 17]);
        assert_eq!(count.load(Ordering::Relaxed), 2);
        assert!(pressed.is_empty());
    }
}
