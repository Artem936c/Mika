//! Lifetimes of user requests. A model-authored TaskBoard describes a plan,
//! never an authority to run one. Only display snapshots cross the bridge.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::{Event, EventBus};

mod scroll_budget;
pub use scroll_budget::ScrollBudget;
pub mod telegram;

const HISTORY: usize = 32;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct TaskId(pub u64);

/// A reply or input prepared in an old revision cannot be reused after a pause.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Stamp {
    pub task_id: TaskId,
    pub epoch: u64,
}

/// A window handle alone is recycled by the OS. Compare the process birth time too.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct WindowId {
    pub handle: u64,
    pub pid: u32,
    pub started: u64,
}

/// In-memory identity of the document on the selected monitor. Neither the
/// title nor the handle is serialized with assessments or sent to a model.
#[derive(Clone, Eq, PartialEq)]
pub struct WindowSource {
    pub id: WindowId,
    pub title: String,
    pub process: String,
    pub display: [i32; 4],
}

impl std::fmt::Debug for WindowSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WindowSource")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug)]
pub struct Goal {
    pub title: String,
    pub no_search: bool,
    pub background_only: bool,
    pub(crate) unattended: bool,
    pub chat_target: Option<String>,
    scroll_only: bool,
    pub(crate) coach: Option<crate::coaching::Request>,
    target: Option<crate::target_grid::Request>,
    word_wrap: Option<crate::word_wrap::Request>,
    voice_note: Option<crate::dispatch_once::Intent>,
    chat_walk: Option<ScrollBudget>,
}

impl Goal {
    pub fn new(shown: &str) -> Self {
        let text = shown
            .to_lowercase()
            .split(|ch: char| !ch.is_alphanumeric())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let no_search = Self::forbids_search(&text);
        let chat_target = if no_search {
            crate::quick::telegram_target(shown)
        } else {
            None
        };
        let scroll_only = no_search
            && (chat_target.is_some() || text.contains("телеграм") || text.contains("telegram"));
        Self {
            title: shown.trim().chars().take(96).collect(),
            unattended: false,
            background_only: [
                "только в фоне",
                "только в фоновом режиме",
                "не забирай мышь",
                "не трогай мышь",
                "без захвата",
                "не меняй фокус",
                "background only",
            ]
            .iter()
            .any(|p| text.contains(p)),
            no_search,
            chat_target,
            scroll_only,
            coach: None,
            target: None,
            word_wrap: None,
            voice_note: None,
            chat_walk: None,
        }
    }

    /// The local router binds this intent. A planner has no way to
    /// construct it by supplying tool arguments.
    pub fn for_notepad(shown: &str, intent: crate::word_wrap::Intent) -> Self {
        let mut goal = Self::new(shown);
        goal.word_wrap = Some(crate::word_wrap::Request {
            intent,
            previous: None,
        });
        goal
    }

    pub(crate) fn for_coach(
        shown: &str,
        intent: crate::coaching::Intent,
        revision: u64,
        source: crate::coaching::PreferenceSource,
    ) -> Self {
        let mut goal = Self::new(shown);
        goal.coach = Some(crate::coaching::Request {
            intent,
            revision,
            source,
        });
        goal
    }

    pub(crate) fn for_target(
        shown: &str,
        intent: crate::target_grid::Intent,
        revision: u64,
    ) -> Self {
        let mut goal = Self::new(shown);
        goal.target = Some(crate::target_grid::Request::new(shown, intent, revision));
        goal
    }
    #[cfg(feature = "testing")]
    pub fn test_target(shown: &str, revision: u64) -> Self {
        Self::for_target(
            shown,
            crate::target_grid::parse(shown, &[]).unwrap(),
            revision,
        )
    }
    pub fn target_request(&self) -> Option<&crate::target_grid::Request> {
        self.target.as_ref()
    }

    pub(crate) fn local_telegram(shown: &str) -> Self {
        let mut goal = Self::new(shown);
        goal.voice_note = crate::dispatch_once::Intent::parse(shown);
        goal
    }
    #[cfg(feature = "testing")]
    pub fn test_telegram(shown: &str) -> Self {
        Self::local_telegram(shown)
    }
    pub fn chat_walk(&self) -> Option<&ScrollBudget> {
        self.chat_walk.as_ref()
    }

    pub fn voice_note(&self) -> Option<&crate::dispatch_once::Intent> {
        self.voice_note.as_ref()
    }

    pub fn word_wrap(&self) -> Option<&crate::word_wrap::Request> {
        self.word_wrap.as_ref()
    }

    pub(crate) fn forbids_search(text: &str) -> bool {
        [
            "без поиска",
            "без использования поиска",
            "не ищи через поиск",
            "не используй поиск",
            "не используя поиск",
            "не пользуйся поиском",
            "without search",
            "do not search",
        ]
        .iter()
        .any(|s| text.contains(s))
    }

    /// Even a fabricated call from a provider, nested skill or retry must
    /// respect the owner's explicit method. Navigation is the only desktop
    /// capability needed by a scroll-only Telegram request.
    pub fn permits_tool(&self, name: &str) -> bool {
        if self.coach.is_some() || name == "mic_coach" {
            return self.coach.is_some() && name == "mic_coach";
        }
        if self.target.is_some() || name == "target_grid" {
            return self.target.is_some() && name == "target_grid";
        }
        if self.word_wrap.is_some() {
            return name == "notepad_wrap";
        }
        if name == "notepad_wrap" {
            return false;
        }
        !self.scroll_only
            || matches!(name, "task_plan" | "task_update")
            || (name == "telegram_scroll" && self.chat_target.is_some())
    }
}

/// Ephemeral grants. Deliberately neither serializable nor model-supplied.
#[derive(Default)]
pub struct Scope {
    pub(crate) windows: Vec<WindowId>,
    pub(crate) sources: Vec<WindowSource>,
    // A watch never populates windows. Normal actions and focus require that list.
    pub(crate) field: Option<WindowSource>,
    pub(crate) demo: Vec<WindowSource>,
    pub(crate) focus: bool,
    wrap_verified: Option<WindowId>,
    wrap_attempted: bool,
    lab_escape: Option<Arc<AtomicBool>>,
    pub(crate) focus_asked: bool,
    pub(crate) inbox: Vec<crate::widget_access::Grant>,
    pub(crate) documents: Vec<crate::document_scope::DocumentScope>,
}

impl Scope {
    pub(crate) fn permits_focus(&self, stamp: Stamp, target: WindowId) -> bool {
        self.focus
            || (!self.focus_asked
                && self
                    .sources
                    .iter()
                    .any(|source| source.id == target && crate::gate::permits_input(stamp, source)))
    }

    pub(crate) fn lab(escaped: Arc<AtomicBool>) -> Self {
        Self {
            lab_escape: Some(escaped),
            ..Self::default()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Thinking,
    Waiting,
    Doing,
    Checking,
    Verified,
    Paused,
    Completed,
    Failed,
    Stopped,
}

#[derive(Clone, Copy, Debug)]
pub enum Outcome {
    Completed,
    Failed,
    Stopped,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderView {
    pub task_id: TaskId,
    pub epoch: u64,
    pub seq: u64,
    pub step_id: u64,
    pub title: String,
    pub phase: Phase,
    pub windows: usize,
    pub focus: bool,
}

/// Captured before the request waits for the conversation lock. Esc invalidates
/// its ability to start desktop work, without cancelling ordinary conversation.
pub(crate) struct Queued {
    pub lesson_revision: u64,
    pub target_revision: u64,
    pub parent: CancellationToken,
    pub control_stop: CancellationToken,
    control_generation: u64,
}

pub(crate) struct Entry {
    pub shared: Option<WindowId>,
    pub monitoring: Option<WindowId>,
    pub paused_for: Option<WindowId>,
    pub revision: CancellationToken,
    controls: bool,
    control_generation: u64,
    pub view: OrderView,
    pub goal: Goal,
    pub scope: Scope,
    pub token: CancellationToken,
}
impl Entry {
    pub(crate) fn stamp(&self) -> Stamp {
        Stamp {
            task_id: self.view.task_id,
            epoch: self.view.epoch,
        }
    }
    pub(crate) fn accepts(&self, stamp: Stamp) -> bool {
        self.stamp() == stamp && self.view.phase != Phase::Paused && !self.token.is_cancelled()
    }
}

#[derive(Default)]
pub(crate) struct State {
    control_disabled: bool,
    control_generation: u64,
    control_stop: CancellationToken,
    next: u64,
    pub seq: u64,
    pub entries: Vec<Entry>,
    pub history: VecDeque<OrderView>,
    pub(crate) wrap_hint: Option<crate::word_wrap::Hint>,
}

#[derive(Clone)]
pub struct WorkOrders {
    pub demo_activity: crate::demo::Activity,
    pub lesson: crate::coaching::Lesson,
    pub targets: crate::target_grid::GuideBook,
    window_probe: Arc<Mutex<Option<crate::session::WindowProbe>>>,
    pub(crate) state: Arc<Mutex<State>>,
    pub(crate) bus: EventBus,
    pub(crate) sharing: Arc<AtomicBool>,
    pub(crate) confirmations: Option<Arc<crate::confirm::Confirmations>>,
}

impl WorkOrders {
    pub fn new(bus: EventBus) -> Self {
        Self {
            state: Default::default(),
            demo_activity: Default::default(),
            lesson: Default::default(),
            targets: Default::default(),
            sharing: Default::default(),
            window_probe: Default::default(),
            confirmations: None,
            bus,
        }
    }

    pub(crate) fn set_probe(&self, probe: crate::session::WindowProbe) {
        *self.window_probe.lock() = Some(probe)
    }
    pub(crate) fn probe(&self) -> Option<crate::session::WindowProbe> {
        self.window_probe.lock().clone()
    }

    pub fn with_confirmations(mut self, confirmations: Arc<crate::confirm::Confirmations>) -> Self {
        self.confirmations = Some(confirmations);
        self
    }

    pub fn simplified(&self) -> bool {
        self.confirmations.as_ref().is_some_and(|c| c.simplified())
    }

    pub(crate) fn may_offer_focus(&self, stamp: Stamp) -> bool {
        self.state.lock().entries.iter().any(|e| {
            e.accepts(stamp) && !e.goal.background_only && (e.scope.focus || !e.scope.focus_asked)
        })
    }

    pub fn begin(&self, goal: Goal, scope: Scope) -> TaskId {
        let stamp = self.insert(goal, scope, CancellationToken::new(), None);
        self.update(stamp, |_| true);
        stamp.task_id
    }

    fn insert(
        &self,
        mut goal: Goal,
        scope: Scope,
        token: CancellationToken,
        generation: Option<u64>,
    ) -> Stamp {
        let mut state = self.state.lock();
        if goal.coach.is_none() {
            self.lesson.clear();
        }
        let hint = state.wrap_hint.take();
        if let Some(request) = goal.word_wrap.as_mut().filter(|r| r.intent.continuation) {
            request.previous = hint.filter(|h| h.recent()).map(|h| h.source);
        }
        state.next += 1;
        let task_id = TaskId(state.next);
        let view = OrderView {
            task_id,
            epoch: 1,
            seq: 0,
            step_id: 0,
            title: goal.title.clone(),
            phase: Phase::Thinking,
            windows: 0,
            focus: false,
        };
        let entry = Entry {
            controls: !scope.windows.is_empty(),
            shared: None,
            monitoring: None,
            paused_for: None,
            revision: token.child_token(),
            control_generation: generation.unwrap_or(state.control_generation),
            view,
            goal,
            scope,
            token,
        };
        let stamp = entry.stamp();
        state.entries.push(entry);
        stamp
    }

    /// Publish under the same short lock as the state change, preserving order.
    pub(crate) fn publish(&self, entry: &mut Entry, seq: &mut u64) {
        *seq += 1;
        entry.view.seq = *seq;
        entry.view.windows = entry.scope.windows.len()
            + entry.scope.demo.len()
            + usize::from(entry.scope.field.is_some());
        entry.view.focus = entry.scope.focus;
        self.bus.publish(Event::OrderUpdated {
            order: entry.view.clone(),
        });
    }

    /// Correlate the list with live events even when the last task ended.
    pub fn active_snapshot(&self) -> (u64, Vec<OrderView>) {
        let state = self.state.lock();
        (
            state.seq,
            state
                .entries
                .iter()
                .filter(|e| e.view.seq > 0)
                .map(|e| e.view.clone())
                .collect(),
        )
    }

    pub fn active(&self) -> Vec<OrderView> {
        self.state
            .lock()
            .entries
            .iter()
            .map(|e| e.view.clone())
            .collect()
    }
    pub fn history(&self) -> Vec<OrderView> {
        self.state.lock().history.iter().cloned().collect()
    }
    pub fn stamp(&self, id: TaskId) -> Option<Stamp> {
        self.state
            .lock()
            .entries
            .iter()
            .find(|e| e.view.task_id == id)
            .map(Entry::stamp)
    }
    pub fn can_access(&self, stamp: Stamp, window: WindowId, focus: bool) -> bool {
        self.state.lock().entries.iter().any(|e| {
            e.accepts(stamp) && e.scope.windows.contains(&window) && (!focus || e.scope.focus)
        })
    }

    pub(crate) fn update(&self, stamp: Stamp, f: impl FnOnce(&mut Entry) -> bool) -> bool {
        let mut state = self.state.lock();
        let State { entries, seq, .. } = &mut *state;
        let Some(entry) = entries.iter_mut().find(|e| e.accepts(stamp)) else {
            return false;
        };
        if !f(entry) {
            return false;
        }
        self.publish(entry, seq);
        true
    }

    /// Must be called before assessment, since it can already inspect a window.
    pub fn claim_control(&self, stamp: Stamp) -> bool {
        let mut state = self.state.lock();
        let Some(idx) = state.entries.iter().position(|e| e.accepts(stamp)) else {
            return false;
        };
        if state.control_disabled
            || state.entries[idx].control_generation != state.control_generation
        {
            self.retire(&mut state, idx, Outcome::Stopped);
            return false;
        }
        state.entries[idx].controls = true;
        true
    }

    /// No model, settings I/O, or GUI round trip on this path.
    pub fn stop_control(&self) -> usize {
        self.revoke_control(false, false)
    }

    /// Keep the physical gesture distinguishable from a button or shutdown.
    pub(crate) fn escape_control(&self) {
        self.revoke_control(false, true);
    }

    /// Fail closed if the desktop loses its physical stop listener.
    pub fn disable_control(&self) {
        self.revoke_control(true, false);
    }

    /// The display can keep a pointing frame briefly after a successful
    /// "show" turn. A new turn or an emergency stop removes its referent.
    pub fn notepad_guide(&self, task: TaskId) -> Option<WindowId> {
        let state = self.state.lock();
        if state.next != task.0 || state.control_disabled {
            return None;
        }
        if let Some(entry) = state.entries.iter().find(|e| e.view.task_id == task) {
            if !entry.accepts(entry.stamp())
                || !entry
                    .goal
                    .word_wrap()
                    .is_some_and(|r| r.intent.action == crate::word_wrap::Action::Show)
            {
                return None;
            }
            return entry.scope.wrap_verified;
        }
        state
            .wrap_hint
            .as_ref()
            .filter(|h| {
                h.task == task && h.shown && h.when.elapsed() < std::time::Duration::from_secs(6)
            })
            .map(|h| h.source.id)
    }

    /// Stay quiet while a local request for the on-call profile is pending,
    /// including the question about saving it.
    pub fn requesting_quiet(&self) -> bool {
        self.state.lock().entries.iter().any(|e| {
            e.goal
                .coach
                .is_some_and(|r| r.intent == crate::coaching::Intent::Quiet(true))
        })
    }

    pub fn control_available(&self) -> bool {
        !self.state.lock().control_disabled
    }

    fn revoke_control(&self, disable: bool, escape: bool) -> usize {
        let mut state = self.state.lock();
        state.control_disabled |= disable;
        state.control_generation += 1;
        std::mem::take(&mut state.control_stop).cancel();
        self.targets.stop();
        self.lesson.clear();
        state.wrap_hint = None;
        let mut count = 0;
        for idx in (0..state.entries.len()).rev() {
            if state.entries[idx].controls {
                if escape {
                    if let Some(mark) = state.entries[idx].scope.lab_escape.as_ref() {
                        mark.store(true, Ordering::Release);
                    }
                }
                self.retire(&mut state, idx, Outcome::Stopped);
                count += 1;
            }
        }
        count
    }

    pub fn allow_window(&self, stamp: Stamp, window: WindowId) -> bool {
        if window.handle == 0
            || window.pid == 0
            || window.started == 0
            || !self.claim_control(stamp)
        {
            return false;
        }
        self.update(stamp, |e| {
            if !e.scope.demo.is_empty() || e.scope.field.is_some() {
                return false;
            }
            if !e.scope.windows.contains(&window) {
                e.scope.windows.push(window);
            }
            true
        })
    }
    /// A new process reusing the HWND and a newly titled document both
    /// require a new decision. No title match may silently replace a grant.
    pub fn allow_source(&self, stamp: Stamp, source: WindowSource) -> bool {
        let id = source.id;
        if id.handle == 0
            || id.pid == 0
            || id.started == 0
            || source.title.is_empty()
            || source.display[2] <= 0
            || source.display[3] <= 0
            || !self.claim_control(stamp)
        {
            return false;
        }
        self.update(stamp, |e| {
            if !e.scope.demo.is_empty()
                || e.scope.field.is_some()
                || e.shared.is_some_and(|w| w.handle == id.handle && w != id)
            {
                return false;
            }
            e.scope.windows.retain(|w| w.handle != id.handle);
            e.scope.windows.push(id);
            e.scope.sources.retain(|s| s.id.handle != id.handle);
            e.scope.sources.push(source);
            true
        })
    }

    /// Single-window observer. Deliberately separate from automation grants.
    pub fn watch_field(&self, stamp: Stamp, source: WindowSource) -> bool {
        let id = source.id;
        if id.handle == 0
            || id.pid == 0
            || id.started == 0
            || source.title.trim().is_empty()
            || source.process.trim().is_empty()
            || source.display[2] <= 0
            || source.display[3] <= 0
            || !crate::gate::permits_window(id)
            || !self.claim_control(stamp)
        {
            return false;
        }
        self.update(stamp, |e| {
            if !e.scope.demo.is_empty()
                || e.scope.field.is_some()
                || !e.scope.windows.is_empty()
                || !e.scope.sources.is_empty()
                || e.shared.is_some()
                || e.scope.focus
            {
                return false;
            }
            e.scope.field = Some(source);
            true
        })
    }

    pub fn field_source(&self, stamp: Stamp) -> Option<WindowSource> {
        self.state
            .lock()
            .entries
            .iter()
            .find(|e| e.accepts(stamp))?
            .scope
            .field
            .as_ref()
            .filter(|s| crate::gate::permits_window(s.id))
            .cloned()
    }

    pub fn is_field_source(&self, stamp: Stamp, expected: &WindowSource) -> bool {
        crate::gate::permits_window(expected.id)
            && self
                .state
                .lock()
                .entries
                .iter()
                .any(|e| e.accepts(stamp) && e.scope.field.as_ref() == Some(expected))
    }

    /// Compare and swap only the monitor coordinates, never the identity or document.
    pub fn move_field(&self, stamp: Stamp, from: &WindowSource, to: &WindowSource) -> bool {
        if from.id != to.id
            || from.title != to.title
            || from.process != to.process
            || !crate::gate::permits_window(from.id)
            || to.display[2] <= 0
            || to.display[3] <= 0
        {
            return false;
        }
        self.update(stamp, |e| {
            if e.scope.field.as_ref() != Some(from) {
                return false;
            }
            e.scope.field = Some(to.clone());
            true
        })
    }

    pub fn source(&self, stamp: Stamp, handle: u64) -> Option<WindowSource> {
        let state = self.state.lock();
        let scope = &state.entries.iter().find(|e| e.accepts(stamp))?.scope;
        scope
            .sources
            .iter()
            .find(|s| s.id.handle == handle && crate::gate::permits_source(s))
            .cloned()
    }

    pub fn allow_focus(&self, stamp: Stamp) -> bool {
        self.update(stamp, |e| {
            if e.scope.windows.is_empty() {
                return false;
            }
            e.scope.focus = true;
            true
        })
    }

    pub(crate) fn retire(&self, state: &mut State, idx: usize, outcome: Outcome) {
        let mut entry = state.entries.remove(idx);
        if entry.shared.is_some() || entry.monitoring.is_some() {
            self.sharing.store(false, Ordering::Release);
        }
        entry.view.epoch += 1;
        entry.view.phase = match outcome {
            Outcome::Completed => Phase::Completed,
            Outcome::Failed => Phase::Failed,
            Outcome::Stopped => Phase::Stopped,
        };
        if entry.view.task_id.0 == state.next
            && matches!(outcome, Outcome::Completed)
            && entry.control_generation == state.control_generation
            && !entry.token.is_cancelled()
        {
            if let Some(id) = entry.scope.wrap_verified {
                state.wrap_hint = entry
                    .scope
                    .sources
                    .iter()
                    .find(|s| s.id == id)
                    .cloned()
                    .map(|source| crate::word_wrap::Hint {
                        task: entry.view.task_id,
                        shown: entry
                            .goal
                            .word_wrap()
                            .is_some_and(|req| req.intent.action == crate::word_wrap::Action::Show),
                        source,
                        when: std::time::Instant::now(),
                    });
            }
        }
        entry.scope = Scope::default();
        entry.token.cancel();
        self.publish(&mut entry, &mut state.seq);
        if state.history.len() == HISTORY {
            state.history.pop_front();
        }
        state.history.push_back(entry.view);
    }

    pub fn finish(&self, stamp: Stamp, outcome: Outcome) -> bool {
        let mut state = self.state.lock();
        let Some(idx) = state.entries.iter().position(|e| e.stamp() == stamp) else {
            return false;
        };
        self.retire(&mut state, idx, outcome);
        true
    }

    /// Only the owner of this turn may close it across a revision boundary.
    fn finish_turn(&self, id: TaskId, outcome: Outcome) {
        let mut state = self.state.lock();
        if let Some(idx) = state.entries.iter().position(|e| e.view.task_id == id) {
            self.retire(&mut state, idx, outcome);
        }
    }

    /// A physical pointer move toward Stop can itself pause the task.
    /// Permit that single transition but never a stale card after Resume.
    pub fn cancel_from_card(&self, stamp: Stamp) -> bool {
        let mut state = self.state.lock();
        let Some(idx) = state.entries.iter().position(|e| {
            let now = e.stamp();
            now == stamp
                || (now.task_id == stamp.task_id
                    && e.view.phase == Phase::Paused
                    && e.paused_for.is_some()
                    && stamp.epoch.checked_add(1) == Some(now.epoch))
        }) else {
            return false;
        };
        self.retire(&mut state, idx, Outcome::Stopped);
        true
    }

    /// Moving the pointer to the stop button may already have advanced the epoch.
    /// The id is never reused, so cancel precisely that order across revisions.
    pub fn cancel_order(&self, id: TaskId) -> bool {
        let mut state = self.state.lock();
        let Some(idx) = state.entries.iter().position(|e| e.view.task_id == id) else {
            return false;
        };
        self.retire(&mut state, idx, Outcome::Stopped);
        true
    }

    pub fn stop_all(&self) {
        self.stop_locked(&mut self.state.lock());
    }

    /// A correction is a new task, but still belongs to the same spoken
    /// utterance. Retire the interrupted task and capture its successor
    /// under one lock. An intervening physical stop must win on either side.
    pub(crate) fn replace_spoken(
        &self,
        recorded: &Queued,
        parent: &CancellationToken,
    ) -> Option<Queued> {
        let mut state = self.state.lock();
        if state.control_generation != recorded.control_generation
            || recorded.parent.is_cancelled()
            || recorded.control_stop.is_cancelled()
        {
            return None;
        }
        self.stop_locked(&mut state);
        Some(self.capture_locked(&state, parent))
    }

    fn stop_locked(&self, state: &mut State) {
        state.wrap_hint = None;
        state.control_generation += 1;
        std::mem::take(&mut state.control_stop).cancel();
        self.targets.stop();
        self.lesson.clear();
        while !state.entries.is_empty() {
            self.retire(state, 0, Outcome::Stopped);
        }
    }

    /// Capture the physical stop generation before a caller waits for
    /// a previous review, a busy device, or another background thread.
    pub fn queue_local(&self) -> LocalRequest {
        LocalRequest {
            orders: self.clone(),
            queued: self.queue(&CancellationToken::new()),
        }
    }

    pub fn local_control<T, E>(
        &self,
        title: &str,
        action: impl Future<Output = Result<T, E>>,
    ) -> impl Future<Output = Option<Result<T, E>>> {
        let request = self.queue_local();
        let title = title.to_owned();
        async move { request.run(&title, action).await }
    }

    pub(crate) fn queue(&self, parent: &CancellationToken) -> Queued {
        self.capture_locked(&self.state.lock(), parent)
    }
    fn capture_locked(&self, state: &State, parent: &CancellationToken) -> Queued {
        Queued {
            lesson_revision: self.lesson.revision(),
            target_revision: self.targets.revision(),
            parent: parent.clone(),
            control_generation: state.control_generation,
            control_stop: state.control_stop.clone(),
        }
    }

    pub(crate) fn start_turn(&self, shown: &str, queued: &Queued) -> Turn {
        self.start_goal(Goal::new(shown), queued)
    }

    pub(crate) fn start_goal(&self, goal: Goal, queued: &Queued) -> Turn {
        let token = queued.parent.child_token();
        let stamp = self.insert(
            goal,
            Scope::default(),
            token.clone(),
            Some(queued.control_generation),
        );
        Turn {
            context: OrderContext {
                orders: self.clone(),
                stamp,
            },
            token,
        }
    }
}

tokio::task_local! { static CURRENT: RefCell<OrderContext>; }

/// Capture once, before awaiting or moving the operation onto another thread.
/// A callback never looks up "whatever task is current now".
#[derive(Clone)]
pub struct OrderContext {
    pub orders: WorkOrders,
    pub stamp: Stamp,
}
pub fn current() -> Option<OrderContext> {
    CURRENT.try_with(|c| c.borrow().clone()).ok()
}

pub(crate) fn replace_planner(next: OrderContext) -> bool {
    CURRENT.try_with(|ctx| *ctx.borrow_mut() = next).is_ok()
}

/// Carries the captured revision onto a blocking UI Automation thread.
pub fn captured<T>(work: impl FnOnce() -> T) -> impl FnOnce() -> T {
    let order = current();
    let pin = crate::gate::CALL_WINDOW.try_with(Clone::clone).ok();
    move || {
        let invoke = move || match order {
            None => work(),
            Some(ctx) => CURRENT.sync_scope(RefCell::new(ctx), work),
        };
        match pin {
            Some(w) => crate::gate::CALL_WINDOW.sync_scope(w, invoke),
            None => invoke(),
        }
    }
}

impl OrderContext {
    pub fn is_live(&self) -> bool {
        self.orders
            .state
            .lock()
            .entries
            .iter()
            .any(|e| e.accepts(self.stamp))
    }
    pub fn same_order(&self, other: &Self) -> bool {
        self.stamp == other.stamp && Arc::ptr_eq(&self.orders.state, &other.orders.state)
    }
    /// Tasks outside the planner (e.g. direct local interactions) also
    /// propagate the revision across awaits, without inheriting a new stamp.
    pub async fn during<T>(&self, work: impl Future<Output = T>) -> T {
        CURRENT.scope(RefCell::new(self.clone()), work).await
    }

    pub fn claim_control(&self) -> bool {
        self.orders.claim_control(self.stamp)
    }

    /// Bind this exact order on an already blocking worker. The previous
    /// context is restored even on an unwinding provider call.
    pub fn during_blocking<T>(&self, work: impl FnOnce() -> T) -> T {
        CURRENT.sync_scope(RefCell::new(self.clone()), work)
    }

    /// A read that waits on a window may never outlive the current plan.
    /// Returning a future instead of exposing the cancellation token keeps
    /// observers from cancelling another operation.
    pub async fn revoked(&self) {
        let revision = self
            .orders
            .state
            .lock()
            .entries
            .iter()
            .find(|e| e.accepts(self.stamp))
            .map(|e| e.revision.clone());
        if let Some(token) = revision {
            token.cancelled().await;
        }
    }

    /// A local-only preview may survive the successful end of an order.
    /// It must still disappear on the next control stop or full stop.
    /// A child token cannot cancel its parent or acquire a new generation.
    pub fn control_lifetime(&self) -> CancellationToken {
        let state = self.orders.state.lock();
        let token = state.control_stop.child_token();
        if !state.entries.iter().any(|e| {
            e.accepts(self.stamp) && e.controls && e.control_generation == state.control_generation
        }) {
            token.cancel();
        }
        token
    }

    /// Consume the single write attempt for this task, even if a pause
    /// or timeout prevents the caller from observing its outcome.
    pub fn begin_notepad_change(&self, window: u64, want: bool) -> bool {
        use crate::word_wrap::Action;
        self.orders.update(self.stamp, |e| {
            if e.scope.wrap_attempted
                || !e
                    .scope
                    .sources
                    .iter()
                    .any(|s| s.id.handle == window && s.process.eq_ignore_ascii_case("notepad.exe"))
                || !e.goal.word_wrap().is_some_and(|r| {
                    matches!(
                        (r.intent.action, want),
                        (Action::Enable, true) | (Action::Disable, false)
                    )
                })
            {
                return false;
            }
            e.scope.wrap_attempted = true;
            true
        })
    }

    pub fn remember_notepad(&self, id: WindowId) -> bool {
        self.orders.update(self.stamp, |entry| {
            if entry.goal.word_wrap.is_none()
                || !entry.scope.sources.iter().any(|source| {
                    source.id == id && source.process.eq_ignore_ascii_case("notepad.exe")
                })
            {
                return false;
            }
            entry.scope.wrap_verified = Some(id);
            true
        })
    }
    pub fn sources(&self) -> Vec<WindowSource> {
        self.orders
            .state
            .lock()
            .entries
            .iter()
            .find(|e| e.accepts(self.stamp))
            .map(|e| e.scope.sources.clone())
            .unwrap_or_default()
    }

    pub fn goal(&self) -> Option<Goal> {
        self.orders
            .state
            .lock()
            .entries
            .iter()
            .find(|e| e.accepts(self.stamp))
            .map(|e| e.goal.clone())
    }

    pub fn progress(&self, phase: Phase) {
        if matches!(
            phase,
            Phase::Completed | Phase::Stopped | Phase::Failed | Phase::Paused
        ) {
            return;
        }
        self.orders.update(self.stamp, |e| {
            if e.view.phase == phase {
                return false;
            }
            e.view.phase = phase;
            true
        });
    }

    pub(crate) fn step(&self) {
        self.orders.update(self.stamp, |e| {
            e.view.step_id += 1;
            e.view.phase = Phase::Doing;
            true
        });
    }
}

/// A one-use local activation. Its revision cannot be refreshed by the caller.
pub struct LocalRequest {
    orders: WorkOrders,
    queued: Queued,
}
/// A multi-step local session can wait for a user's choice between commands.
/// Unlike a one-shot request it may be resumed after physical intervention,
/// but only after re-probing the window bound to the paused task.
pub struct VisualOrder {
    turn: Turn,
    cutoff: CancellationToken,
}
impl VisualOrder {
    pub fn current(&self) -> Option<OrderContext> {
        let o = &self.turn.context;
        (!self.cutoff.is_cancelled() && o.is_live()).then(|| o.clone())
    }
    pub fn paused(&self) -> Option<WindowId> {
        if self.cutoff.is_cancelled() {
            return None;
        }
        let owner = &self.turn.context;
        let stamp = owner.orders.stamp(owner.stamp.task_id)?;
        owner.orders.paused_target(stamp)
    }
    pub fn resume(&mut self, fresh: WindowSource) -> bool {
        if self.paused() != Some(fresh.id) {
            return false;
        }
        let owner = &mut self.turn.context;
        let Some(stamp) = owner.orders.stamp(owner.stamp.task_id) else {
            return false;
        };
        if !owner.orders.resume_visual(stamp, fresh) {
            return false;
        }
        let Some(next) = owner.orders.stamp(stamp.task_id) else {
            return false;
        };
        owner.stamp = next;
        self.current().is_some()
    }
    pub fn finish(self, success: bool) {
        self.turn.finish(success)
    }
}
impl LocalRequest {
    pub fn visual(self, title: &str, no_search: bool) -> Option<VisualOrder> {
        if !self.is_current() {
            return None;
        }
        let mut goal = Goal::new(title);
        goal.no_search |= no_search;
        let turn = self.orders.start_goal(goal, &self.queued);
        if !turn.start_local() || !self.is_current() {
            return None;
        }
        Some(VisualOrder {
            turn,
            cutoff: self.queued.control_stop,
        })
    }

    /// This preview must still belong to the same uninterrupted desktop.
    pub fn is_current(&self) -> bool {
        !self.queued.parent.is_cancelled()
            && !self.queued.control_stop.is_cancelled()
            && self.orders.control_available()
    }
    /// The owning surface can additionally revoke only its own action.
    pub fn cancel_handle(&self) -> CancellationToken {
        self.queued.parent.clone()
    }

    /// A hotkey can start an operation before a chat turn exists. Give it
    /// the same stop fence as planner work, without replaying a partial line.
    pub async fn run<T, E>(
        self,
        title: &str,
        action: impl Future<Output = Result<T, E>>,
    ) -> Option<Result<T, E>> {
        let turn = self.orders.start_turn(title, &self.queued);
        let parent = self.queued.parent;
        if !turn.start_local() {
            return None;
        }
        let result = turn
            .during(async {
                let revision = crate::control::revision_token(&parent);
                let answer = tokio::select! {
                    biased;
                    _ = revision.cancelled() => return None,
                    answer = action => answer,
                };
                (!revision.is_cancelled()).then_some(answer)
            })
            .await?;
        turn.finish(result.is_ok());
        Some(result)
    }
}

pub(crate) struct Turn {
    context: OrderContext,
    token: CancellationToken,
}
impl Turn {
    pub fn claim_control(&self) -> bool {
        self.context.claim_control()
    }
    fn start_local(&self) -> bool {
        if !self.claim_control() {
            return false;
        }
        // A local job may never ask for a window (e.g. a project copy).
        // Make it independently visible and cancellable from the outset.
        self.context.progress(Phase::Doing);
        self.context.is_live()
    }
    pub fn token(&self) -> CancellationToken {
        self.token.clone()
    }
    pub async fn during<T>(&self, work: impl Future<Output = T>) -> T {
        CURRENT
            .scope(RefCell::new(self.context.clone()), work)
            .await
    }
    pub fn finish(self, success: bool) {
        let outcome = if self.token.is_cancelled() {
            Outcome::Stopped
        } else if success {
            Outcome::Completed
        } else {
            Outcome::Failed
        };
        self.context
            .orders
            .finish_turn(self.context.stamp.task_id, outcome);
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        self.context
            .orders
            .finish_turn(self.context.stamp.task_id, Outcome::Stopped);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notepad_wrap_hint_expires_and_does_not_carry_permission() {
        use crate::word_wrap::{Action, Intent};
        let orders = WorkOrders::new(EventBus::new(32));
        let source = WindowSource {
            id: window(),
            process: "notepad.exe".into(),
            title: "File".into(),
            display: [0, 0, 1920, 1080],
        };
        let show = Goal::for_notepad(
            "покажи",
            Intent {
                action: Action::Show,
                continuation: false,
            },
        );
        let enable = Goal::for_notepad(
            "включи",
            Intent {
                action: Action::Enable,
                continuation: true,
            },
        );
        assert!(!Goal::new("включи").permits_tool("notepad_wrap"));
        assert!(!show.permits_tool("ui_click"));
        let run = |goal: Goal| {
            let id = orders.begin(goal, Scope::default());
            OrderContext {
                orders: orders.clone(),
                stamp: orders.stamp(id).unwrap(),
            }
        };
        let shown = || {
            let ctx = run(show.clone());
            assert!(!ctx.remember_notepad(window()));
            assert!(orders.allow_source(ctx.stamp, source.clone()));
            assert!(ctx.remember_notepad(window()));
            assert!(!orders.can_continue_wrap());
            assert!(orders.finish(ctx.stamp, Outcome::Completed));
            assert!(orders.can_continue_wrap());
        };
        shown();
        let task_id = orders.history().last().unwrap().task_id;
        assert_eq!(orders.notepad_guide(task_id), Some(source.id));
        let ctx = run(enable.clone());
        assert_eq!(orders.notepad_guide(task_id), None);
        assert_eq!(
            ctx.goal().unwrap().word_wrap().unwrap().previous.as_ref(),
            Some(&source)
        );
        assert!(!orders.can_access(ctx.stamp, window(), false));
        assert!(orders.finish(ctx.stamp, Outcome::Failed));
        assert!(!orders.can_continue_wrap());
        shown();
        let last = orders.history().last().unwrap().task_id;
        assert_eq!(orders.notepad_guide(last), Some(source.id));
        orders.stop_control();
        assert_eq!(orders.notepad_guide(last), None);
        assert!(!orders.can_continue_wrap());
        shown();
        let other = run(Goal::new("сколько времени"));
        assert!(!orders.can_continue_wrap());
        assert!(orders.finish(other.stamp, Outcome::Completed));
        shown();
        orders.state.lock().wrap_hint.as_mut().unwrap().when -= std::time::Duration::from_secs(121);
        assert!(!orders.can_continue_wrap());
        assert!(run(enable)
            .goal()
            .unwrap()
            .word_wrap()
            .unwrap()
            .previous
            .is_none());
    }

    #[tokio::test]
    async fn queued_local_work_never_restarts_after_escape() {
        let orders = WorkOrders::new(EventBus::new(32));
        let mut ran = false;
        let delayed = orders.local_control("Копия проекта", async {
            ran = true;
            Ok::<(), ()>(())
        });
        assert_eq!(orders.stop_control(), 0);
        assert!(delayed.await.is_none());
        assert!(!ran);
        assert!(orders.active().is_empty());
        assert_eq!(
            orders
                .local_control("Новый запрос", async { Ok::<_, ()>(27) })
                .await,
            Some(Ok(27))
        );
    }

    #[tokio::test]
    async fn escape_revokes_desktop_only_and_fences_delayed_calls() {
        let orders = WorkOrders::new(EventBus::new(32));
        let parent = CancellationToken::new();
        let queued = orders.queue(&parent);
        let chat = orders.start_turn("Сколько времени?", &queued);
        let control = orders.start_turn("Пролистай чаты", &queued);
        let second = orders.start_turn("Другое окно", &queued);
        assert!(control.context.claim_control());
        assert!(orders.allow_window(second.context.stamp, window()));
        assert!(orders.allow_focus(second.context.stamp));
        assert_eq!(orders.stop_control(), 2);
        assert!(!parent.is_cancelled());
        assert!(!chat.token().is_cancelled());
        assert!(control.token().is_cancelled());
        assert!(second.token().is_cancelled());
        assert!(!orders.can_access(second.context.stamp, window(), true));
        assert!(orders
            .history()
            .iter()
            .all(|v| v.windows == 0 && !v.focus && v.phase == Phase::Stopped));
        // An old model reply arriving after Esc cannot *start* desktop work.
        assert!(!chat.context.claim_control());
        assert!(chat.token().is_cancelled());
        let delayed = orders.start_turn("Старая очередь", &queued);
        assert!(!delayed.context.claim_control());
        assert!(!orders.allow_window(delayed.context.stamp, window()));
        let new_turn = orders.start_turn("Новое поручение", &orders.queue(&parent));
        assert!(new_turn.context.claim_control());
        assert!(orders.allow_window(new_turn.context.stamp, window()));
        assert!(!new_turn.token().is_cancelled());
    }

    #[test]
    fn loss_of_the_local_stop_disables_control_but_keeps_chat() {
        let orders = WorkOrders::new(EventBus::new(8));
        let parent = CancellationToken::new();
        let active = orders.start_turn("Листай", &orders.queue(&parent));
        assert!(active.claim_control());
        orders.disable_control();
        assert!(active.token().is_cancelled());
        let chat = orders.start_turn("Привет", &orders.queue(&parent));
        assert!(!chat.token().is_cancelled());
        assert!(!chat.claim_control());
        assert!(!orders.control_available());
    }

    fn window() -> WindowId {
        WindowId {
            handle: 9,
            pid: 1,
            started: 7,
        }
    }

    #[test]
    fn telegram_method_remains_bound_when_a_model_tries_a_different_tool() {
        for ambiguous in [
            "Не открывай Telegram, найди Алексея Новикова без поиска",
            "В Telegram без поиска найди Алексея Новикова или Ивана Иванова",
            "Объясни, как в Telegram найти Алексея Новикова без поиска",
        ] {
            assert!(!Goal::new(ambiguous).permits_tool("telegram_scroll"));
        }
        let goal = Goal::new("Найди в Telegram Алексея Новикова, листай без поиска");
        assert!(goal.permits_tool("telegram_scroll"));
        for tool in [
            "open_url",
            "messenger_send",
            "ui_type",
            "ui_keys",
            "web_search",
            "run_shell",
        ] {
            assert!(!goal.permits_tool(tool), "{tool}");
        }
        assert_eq!(goal.chat_target.as_deref(), Some("Алексея Новикова"));
        assert!(Goal::new("Найди Алексея Новикова в Telegram").permits_tool("messenger_send"));
    }

    #[test]
    fn new_task_has_no_previous_grants() {
        let orders = WorkOrders::new(EventBus::new(20));
        let a = orders.begin(Goal::new("Первый отчёт"), Scope::default());
        let first = orders.stamp(a).unwrap();
        assert!(orders.allow_window(first, window()));
        assert!(orders.allow_focus(first));
        assert!(orders.can_access(first, window(), true));
        assert!(orders.finish(first, Outcome::Completed));
        let b = orders.begin(Goal::new("Второй отчёт"), Scope::default());
        let second = orders.stamp(b).unwrap();
        assert!(!orders.can_access(first, window(), false));
        assert!(!orders.can_access(second, window(), false));
        assert!(!orders.allow_focus(second));
        assert!(!orders.allow_window(first, window()));
        assert!(orders.allow_window(second, window()));
        assert!(!orders.can_access(second, window(), true));
        let history = orders.history();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].task_id, a);
        assert_eq!(history[0].phase, Phase::Completed);
        assert_eq!(history[0].windows, 0);
        assert!(!history[0].focus);
        assert!(history[0].epoch > first.epoch);
        assert_ne!(a, b);
    }

    #[tokio::test]
    async fn cancelled_turn_cannot_write_progress_or_cancel_its_parent() {
        let orders = WorkOrders::new(EventBus::new(20));
        let parent = CancellationToken::new();
        let run = orders.start_turn("Листай без поиска", &orders.queue(&parent));
        let stamp = run.context.stamp;
        let token = run.token();
        let old = run.context.clone();
        assert!(old.goal().unwrap().no_search);
        assert!(current().is_none());
        run.during(async {
            assert_eq!(current().unwrap().stamp, stamp);
            orders.stop_all();
            assert!(token.is_cancelled());
            old.progress(Phase::Verified);
        })
        .await;
        run.finish(true);
        assert!(!parent.is_cancelled());
        assert!(current().is_none());
        assert!(orders.active().is_empty());
        assert_eq!(orders.history()[0].phase, Phase::Stopped);
    }

    #[test]
    fn no_permission_is_serialized_and_dropped_turn_closes() {
        let orders = WorkOrders::new(EventBus::new(20));
        let turn = orders.start_turn("Подготовь ответ", &orders.queue(&CancellationToken::new()));
        let stamp = turn.context.stamp;
        assert!(orders.allow_window(stamp, window()));
        let view = serde_json::to_value(orders.active()).unwrap();
        assert_eq!(view[0]["windows"], 1);
        assert!(view[0].get("handle").is_none());
        assert!(view[0].get("scope").is_none());
        drop(turn);
        assert!(orders.active().is_empty());
        assert_eq!(orders.history()[0].phase, Phase::Stopped);
    }
}
