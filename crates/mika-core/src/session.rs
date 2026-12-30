//! Entry point for user text: answers an open question or starts a reply.

use std::sync::Arc;
use std::time::Instant;

use parking_lot::Mutex;
use tokio_util::sync::CancellationToken;

use crate::agent::Agent;
use crate::commands::{expand, CommandStore};
use crate::confirm::{
    parse_answer, voice_answer, ConfirmError, Confirmations, DecidedBy, VoiceAnswer,
};
use crate::events::{Event, EventBus};
use crate::llm::{Attachment, ToolCall};
use crate::pause::{
    skipped_line_of, Pause, SkipKind, StopReport, REMARK_PAUSE, REMARK_SLEEP, REMARK_STOP,
};
use crate::quick::{match_quick, QuickAction};
use crate::skills::SkillStore;

/// Said in the chat when something else is typed while a question about an action is open.
pub fn answer_hint() -> String {
    crate::i18n::tr("core.answer_hint")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Submitted {
    Empty,
    Answered,
    Hinted,
    Started,
    /// A question is open that was never shown where the message came from:
    /// nothing was answered and nothing was published. The caller shows the
    /// question there (`Confirmations::pending`) and then calls
    /// `Session::question_shown`; the next message from there answers it.
    Unseen,
    /// The message asked her to sleep (decision 0050): she sleeps now, no
    /// turn started. Her line is in the chat; where the message came from
    /// shows it itself.
    Asleep,
}

/// What the quick layer needs to know (decision 0050), read at each message.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct QuickSetup {
    /// The switch «Быстрые команды». The sleep words work without it.
    pub enabled: bool,
    /// Her names: one at the start of a phrase is cut, «Мика, тише».
    pub names: Vec<String>,
}

/// Gives the quick setup as the settings are now.
pub type QuickSource = Arc<dyn Fn() -> QuickSetup + Send + Sync>;

/// Where the last user message came from. Replies go back the same way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Local,
    Telegram,
    /// Said into the microphone.
    Voice,
}

/// How the user addressed her, as the journal names it.
fn origin_name(origin: Origin) -> &'static str {
    match origin {
        Origin::Local => "window",
        Origin::Telegram => "telegram",
        Origin::Voice => "voice",
    }
}

/// What started a turn, as the journal names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    /// Typed in the window, or sent by an action of the user at this computer.
    Window,
    Telegram,
    Voice,
    /// A scenario by event.
    Scenario,
    /// A scheduled task, a reminder with a task, a summary of the day.
    Task,
}

impl Source {
    fn of(origin: Origin) -> Self {
        match origin {
            Origin::Local => Source::Window,
            Origin::Telegram => Source::Telegram,
            Origin::Voice => Source::Voice,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Source::Window => "window",
            Source::Telegram => "telegram",
            Source::Voice => "voice",
            Source::Scenario => "scenario",
            Source::Task => "task",
        }
    }
}

/// The first record of a turn. The text is the user's: its size is always
/// written, its beginning only while texts are allowed, and never when it
/// reads like the blind zone.
fn started_line(
    number: u64,
    source: &str,
    text: &str,
    expanded: bool,
    waited_ms: u128,
    content: bool,
) -> String {
    let mut line = format!(
        "turn started: turn={number} source={source} chars={} expanded={expanded} waited_ms={waited_ms}",
        text.chars().count()
    );
    if content {
        line.push_str(" text=");
        line.push_str(&crate::journal::guarded_if(true, text));
    }
    line
}

pub(crate) type WindowProbe =
    Arc<dyn Fn(u64) -> Option<crate::work_order::WindowSource> + Send + Sync>;

/// Captured before audio input, not after transcription. A phrase can
/// answer only the question present when recording started.
pub struct VoiceCapture {
    session: Arc<Session>,
    queued: crate::work_order::Queued,
    question: Option<u64>,
}

impl VoiceCapture {
    pub fn guide_at_start(&self) -> Option<u64> {
        (self.question.is_none() && self.is_current()).then_some(self.queued.target_revision)
    }
    pub fn is_current(&self) -> bool {
        !self.queued.parent.is_cancelled()
            && !self.queued.control_stop.is_cancelled()
            && self.session.confirms.pending().map(|p| p.id) == self.question
    }
    pub async fn cancelled(&self) {
        tokio::select! {
            _=self.queued.parent.cancelled()=>{},
            _=self.queued.control_stop.cancelled()=>{},
        };
    }
    pub fn replace_turn(self) -> Option<Self> {
        if self.question.is_some() {
            return None;
        }
        let next = CancellationToken::new();
        let session = self.session;
        let queued = {
            let mut cancel = session.cancel.lock();
            if session.confirms.pending().is_some() {
                return None;
            }
            let queued = session.orders.replace_spoken(&self.queued, &next)?;
            cancel.cancel();
            *cancel = next;
            queued
        };
        Some(Self {
            session,
            queued,
            question: None,
        })
    }

    pub fn submit(self, text: &str) -> Submitted {
        let text = text.trim();
        if text.is_empty() || !self.is_current() {
            return Submitted::Empty;
        }
        let session = self.session.clone();
        // An utterance may finish transcribing after the visible numbers
        // were replaced, hidden or invalidated. In particular, never send
        // a stale “do it” through the general planner as a new command.
        if self.question.is_none()
            && self.queued.target_revision != session.orders.targets.revision()
        {
            let setup = session
                .quick
                .lock()
                .clone()
                .map(|f| f())
                .unwrap_or_default();
            let names: Vec<_> = setup.names.iter().map(String::as_str).collect();
            if crate::target_grid::parse(text, &names).is_some_and(|i| i.needs_frame()) {
                return Submitted::Empty;
            }
        }
        if self.question.is_none()
            && self.queued.lesson_revision != session.orders.lesson.revision()
        {
            let setup = session
                .quick
                .lock()
                .clone()
                .map(|f| f())
                .unwrap_or_default();
            let names: Vec<_> = setup.names.iter().map(String::as_str).collect();
            if crate::coaching::parse(text, &names, true) == Some(crate::coaching::Intent::TakeOver)
            {
                return Submitted::Empty;
            }
        }
        if let Some(result) = session.handoff(text) {
            return result;
        }
        session.submit_checked(
            text,
            session.quick(text),
            Vec::new(),
            Origin::Voice,
            Some(self),
        )
    }
}

pub struct Session {
    pub agent: Arc<Agent>,
    pub orders: crate::work_order::WorkOrders,
    pub confirms: Arc<Confirmations>,
    bus: EventBus,
    cancel: Mutex<CancellationToken>,
    commands: Mutex<Option<CommandStore>>,
    skills: Mutex<Option<SkillStore>>,
    origin: Mutex<Origin>,
    /// One turn at a time, in the order they were asked for. A turn takes
    /// the origin when it starts, not when it is queued (decision 0031).
    turns: tokio::sync::Mutex<()>,
    /// The pause after a full stop (decision 0045) and the sleep (decision 0050).
    pause: Pause,
    /// The quick layer; without it only the sleep words are quick.
    quick: Mutex<Option<QuickSource>>,
}

impl Session {
    pub fn new(agent: Arc<Agent>, confirms: Arc<Confirmations>, bus: EventBus) -> Arc<Self> {
        Arc::new(Self {
            agent,
            orders: crate::work_order::WorkOrders::new(bus.clone())
                .with_confirmations(confirms.clone()),
            confirms,
            bus,
            cancel: Mutex::new(CancellationToken::new()),
            commands: Mutex::new(None),
            skills: Mutex::new(None),
            origin: Mutex::new(Origin::Local),
            turns: tokio::sync::Mutex::new(()),
            pause: Pause::default(),
            quick: Mutex::new(None),
        })
    }

    /// Turns on the quick commands as `source` says (decision 0050).
    pub fn set_quick(&self, source: QuickSource) {
        *self.quick.lock() = Some(source);
    }

    /// The quick command `text` asks for, if any: the sleep always, the
    /// rest while the switch is on.
    fn quick(&self, text: &str) -> Option<QuickAction> {
        let source = self.quick.lock().clone();
        let setup = source.map(|f| f()).unwrap_or_default();
        let names: Vec<&str> = setup.names.iter().map(String::as_str).collect();
        let lang = crate::i18n::lang();
        let action = match_quick(text, lang, &names).or_else(|| {
            if self.orders.lesson.view().is_some() {
                if let Some(intent) = crate::coaching::parse(text, &names, true) {
                    return Some(QuickAction::Coach(intent));
                }
            }
            if self.orders.targets.current().is_some() {
                if let Some(intent) = crate::target_grid::parse(text, &names) {
                    return Some(QuickAction::Target(intent));
                }
            }
            if !self.orders.can_continue_wrap() {
                return None;
            }
            crate::word_wrap::parse(&crate::quick::trimmed(text, &names).join(" "), lang, true)
                .map(QuickAction::NotepadWrap)
        })?;
        (action == QuickAction::Sleep || setup.enabled).then_some(action)
    }

    /// True when `text` asks her to sleep and nothing else.
    pub fn asks_sleep(&self, text: &str) -> bool {
        self.quick(text) == Some(QuickAction::Sleep)
    }

    /// Puts her to sleep (decision 0050). A reply that is being made ends,
    /// with the queued ones and an open question, as after «Стоп»; a running
    /// task with a plan and the background jobs go on. The pause begins as
    /// a sleep: she starts nothing by herself and nothing of hers sounds
    /// (the speaker follows `PauseChanged`). `shown`: the user's request,
    /// shown in the chat and kept in the history with her line; `None` for
    /// a word the wake listener heard, which is not shown, like a stop word.
    /// False when she slept already.
    pub fn sleep(&self, shown: Option<&str>) -> bool {
        let task = self.agent.task_active();
        if !task {
            self.stop();
        }
        let began = self.pause.begin_sleep();
        log::info!(
            target: "turn",
            "sleep: began={began} task_kept={task} shown={}",
            shown.is_some()
        );
        if began {
            self.bus.publish(Event::PauseChanged {
                paused: true,
                sleeping: true,
            });
        }
        let line = crate::i18n::tr("core.quick.sleep");
        if let Some(shown) = shown.map(str::trim).filter(|t| !t.is_empty()) {
            self.bus.publish(Event::UserText { text: shown.into() });
            self.agent.append_exchange(shown, &line);
        }
        self.bus.publish(Event::Remark {
            text: line,
            kind: REMARK_SLEEP.into(),
        });
        began
    }

    /// Fixed buttons in Mika's own card. They must not turn into a model
    /// request if quick commands were disabled or a stale card is clicked.
    pub fn coach_button(
        self: &Arc<Self>,
        intent: crate::coaching::Intent,
        shown: &str,
        revision: u64,
    ) -> bool {
        let token = self.orders.queue(&self.cancel.lock());
        if token.lesson_revision != revision
            || self.confirms.pending().is_some()
            || !self.orders.active().is_empty()
        {
            return false;
        }
        self.addressed("mic_coach");
        self.start_quick(QuickAction::Coach(intent), shown, Origin::Local, token)
            == Submitted::Started
    }

    /// Runs a quick command as a turn of its own: it waits for the turn
    /// before it, takes the origin when it starts, and its one tool call goes
    /// through the gate as a call of the model does (decision 0050).
    fn start_quick(
        self: &Arc<Self>,
        action: QuickAction,
        shown: &str,
        origin: Origin,
        token: crate::work_order::Queued,
    ) -> Submitted {
        let lang = crate::i18n::lang();
        let revision = token.target_revision;
        if origin == Origin::Telegram && matches!(action, QuickAction::Coach(_)) {
            self.bus.publish(Event::AssistantText {
                text: match lang {
                    crate::i18n::Lang::Ru => {
                        "Микрофон и тихий режим настраиваются на самом компьютере."
                    }
                    crate::i18n::Lang::En => {
                        "Microphone and quiet mode are local to this computer."
                    }
                }
                .into(),
                spoken: None,
            });
            return Submitted::Hinted;
        }
        if origin == Origin::Telegram && matches!(action, QuickAction::Target(_)) {
            self.bus.publish(Event::AssistantText {
                text: match lang {
                    crate::i18n::Lang::Ru => {
                        "Показываю разметку и выбираю точки только по просьбе на этом компьютере."
                    }
                    crate::i18n::Lang::En => {
                        "Ask me to show guides or select points on this computer."
                    }
                }
                .into(),
                spoken: None,
            });
            return Submitted::Hinted;
        }
        if origin == Origin::Telegram && matches!(action, QuickAction::NotepadWrap(_)) {
            self.bus.publish(Event::AssistantText {
                text: match lang {
                    crate::i18n::Lang::Ru => "Попроси меня о переносе строк на этом компьютере.",
                    crate::i18n::Lang::En => "Ask me about word wrap on this computer.",
                }
                .to_string(),
                spoken: None,
            });
            return Submitted::Hinted;
        }
        let Some((tool, args)) = action.call_for(lang, shown) else {
            return Submitted::Empty;
        };
        let this = self.clone();
        let shown = shown.to_string();
        tokio::spawn(async move {
            let asked = Instant::now();
            let _own = this.turns.lock().await;
            // A stop that came while it waited drops it: nothing is shown or run.
            if token.parent.is_cancelled() {
                log::info!(
                    target: "turn",
                    "turn dropped: stopped while it waited quick={}",
                    action.name()
                );
                return;
            }
            *this.origin.lock() = origin;
            let number = crate::journal::next_turn();
            // The text is the user's: only its size is written.
            log::info!(
                "turn started: turn={number} source={} chars={} quick={} waited_ms={}",
                Source::of(origin).as_str(),
                shown.chars().count(),
                action.name(),
                asked.elapsed().as_millis()
            );
            let call = ToolCall {
                id: format!("quick-{number}"),
                name: tool.to_string(),
                arguments: args,
            };
            let run = if let QuickAction::Coach(intent) = action {
                use crate::coaching::PreferenceSource;
                let source = if origin == Origin::Voice {
                    PreferenceSource::Voice
                } else {
                    PreferenceSource::Chat
                };
                this.orders.start_goal(
                    crate::work_order::Goal::for_coach(
                        &shown,
                        intent,
                        token.lesson_revision,
                        source,
                    ),
                    &token,
                )
            } else if let QuickAction::Target(intent) = action {
                this.orders.start_goal(
                    crate::work_order::Goal::for_target(&shown, intent, revision),
                    &token,
                )
            } else if let QuickAction::NotepadWrap(intent) = action {
                this.orders
                    .start_goal(crate::work_order::Goal::for_notepad(&shown, intent), &token)
            } else if action == QuickAction::TelegramScroll
                && matches!(origin, Origin::Local | Origin::Voice)
            {
                this.orders
                    .start_goal(crate::work_order::Goal::local_telegram(&shown), &token)
            } else {
                let mut goal = crate::work_order::Goal::new(&shown);
                goal.unattended = origin == Origin::Telegram;
                this.orders.start_goal(goal, &token)
            };
            let mut completed = false;
            let work = this.agent.handle_quick(
                &shown,
                call,
                |done| {
                    // An explanation of a refusal is still a reply. The task
                    // card reports the action's outcome, not delivery of text.
                    completed = done.ok && action.completed(done.data.as_ref());
                    action.reply(lang, done.ok, &done.text, done.data.as_ref())
                },
                run.token(),
            );
            let reply = crate::journal::in_turn(number, run.during(work)).await;
            run.finish(completed && reply.is_some());
        });
        Submitted::Started
    }

    /// The pause after a full stop: what she would start by herself asks it first.
    pub fn pause(&self) -> &Pause {
        &self.pause
    }

    /// Stops everything (decision 0045): the running reply and the queued
    /// ones, a task with its tool call, an open question (denied), every
    /// background job of `jobs` (a recording saves its file). `report`
    /// comes with what the caller stopped itself: her voice, a recording of
    /// the microphone. With `pause` the pause begins. One line in the chat
    /// says what was stopped; without the pause it comes only when something was.
    pub fn full_stop(
        &self,
        mut report: StopReport,
        jobs: Option<&crate::bgjobs::JobBoard>,
        pause: bool,
    ) -> StopReport {
        report.reply = self.agent.turn_running() || self.turns.try_lock().is_err();
        report.task = self.agent.task_active();
        report.confirm = self.confirms.pending().is_some();
        self.stop();
        for job in jobs.map(|j| j.stop_all()).unwrap_or_default() {
            if job.live {
                report.recording = true;
            } else {
                report.jobs += 1;
            }
        }
        let began = pause && self.pause.begin();
        log::info!(
            "full stop: stopped={} pause={}",
            report.names(),
            if began {
                "began"
            } else if pause {
                "on"
            } else {
                "off"
            }
        );
        if began {
            self.bus.publish(Event::PauseChanged {
                paused: true,
                sleeping: false,
            });
        }
        if pause || !report.is_empty() {
            self.bus.publish(Event::Remark {
                text: report.line(pause),
                kind: REMARK_STOP.into(),
            });
        }
        report
    }

    /// The user addressed her: the pause or the sleep ends, and one line
    /// tells what it skipped. `by` names how, for the journal. Without a
    /// pause nothing happens.
    pub fn addressed(&self, by: &str) {
        let Some((kind, skipped)) = self.pause.end_kind() else {
            return;
        };
        log::info!(
            "pause ended: by={by} kind={} skipped={}",
            kind.as_str(),
            skipped.len()
        );
        self.bus.publish(Event::PauseChanged {
            paused: false,
            sleeping: false,
        });
        if let Some(text) = skipped_line_of(crate::i18n::lang(), kind, &skipped) {
            self.bus.publish(Event::Remark {
                text,
                kind: REMARK_PAUSE.into(),
            });
        }
    }

    /// Turns on user commands: a message equal to a command name runs the command.
    pub fn set_commands(&self, store: CommandStore) {
        *self.commands.lock() = Some(store);
    }

    /// Turns on skills by name: a message equal to a skill name asks her to
    /// run it (decision 0047).
    pub fn set_skills(&self, store: SkillStore) {
        *self.skills.lock() = Some(store);
    }

    /// What the model gets for a message: the instruction of the command or
    /// of the skill of that name, or the message itself. A command and a
    /// skill never share a name; one restored from a copy may, and then the
    /// command wins.
    fn expanded(&self, text: &str) -> String {
        if let Some(c) = self.commands.lock().as_ref().and_then(|c| c.find(text)) {
            return expand(&c);
        }
        if let Some(skill) = self.skills.lock().as_ref().and_then(|s| s.find(text)) {
            return crate::skills::expand(&skill);
        }
        text.to_string()
    }

    /// Starts a turn from this computer whose chat line is `shown` while the
    /// model gets `text`: a button of the chat, such as «Сохранить как
    /// навык». It never answers an open question: then it only reminds of it.
    /// Must run inside a tokio runtime.
    pub fn submit_shown(self: &Arc<Self>, shown: &str, text: &str) -> Submitted {
        let shown = shown.trim().to_string();
        let text = text.trim().to_string();
        if shown.is_empty() || text.is_empty() {
            return Submitted::Empty;
        }
        self.addressed("button");
        if self.confirms.pending().is_some() {
            self.bus.publish(Event::AssistantText {
                text: answer_hint(),
                spoken: None,
            });
            return Submitted::Hinted;
        }
        let token = self.orders.queue(&self.cancel.lock());
        tokio::spawn(self.clone().turn(
            Origin::Local,
            Source::Window,
            shown,
            text,
            Vec::new(),
            token,
        ));
        Submitted::Started
    }

    pub fn set_window_probe(&self, probe: WindowProbe) {
        self.orders.set_probe(probe);
    }

    pub fn resume_order(&self, stamp: crate::work_order::Stamp) -> bool {
        let Some(target) = self.orders.paused_target(stamp) else {
            return false;
        };
        let probe = self.orders.probe();
        // Query outside both locks. Esc can retire the task during the query.
        let fresh = probe.and_then(|probe| probe(target.handle));
        fresh.is_some_and(|source| self.orders.resume_source(stamp, source))
    }

    /// Only commands from this PC can give the mouse back after an interruption.
    fn handoff(&self, text: &str) -> Option<Submitted> {
        use crate::work_order::{Phase, Stamp};
        let resume = match crate::confirm::clean(text).as_str() {
            "подожди" | "пауза" | "мика подожди" | "pause" => false,
            "продолжай" | "мика продолжай" | "продолжить" | "resume" => {
                true
            }
            _ => return None,
        };
        let candidates: Vec<_> = self
            .orders
            .active()
            .into_iter()
            .filter(|v| v.windows > 0 && (v.phase == Phase::Paused) == resume)
            .collect();
        let [v] = candidates.as_slice() else {
            return None;
        };
        let stamp = Stamp {
            task_id: v.task_id,
            epoch: v.epoch,
        };
        let ok = if resume {
            self.resume_order(stamp)
        } else {
            self.orders.pause_order(stamp)
        };
        if !ok {
            self.bus.publish(Event::AssistantText {
                text: "Окно изменилось или недоступно. Управление остаётся на паузе.".into(),
                spoken: None,
            });
        }
        Some(Submitted::Answered)
    }

    pub fn origin(&self) -> Origin {
        *self.origin.lock()
    }

    /// True when a question is open that `origin` was never shown. The
    /// screen of this computer shows every question. Telegram gets the card
    /// only of a turn that goes on there: the question of a scenario, of a
    /// scheduled task or of a turn started at the computer is not sent to the
    /// phone. Nobody answers a question he was not shown: a "yes" typed in
    /// Telegram must not approve an action whose card is on another screen.
    pub fn question_unseen(&self, origin: Origin) -> bool {
        origin == Origin::Telegram
            && self.confirms.pending().is_some_and(|p| {
                self.origin() != Origin::Telegram || self.confirms.unseen_on_phone(p.id)
            })
    }

    /// The open question `id` has just been shown where `origin` reads. The
    /// turn goes on there from now on, as after an answer from there, so the
    /// next message from there answers the question. A question that has
    /// closed meanwhile changes nothing.
    pub fn question_shown(&self, id: u64, origin: Origin) {
        // The origin is locked first: a turn that starts right now either
        // sets its own origin after this, or the question is not its own.
        let mut current = self.origin.lock();
        if match origin {
            Origin::Telegram => self.confirms.sent_to_phone(id),
            _ => self.confirms.pending().is_some_and(|p| p.id == id),
        } {
            *current = origin;
        }
    }

    pub fn submit(self: &Arc<Self>, text: &str) -> Submitted {
        self.submit_from(text, Origin::Local)
    }

    /// Runs one turn. It waits for the turn before it and only then takes
    /// the origin: a scenario that fires while a reply to Telegram is still
    /// running does not cut that reply off from the phone, and a message that
    /// waits behind a scenario does not send the scenario's questions there.
    async fn turn(
        self: Arc<Self>,
        origin: Origin,
        source: Source,
        shown: String,
        text: String,
        attachments: Vec<Attachment>,
        token: crate::work_order::Queued,
    ) {
        let asked = Instant::now();
        let _own = self.turns.lock().await;
        // A stop or a switch of the conversation came while it waited: it
        // is dropped, and the origin of the turn before stays.
        if token.parent.is_cancelled() {
            log::info!(
                target: "turn",
                "turn dropped: stopped while it waited source={}",
                source.as_str()
            );
            return;
        }
        *self.origin.lock() = origin;
        // How the turn ended is written by the agent, with the same number.
        let number = crate::journal::next_turn();
        let line = started_line(
            number,
            source.as_str(),
            &text,
            shown != text,
            asked.elapsed().as_millis(),
            crate::journal::content_allowed(),
        );
        log::info!("{line}");
        if !attachments.is_empty() {
            log::info!(
                "turn attachments: turn={number} count={} pictures={}",
                attachments.len(),
                attachments
                    .iter()
                    .filter(|a| a.kind == crate::llm::AttachmentKind::Image)
                    .count()
            );
        }
        let mut goal = crate::work_order::Goal::new(&shown);
        goal.unattended = !matches!(source, Source::Window | Source::Voice);
        let run = self.orders.start_goal(goal, &token);
        let work = self
            .agent
            .handle_with(&shown, &text, attachments, run.token());
        let reply = crate::journal::in_turn(number, run.during(work)).await;
        run.finish(reply.is_ok());
    }

    /// Starts a turn that answers no open question and stays at this computer.
    fn start_task(self: &Arc<Self>, shown: &str, text: &str, source: Source) {
        let text = text.trim().to_string();
        if text.is_empty() {
            return;
        }
        let shown = shown.trim().to_string();
        // Nothing of her own starts during the pause (decision 0045).
        let kind = match source {
            Source::Scenario => SkipKind::Scenario,
            _ => SkipKind::Task,
        };
        if self.pause.skip(kind, &shown) {
            return;
        }
        // The token of now: a "stop" that comes before this turn drops it.
        let token = self.orders.queue(&self.cancel.lock());
        tokio::spawn(
            self.clone()
                .turn(Origin::Local, source, shown, text, Vec::new(), token),
        );
    }

    /// Like `submit_task`, but the chat shows `shown` while the model gets
    /// `text`: a scenario by event shows one short line and sends its whole
    /// instruction (decision 0031).
    pub fn submit_task_as(self: &Arc<Self>, shown: &str, text: &str) {
        self.start_task(shown, text, Source::Scenario);
    }

    /// Starts a scheduled task. It never answers an open question:
    /// it waits for the running reply and then runs as its own turn.
    pub fn submit_task(self: &Arc<Self>, text: &str) {
        self.start_task(text, text, Source::Task);
    }

    pub fn capture_voice(self: &Arc<Self>) -> VoiceCapture {
        VoiceCapture {
            session: self.clone(),
            queued: self.orders.queue(&self.cancel.lock()),
            question: self.confirms.pending().map(|p| p.id),
        }
    }

    /// Must run inside a tokio runtime: a reply starts as a task.
    pub fn submit_from(self: &Arc<Self>, text: &str, origin: Origin) -> Submitted {
        let text = text.trim();
        if text.is_empty() {
            return Submitted::Empty;
        }
        if origin != Origin::Telegram {
            if let Some(result) = self.handoff(text) {
                return result;
            }
        }
        let quick = self.quick(text);
        self.submit_checked(text, quick, Vec::new(), origin, None)
    }

    /// A message of the chat with attached files (decision 0053). The text
    /// may be empty. It is never a quick command and never answers an open
    /// question: then the hint is shown and the caller keeps the files.
    /// Anything but `Started` means the files were not taken.
    /// Must run inside a tokio runtime, like `submit_from`.
    pub fn submit_with_attachments(
        self: &Arc<Self>,
        text: &str,
        attachments: Vec<Attachment>,
    ) -> Submitted {
        if attachments.is_empty() {
            return self.submit(text);
        }
        let text = text.trim();
        if self.confirms.pending().is_some() {
            self.addressed(origin_name(Origin::Local));
            self.bus.publish(Event::AssistantText {
                text: answer_hint(),
                spoken: None,
            });
            return Submitted::Hinted;
        }
        self.submit_checked(text, None, attachments, Origin::Local, None)
    }

    fn local_hint(&self, text: &str, origin: Origin) -> bool {
        let source = self.quick.lock().clone();
        let setup = source.map(|f| f()).unwrap_or_default();
        let names = setup.names.iter().map(String::as_str).collect::<Vec<_>>();
        let hint =
            if origin == Origin::Voice && crate::quick::spoken_timer_needs_units(text, &names) {
                Some("core.quick.timerUnits")
            } else if crate::dispatch_once::needs_voice_details(text, &names) {
                Some(if setup.enabled {
                    "core.quick.memoRepeat"
                } else {
                    "core.quick.memoDisabled"
                })
            } else {
                None
            };
        if let Some(key) = hint {
            self.bus.publish(Event::UserText { text: text.into() });
            self.bus.publish(Event::AssistantText {
                text: crate::i18n::tr(key),
                spoken: None,
            });
            return true;
        }
        if !setup.enabled {
            return false;
        }
        let tokens = crate::quick::trimmed(text, &names);
        if !crate::target_grid::scroll::resembles_request(
            &tokens.iter().map(String::as_str).collect::<Vec<_>>(),
        ) {
            return false;
        }
        self.bus.publish(Event::AssistantText {
            text: crate::i18n::tr("core.quick.scrollRepeat"),
            spoken: None,
        });
        true
    }

    fn submit_checked(
        self: &Arc<Self>,
        text: &str,
        quick: Option<QuickAction>,
        attachments: Vec<Attachment>,
        origin: Origin,
        voice: Option<VoiceCapture>,
    ) -> Submitted {
        // «Усни» while she sleeps: she does not wake to fall asleep again.
        if !(quick == Some(QuickAction::Sleep) && self.pause.is_sleeping()) {
            self.addressed(origin_name(origin));
        }
        let by = match origin {
            Origin::Local => DecidedBy::Chat,
            Origin::Telegram => DecidedBy::Telegram,
            Origin::Voice => DecidedBy::Voice,
        };
        let pending = self.confirms.pending();
        if voice.as_ref().is_some_and(|capture| {
            !capture.is_current() || capture.question != pending.as_ref().map(|p| p.id)
        }) {
            return Submitted::Empty;
        }
        if let Some(p) = pending {
            // Only someone who was shown the question answers it.
            if origin == Origin::Telegram
                && (self.origin() != origin || self.confirms.unseen_on_phone(p.id))
            {
                log::info!(
                    "message is not an answer: question {} was never shown in Telegram",
                    p.id
                );
                return Submitted::Unseen;
            }
            // An answer belongs to the running turn: it goes on where the
            // answer came from.
            *self.origin.lock() = origin;
            self.bus.publish(Event::UserText { text: text.into() });
            let (answer, need_name) = match origin {
                Origin::Voice => match voice_answer(text, &p.assessment) {
                    VoiceAnswer::Answer(a) => (Some(a), None),
                    VoiceAnswer::NeedName(name) => (None, Some(name)),
                    VoiceAnswer::Unclear => (None, None),
                },
                _ => (parse_answer(text), None),
            };
            if let Some(name) = need_name {
                self.bus.publish(Event::AssistantText {
                    text: format!(
                        "Это действие высокого риска. Чтобы подтвердить голосом, скажи его название: «{name}». Или скажи «отмена»."
                    ),
                    spoken: None,
                });
                return Submitted::Hinted;
            }
            let hint = match answer {
                Some(answer) => match self.confirms.answer(p.id, answer, by) {
                    Ok(()) => return Submitted::Answered,
                    Err(ConfirmError::ForeverNotAllowed(why)) => {
                        let mut chars = why.chars();
                        let first = chars.next().map(|c| c.to_uppercase().to_string());
                        format!(
                            "{}{}. Скажи «да» на этот раз или «нет».",
                            first.unwrap_or_default(),
                            chars.as_str()
                        )
                    }
                    Err(ConfirmError::NotPending) => answer_hint(),
                },
                None => answer_hint(),
            };
            self.bus.publish(Event::AssistantText {
                text: hint,
                spoken: None,
            });
            return Submitted::Hinted;
        }
        let token = voice
            .map(|v| v.queued)
            .unwrap_or_else(|| self.orders.queue(&self.cancel.lock()));
        // Quick commands come after the answers to a question and before
        // own commands and skills (decision 0050).
        match quick {
            Some(QuickAction::Sleep) => {
                self.sleep(Some(text));
                return Submitted::Asleep;
            }
            Some(action) => return self.start_quick(action, text, origin, token),
            None if attachments.is_empty() && self.local_hint(text, origin) => {
                return Submitted::Hinted
            }
            None => {}
        }
        let shown = text.to_string();
        let full = self.expanded(text);
        tokio::spawn(self.clone().turn(
            origin,
            Source::of(origin),
            shown,
            full,
            attachments,
            token,
        ));
        Submitted::Started
    }

    /// Starts a turn with `text` and never answers an open question: `None`
    /// when one is open, and then nothing is published and the origin stays.
    /// For text that was not typed: a recognised voice message (decision 0029).
    /// Must run inside a tokio runtime: a reply starts as a task.
    pub fn submit_new_from(self: &Arc<Self>, text: &str, origin: Origin) -> Option<Submitted> {
        let text = text.trim();
        if text.is_empty() {
            return Some(Submitted::Empty);
        }
        let quick = self.quick(text);
        if !(quick == Some(QuickAction::Sleep) && self.pause.is_sleeping()) {
            self.addressed(origin_name(origin));
        }
        if self.confirms.pending().is_some() {
            return None;
        }
        match quick {
            Some(QuickAction::Sleep) => {
                self.sleep(Some(text));
                return Some(Submitted::Asleep);
            }
            Some(action) => {
                return Some(self.start_quick(
                    action,
                    text,
                    origin,
                    self.orders.queue(&self.cancel.lock()),
                ))
            }
            None if self.local_hint(text, origin) => return Some(Submitted::Hinted),
            None => {}
        }
        let token = self.orders.queue(&self.cancel.lock());
        let shown = text.to_string();
        let full = self.expanded(text);
        // Through `turn`, like every other turn: it waits for the turn before
        // it and takes the origin when it starts (decision 0031).
        tokio::spawn(
            self.clone()
                .turn(origin, Source::of(origin), shown, full, Vec::new(), token),
        );
        Some(Submitted::Started)
    }

    /// A token the next `stop` cancels, wherever that stop comes from: the
    /// computer or Telegram. Whoever took it before doing slow work for a
    /// turn that has not started learns from it that the work is not wanted
    /// any more (decision 0029).
    pub fn stop_token(&self) -> CancellationToken {
        self.cancel.lock().clone()
    }

    /// Stops the running reply, drops queued ones and denies an open question.
    pub fn stop(&self) {
        let mut c = self.cancel.lock();
        c.cancel();
        self.orders.stop_all();
        *c = CancellationToken::new();
        drop(c);
        log::debug!("stop: the running reply and the queued ones are dropped");
        self.confirms.deny_pending(DecidedBy::Policy);
    }

    /// Starts a direct turn: the chat shows `shown`, then what `answer` gives
    /// (see `Agent::handle_direct`). For an action the user started on this
    /// computer: when the turn begins the origin becomes `Local`, so the reply
    /// stays here unless a message from Telegram arrives while it is made (the
    /// origin is one value for the session). While a question about an
    /// action is open nothing starts and `answer` is dropped without being run.
    /// Must run inside a tokio runtime, like `submit_from`.
    pub fn submit_direct<F>(self: &Arc<Self>, shown: &str, answer: F) -> Submitted
    where
        F: std::future::Future<Output = Result<String, String>> + Send + 'static,
    {
        let shown = shown.trim().to_string();
        if shown.is_empty() {
            return Submitted::Empty;
        }
        self.addressed("direct");
        if self.confirms.pending().is_some() {
            self.bus.publish(Event::AssistantText {
                text: answer_hint(),
                spoken: None,
            });
            return Submitted::Hinted;
        }
        let token = self.orders.queue(&self.cancel.lock());
        let this = self.clone();
        tokio::spawn(async move {
            // One turn at a time, in the order they were asked for: a
            // scenario queued behind this turn must not take the origin
            // while it runs (decision 0031).
            let _own = this.turns.lock().await;
            // The answer is first asked for when the turn really begins, after
            // a running reply: only then the origin becomes this computer. Set
            // at once, it would take the questions of a turn that came from
            // Telegram away from the phone.
            let turn = this.clone();
            let answer = async move {
                *turn.origin.lock() = Origin::Local;
                // handle_direct publishes the user's message before polling us.
                // Claim before queuing the work, announce only once it starts.
                if let Some(context) = crate::work_order::current() {
                    context.progress(crate::work_order::Phase::Doing);
                }
                answer.await
            };
            // What is shown is made by the app: the name of the program in
            // front and the question, of which only the size is written.
            let number = crate::journal::next_turn();
            log::info!(
                "turn started: turn={number} source=direct chars={}",
                shown.chars().count()
            );
            if token.parent.is_cancelled() {
                return;
            }
            let run = this.orders.start_turn(&shown, &token);
            // Direct turns are bound to a screen capture, even before the model replies.
            if !run.claim_control() {
                return;
            }
            let work = this.agent.handle_direct(&shown, answer, run.token());
            let reply = crate::journal::in_turn(number, run.during(work)).await;
            run.finish(reply.is_some());
        });
        Submitted::Started
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::confirm::Answer;
    use crate::gate::Gate;
    use crate::llm::{LlmChunk, LlmError, LlmProvider, LlmRequest, LlmStream, ToolCall};
    use crate::policy::{AuditLog, PolicyGate, RuleStore};
    use crate::state::{AssistantState, StateHandle};
    use crate::storage::Db;
    use crate::tools::{TimeTool, ToolRegistry};
    use async_trait::async_trait;
    use futures::StreamExt;
    use std::time::Duration;

    #[test]
    fn the_first_record_of_a_turn_has_its_number_and_its_text_only_when_allowed() {
        assert_eq!(
            started_line(7, "window", "напомни про отчёт", false, 12, false),
            "turn started: turn=7 source=window chars=17 expanded=false waited_ms=12"
        );
        assert_eq!(
            started_line(8, "telegram", "напомни про отчёт", true, 0, true),
            "turn started: turn=8 source=telegram chars=17 expanded=true waited_ms=0 text=напомни про отчёт"
        );
        // A text that reads like the blind zone is not written in any mode.
        let line = started_line(9, "voice", "мой пароль 12345", false, 0, true);
        assert!(!line.contains("12345"), "{line}");
        assert!(line.contains("chars=16"), "{line}");
    }

    #[tokio::test]
    async fn the_number_of_a_turn_is_known_inside_it_and_nowhere_else() {
        use crate::journal;
        assert_eq!(journal::turn(), None);
        assert_eq!(journal::turn_field(), "");
        let number = journal::next_turn();
        assert!(journal::next_turn() > number);
        let inside = journal::in_turn(number, async {
            // A task started from the turn is not the turn: a background
            // job or the voice must not sign its requests with the number.
            let spawned = tokio::spawn(async { journal::turn() }).await.unwrap();
            (journal::turn(), journal::turn_field(), spawned)
        })
        .await;
        assert_eq!(inside, (Some(number), format!("turn={number} "), None));
        assert_eq!(journal::turn(), None);
    }

    /// Calls get_time first, then answers with the tool result.
    struct TimeThenAnswer;

    #[async_trait]
    impl LlmProvider for TimeThenAnswer {
        fn name(&self) -> &str {
            "fake"
        }
        async fn stream(&self, req: LlmRequest) -> Result<LlmStream, LlmError> {
            let last = req.messages.last().unwrap();
            let chunk = if last.role == crate::llm::Role::Tool {
                LlmChunk::Text(format!("итог: {}", last.content))
            } else {
                LlmChunk::ToolCall(ToolCall {
                    id: "c1".into(),
                    name: "get_time".into(),
                    arguments: serde_json::json!({}),
                })
            };
            Ok(futures::stream::iter(vec![Ok(chunk)]).boxed())
        }
    }

    fn session() -> (Arc<Session>, EventBus, StateHandle) {
        let bus = EventBus::new(256);
        let state = StateHandle::new(bus.clone());
        let db = Arc::new(Db::open_in_memory().unwrap());
        let confirms = Confirmations::new(bus.clone(), state.clone());
        let gate: Arc<dyn Gate> = Arc::new(PolicyGate::new(
            RuleStore::new(db.clone()),
            AuditLog::new(db),
            confirms.clone(),
        ));
        let mut reg = ToolRegistry::new();
        reg.register(Arc::new(TimeTool));
        let agent = Arc::new(Agent::new(
            Arc::new(TimeThenAnswer),
            Arc::new(reg),
            gate,
            bus.clone(),
            state.clone(),
            "s".into(),
        ));
        (Session::new(agent, confirms, bus.clone()), bus, state)
    }

    async fn wait_pending(s: &Session) {
        for _ in 0..1000 {
            if s.confirms.pending().is_some() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        panic!("no question");
    }

    async fn wait_idle(state: &StateHandle) {
        for _ in 0..1000 {
            if state.get() == AssistantState::Idle {
                return;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        panic!("not idle");
    }

    #[tokio::test]
    async fn pause_and_resume_are_local_and_recheck_the_selected_process() {
        use crate::work_order::{Goal, Phase, Scope, WindowId};
        let (s, _, _) = session();
        let w = WindowId {
            handle: 5,
            pid: 1,
            started: 10,
        };
        let id = s
            .orders
            .begin(Goal::new("Пролистай чаты"), Scope::default());
        let source = crate::work_order::WindowSource {
            id: w,
            title: "Чаты".into(),
            process: "telegram.exe".into(),
            display: [0, 0, 1920, 1080],
        };
        s.orders
            .allow_source(s.orders.stamp(id).unwrap(), source.clone());
        assert_eq!(s.submit("подожди"), Submitted::Answered);
        let paused = s.orders.stamp(id).unwrap();
        assert_eq!(s.orders.active()[0].phase, Phase::Paused);
        let replaced = crate::work_order::WindowSource {
            id: WindowId { started: 11, ..w },
            ..source.clone()
        };
        s.set_window_probe(Arc::new(move |_| Some(replaced.clone())));
        assert!(!s.resume_order(paused));
        let switched = crate::work_order::WindowSource {
            title: "Другая переписка".into(),
            ..source.clone()
        };
        s.set_window_probe(Arc::new(move |_| Some(switched.clone())));
        assert!(!s.resume_order(paused));
        assert_eq!(s.orders.active()[0].phase, Phase::Paused);
        s.set_window_probe(Arc::new(move |_| Some(source.clone())));
        assert_eq!(
            s.submit_from("продолжай", Origin::Voice),
            Submitted::Answered
        );
        assert_eq!(s.orders.active()[0].phase, Phase::Checking);
        assert!(!s.resume_order(paused));
    }

    #[tokio::test]
    async fn target_grid_before_transcription_does_not_select_a_new_layout() {
        use crate::target_grid::{Area, Guide};
        let (s, _, _, _) = quick_session(true, Arc::new(NoModel));
        let book = &s.orders.targets;
        let show = || {
            let r = book
                .publish(
                    book.revision(),
                    Guide::grid(
                        1,
                        Area {
                            x: 0,
                            y: 0,
                            w: 1920,
                            h: 1080,
                        },
                        1.0,
                        vec![],
                    ),
                    CancellationToken::new(),
                )
                .unwrap();
            assert!(book.painted(r));
        };
        show();
        let earlier = s.capture_voice();
        show();
        assert_eq!(earlier.submit("Мика, нажми пять"), Submitted::Empty);
        let earlier = s.capture_voice();
        assert!(book.dismiss(book.revision()));
        assert_eq!(earlier.submit("сделай это"), Submitted::Empty);
        assert!(s.orders.active().is_empty() && s.orders.history().is_empty());
    }

    #[tokio::test]
    async fn voice_correction_cannot_cross_an_escape_even_if_a_new_generation_exists() {
        let (s, _, _, _) = quick_session(true, Arc::new(NoModel));
        let interrupted = s.capture_voice();
        s.orders.stop_control();
        assert!(interrupted.replace_turn().is_none());
        let spoken = s.capture_voice();
        let replacement = spoken.replace_turn().unwrap();
        assert!(replacement.is_current());
        s.orders.stop_control();
        assert_eq!(replacement.submit("тише"), Submitted::Empty);
        let old = s.capture_voice();
        s.stop();
        assert!(old.replace_turn().is_none());
        assert!(s.orders.active().is_empty());
    }

    #[tokio::test]
    async fn delayed_voice_cannot_start_work_or_answer_a_new_prompt() {
        let (s, _, state) = session();
        let before = s.capture_voice();
        s.orders.stop_control();
        assert!(!before.is_current());
        assert_eq!(
            before.submit("Покажи, где в Блокноте включить перенос строк"),
            Submitted::Empty
        );
        assert!(s.orders.active().is_empty() && s.orders.history().is_empty());
        let previous = s.capture_voice();
        s.submit("который час");
        wait_pending(&s).await;
        assert_eq!(previous.submit("да"), Submitted::Empty);
        assert!(s.confirms.pending().is_some());
        let answer = s.capture_voice();
        s.orders.stop_control();
        assert_eq!(answer.submit("да"), Submitted::Empty);
        assert!(s.confirms.pending().is_some());
        assert_eq!(s.capture_voice().submit("да"), Submitted::Answered);
        wait_idle(&state).await;
        let before = s.capture_voice();
        s.stop();
        assert_eq!(before.submit("который час"), Submitted::Empty);
    }

    #[tokio::test]
    async fn escape_unwinds_only_the_question_which_controls_the_desktop() {
        let (s, _, state) = session();
        let mut registry = ToolRegistry::new();
        registry.register_desktop(Arc::new(TimeTool));
        s.agent.set_registry(Arc::new(registry));
        s.submit("проверка на тестовом инструменте");
        wait_pending(&s).await;
        assert_eq!(s.orders.stop_control(), 1);
        wait_idle(&state).await;
        assert!(s.confirms.pending().is_none());
        assert_eq!(
            s.orders.history().last().unwrap().phase,
            crate::work_order::Phase::Stopped
        );
        let mut registry = ToolRegistry::new();
        registry.register(Arc::new(TimeTool));
        s.agent.set_registry(Arc::new(registry));
        s.submit("продолжить диалог");
        wait_pending(&s).await;
        assert_eq!(s.orders.stop_control(), 0);
        assert!(s.confirms.pending().is_some());
        assert_eq!(s.submit("да"), Submitted::Answered);
        wait_idle(&state).await;
    }

    #[tokio::test]
    async fn order_tracks_the_real_turn_and_not_the_reply_to_a_question() {
        let (s, bus, state) = session();
        let mut events = bus.subscribe();
        s.submit("который час");
        wait_pending(&s).await;
        assert_eq!(s.submit("да"), Submitted::Answered);
        tokio::task::yield_now().await;
        wait_idle(&state).await;
        let updates: Vec<_> = std::iter::from_fn(|| events.try_recv().ok())
            .map(|event| serde_json::to_value(event).unwrap())
            .filter(|event| event["type"] == "order_updated")
            .map(|event| event["order"].clone())
            .collect();
        let phases: Vec<_> = updates
            .iter()
            .map(|v| v["phase"].as_str().unwrap())
            .collect();
        assert!(phases.starts_with(&["thinking", "waiting"]), "{phases:?}");
        assert!(phases.contains(&"doing"));
        assert_eq!(phases.last(), Some(&"completed"));
        assert!(updates
            .iter()
            .all(|u| u["task_id"] == updates[0]["task_id"]));
        assert!(updates
            .windows(2)
            .all(|w| w[0]["seq"].as_u64() < w[1]["seq"].as_u64()));
        assert!(updates
            .iter()
            .any(|u| u["phase"] == "doing" && u["step_id"] == 1));
        // A normal tool reply is not proof of a verified desktop effect.
        assert!(!phases.contains(&"verified"));
    }

    #[tokio::test]
    async fn text_during_question_answers_it() {
        let (s, bus, state) = session();
        let mut rx = bus.subscribe();
        assert_eq!(s.submit("который час"), Submitted::Started);
        wait_pending(&s).await;
        assert_eq!(s.submit("да"), Submitted::Answered);
        tokio::time::sleep(Duration::from_millis(5)).await;
        wait_idle(&state).await;
        let events: Vec<Event> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert!(events.iter().any(|e| matches!(
            e,
            Event::ConfirmResolved {
                answer: Answer::Once,
                by: DecidedBy::Chat,
                ..
            }
        )));
        assert!(events
            .iter()
            .any(|e| matches!(e, Event::AssistantText { text, .. } if text.starts_with("итог: "))));
    }

    #[tokio::test]
    async fn unrelated_text_during_question_gets_hint() {
        let (s, bus, _state) = session();
        let mut rx = bus.subscribe();
        s.submit("который час");
        wait_pending(&s).await;
        assert_eq!(s.submit("а погода?"), Submitted::Hinted);
        assert!(s.confirms.pending().is_some());
        let events: Vec<Event> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        let hint = answer_hint();
        assert_ne!(hint, "core.answer_hint", "the text is missing in ru.json");
        assert!(events
            .iter()
            .any(|e| matches!(e, Event::AssistantText { text, .. } if *text == hint)));
        s.stop();
    }

    /// Answers with the text of the last message it got.
    struct EchoLast;

    #[async_trait]
    impl LlmProvider for EchoLast {
        fn name(&self) -> &str {
            "fake"
        }
        async fn stream(&self, req: LlmRequest) -> Result<LlmStream, LlmError> {
            let last = req.messages.last().unwrap().content.clone();
            Ok(futures::stream::iter(vec![Ok(LlmChunk::Text(last))]).boxed())
        }
    }

    #[tokio::test]
    async fn command_name_expands_into_its_instruction() {
        let bus = EventBus::new(64);
        let state = StateHandle::new(bus.clone());
        let db = Arc::new(Db::open_in_memory().unwrap());
        let confirms = Confirmations::new(bus.clone(), state.clone());
        let gate: Arc<dyn Gate> = Arc::new(PolicyGate::new(
            RuleStore::new(db.clone()),
            AuditLog::new(db.clone()),
            confirms.clone(),
        ));
        let agent = Arc::new(Agent::new(
            Arc::new(EchoLast),
            Arc::new(ToolRegistry::new()),
            gate,
            bus.clone(),
            state.clone(),
            "s".into(),
        ));
        let s = Session::new(agent, confirms, bus.clone());
        let store = CommandStore::new(db);
        store.save("Отбой", "Выключи звук").unwrap();
        s.set_commands(store);
        let mut rx = bus.subscribe();
        assert_eq!(
            s.submit_from("отбой!", Origin::Telegram),
            Submitted::Started
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
        wait_idle(&state).await;
        assert_eq!(s.origin(), Origin::Telegram);
        let events: Vec<Event> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert!(events.contains(&Event::UserText {
            text: "отбой!".into()
        }));
        assert!(events.iter().any(
            |e| matches!(e, Event::AssistantText { text, .. } if text.ends_with("Выключи звук"))
        ));
    }

    fn echo_session(db: Arc<Db>) -> (Arc<Session>, EventBus, StateHandle) {
        let bus = EventBus::new(64);
        let state = StateHandle::new(bus.clone());
        let confirms = Confirmations::new(bus.clone(), state.clone());
        let gate: Arc<dyn Gate> = Arc::new(PolicyGate::new(
            RuleStore::new(db.clone()),
            AuditLog::new(db),
            confirms.clone(),
        ));
        let agent = Arc::new(Agent::new(
            Arc::new(EchoLast),
            Arc::new(ToolRegistry::new()),
            gate,
            bus.clone(),
            state.clone(),
            "s".into(),
        ));
        (Session::new(agent, confirms, bus.clone()), bus, state)
    }

    #[tokio::test]
    async fn a_skill_name_asks_her_to_run_the_skill() {
        let db = Arc::new(Db::open_in_memory().unwrap());
        let (s, bus, state) = echo_session(db.clone());
        let skills = crate::skills::SkillStore::new(db);
        skills
            .save(crate::skills::NewSkill {
                name: "Утро".into(),
                description: String::new(),
                params: vec![],
                steps: vec![crate::skills::SkillStep {
                    tool: "get_time".into(),
                    args: serde_json::json!({}),
                }],
            })
            .unwrap();
        s.set_skills(skills);
        let mut rx = bus.subscribe();
        assert_eq!(s.submit("утро"), Submitted::Started);
        tokio::time::sleep(Duration::from_millis(20)).await;
        wait_idle(&state).await;
        let events: Vec<Event> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert!(events.contains(&Event::UserText {
            text: "утро".into()
        }));
        assert!(events.iter().any(
            |e| matches!(e, Event::AssistantText { text, .. } if text.contains("skill_run") && text.contains("«Утро»"))
        ));
    }

    #[tokio::test]
    async fn a_shown_request_sends_its_full_text_and_never_answers_a_question() {
        let db = Arc::new(Db::open_in_memory().unwrap());
        let (s, bus, state) = echo_session(db);
        let mut rx = bus.subscribe();
        assert_eq!(
            s.submit_shown("Сохрани это как навык", "Сохрани это как навык\n\nшаги"),
            Submitted::Started
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
        wait_idle(&state).await;
        let events: Vec<Event> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert!(events.contains(&Event::UserText {
            text: "Сохрани это как навык".into()
        }));
        assert!(events
            .iter()
            .any(|e| matches!(e, Event::AssistantText { text, .. } if text.ends_with("шаги"))));
    }

    #[tokio::test]
    async fn a_task_shows_one_line_and_sends_the_model_another() {
        let bus = EventBus::new(64);
        let state = StateHandle::new(bus.clone());
        let db = Arc::new(Db::open_in_memory().unwrap());
        let confirms = Confirmations::new(bus.clone(), state.clone());
        let gate: Arc<dyn Gate> = Arc::new(PolicyGate::new(
            RuleStore::new(db.clone()),
            AuditLog::new(db),
            confirms.clone(),
        ));
        let agent = Arc::new(Agent::new(
            Arc::new(EchoLast),
            Arc::new(ToolRegistry::new()),
            gate,
            bus.clone(),
            state.clone(),
            "s".into(),
        ));
        let s = Session::new(agent, confirms, bus.clone());
        *s.origin.lock() = Origin::Telegram;
        let mut rx = bus.subscribe();
        // Nothing to send: nothing starts.
        s.submit_task_as("⚡ Сценарий «Пусто»", "  ");
        s.submit_task_as(
            " ⚡ Сценарий «Наушники»: подключено звуковое устройство ",
            "Сработал мой сценарий. Выполни по шагам: Включи музыку",
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
        wait_idle(&state).await;
        let events: Vec<Event> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        let shown: Vec<&str> = events
            .iter()
            .filter_map(|e| match e {
                Event::UserText { text } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            shown,
            vec!["⚡ Сценарий «Наушники»: подключено звуковое устройство"]
        );
        assert!(events.iter().any(|e| matches!(
            e,
            Event::AssistantText { text, .. } if text == "Сработал мой сценарий. Выполни по шагам: Включи музыку"
        )));
        // A task is a local turn, wherever the last message came from.
        assert_eq!(s.origin(), Origin::Local);

        // An ordinary task shows what it sends.
        let mut rx = bus.subscribe();
        s.submit_task("Проверь почту");
        tokio::time::sleep(Duration::from_millis(20)).await;
        wait_idle(&state).await;
        let events: Vec<Event> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert!(events.contains(&Event::UserText {
            text: "Проверь почту".into()
        }));
        assert!(events
            .iter()
            .any(|e| matches!(e, Event::AssistantText { text, .. } if text == "Проверь почту")));
    }

    #[tokio::test]
    async fn a_task_queued_behind_a_telegram_turn_does_not_take_its_origin() {
        let (s, _bus, state) = session();
        assert_eq!(
            s.submit_from("который час", Origin::Telegram),
            Submitted::Started
        );
        wait_pending(&s).await;
        let first = s.confirms.pending().unwrap().id;
        assert_eq!(s.origin(), Origin::Telegram);
        // A scenario fires while the Telegram turn waits for its answer.
        s.submit_task_as("⚡ Сценарий «Ушёл»", "Сработал мой сценарий");
        tokio::time::sleep(Duration::from_millis(20)).await;
        // The rest of the Telegram turn still goes to the phone.
        assert_eq!(s.origin(), Origin::Telegram);
        assert_eq!(s.confirms.pending().unwrap().id, first);
        s.question_shown(first, Origin::Telegram);
        s.confirms
            .answer(first, Answer::Once, DecidedBy::Telegram)
            .unwrap();
        // The scenario starts when that turn has ended: its question is local.
        for _ in 0..1000 {
            if s.confirms.pending().is_some_and(|p| p.id != first) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        let second = s.confirms.pending().expect("the scenario asks").id;
        assert_ne!(second, first);
        assert_eq!(s.origin(), Origin::Local);
        s.confirms
            .answer(second, Answer::Once, DecidedBy::Chat)
            .unwrap();
        tokio::time::sleep(Duration::from_millis(5)).await;
        wait_idle(&state).await;
    }

    /// Thinks for a while, then answers with the text of the last message.
    struct SlowEcho;

    #[async_trait]
    impl LlmProvider for SlowEcho {
        fn name(&self) -> &str {
            "fake"
        }
        async fn stream(&self, req: LlmRequest) -> Result<LlmStream, LlmError> {
            tokio::time::sleep(Duration::from_millis(80)).await;
            let last = req.messages.last().unwrap().content.clone();
            Ok(futures::stream::iter(vec![Ok(LlmChunk::Text(last))]).boxed())
        }
    }

    #[tokio::test]
    async fn a_telegram_message_behind_a_scenario_takes_the_origin_only_at_its_turn() {
        let bus = EventBus::new(64);
        let state = StateHandle::new(bus.clone());
        let db = Arc::new(Db::open_in_memory().unwrap());
        let confirms = Confirmations::new(bus.clone(), state.clone());
        let gate: Arc<dyn Gate> = Arc::new(PolicyGate::new(
            RuleStore::new(db.clone()),
            AuditLog::new(db),
            confirms.clone(),
        ));
        let agent = Arc::new(Agent::new(
            Arc::new(SlowEcho),
            Arc::new(ToolRegistry::new()),
            gate,
            bus.clone(),
            state.clone(),
            "s".into(),
        ));
        let s = Session::new(agent, confirms, bus.clone());
        let mut rx = bus.subscribe();
        s.submit_task_as("⚡ Сценарий «Наушники»", "Сработал мой сценарий");
        tokio::time::sleep(Duration::from_millis(20)).await;
        // The scenario is thinking; no question is open.
        assert_eq!(
            s.submit_from("привет", Origin::Telegram),
            Submitted::Started
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
        // The message waits: a question of the scenario would stay on the computer.
        assert_eq!(s.origin(), Origin::Local);
        let mut replies = Vec::new();
        for _ in 0..2000 {
            while let Ok(e) = rx.try_recv() {
                if let Event::AssistantText { text, .. } = e {
                    replies.push(text);
                }
            }
            if replies.len() == 2 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        assert_eq!(replies, vec!["Сработал мой сценарий", "привет"]);
        // Its own turn goes back to the phone.
        assert_eq!(s.origin(), Origin::Telegram);
    }

    #[tokio::test]
    async fn stop_drops_a_task_that_waits_for_its_turn() {
        let (s, bus, state) = session();
        s.submit("который час");
        wait_pending(&s).await;
        let mut rx = bus.subscribe();
        s.submit_task_as("⚡ Сценарий «Ушёл»", "Сработал мой сценарий");
        s.stop();
        tokio::time::sleep(Duration::from_millis(30)).await;
        wait_idle(&state).await;
        // The queued scenario asked nothing and answered nothing.
        assert!(s.confirms.pending().is_none());
        let events: Vec<Event> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert!(!events
            .iter()
            .any(|e| matches!(e, Event::AssistantText { .. })));
    }

    fn drain(rx: &mut tokio::sync::broadcast::Receiver<Event>) -> Vec<Event> {
        std::iter::from_fn(|| rx.try_recv().ok()).collect()
    }

    fn remark_of(events: &[Event], kind: &str) -> Option<String> {
        events.iter().find_map(|e| match e {
            Event::Remark { text, kind: k } if k == kind => Some(text.clone()),
            _ => None,
        })
    }

    #[tokio::test]
    async fn a_full_stop_ends_the_turn_denies_the_question_and_pauses() {
        let (s, bus, state) = session();
        s.submit("который час");
        wait_pending(&s).await;
        let mut rx = bus.subscribe();
        let report = s.full_stop(
            StopReport {
                speech: true,
                ..Default::default()
            },
            None,
            true,
        );
        assert!(
            report.reply && report.confirm && report.speech,
            "{report:?}"
        );
        assert!(s.confirms.pending().is_none());
        assert!(s.pause().is_on());
        wait_idle(&state).await;
        let events = drain(&mut rx);
        assert!(events.contains(&Event::PauseChanged {
            paused: true,
            sleeping: false
        }));
        assert_eq!(remark_of(&events, REMARK_STOP), Some(report.line(true)));
        // A second stop during the pause changes nothing about it.
        let mut rx = bus.subscribe();
        s.full_stop(StopReport::default(), None, true);
        assert!(!drain(&mut rx).contains(&Event::PauseChanged {
            paused: true,
            sleeping: false
        }));
    }

    #[tokio::test]
    async fn a_full_stop_stops_every_background_job() {
        let (s, bus, _state) = session();
        let jobs = crate::bgjobs::JobBoard::new(bus.clone());
        let live = jobs
            .submit(
                crate::bgjobs::JobSpec::live("screen_record", "rec", Duration::from_secs(5)),
                Box::new(|ctx: crate::bgjobs::JobCtx| {
                    Box::pin(async move {
                        ctx.cancel.cancelled().await;
                        Ok(crate::tools::ToolOutput::new("Запись сохранена."))
                    })
                }),
            )
            .unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
        let report = s.full_stop(StopReport::default(), Some(&jobs), true);
        assert!(report.recording);
        assert_eq!(report.jobs, 0);
        let ended = jobs
            .wait(live.job.id, Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(ended.state, crate::bgjobs::JobState::Done);
    }

    #[tokio::test]
    async fn a_stop_without_the_pause_says_nothing_when_nothing_ran() {
        let (s, bus, _state) = session();
        let mut rx = bus.subscribe();
        let report = s.full_stop(StopReport::default(), None, false);
        assert!(report.is_empty());
        assert!(!s.pause().is_on());
        assert!(drain(&mut rx).is_empty());
    }

    #[tokio::test]
    async fn during_the_pause_tasks_start_nothing_and_a_message_ends_it() {
        let (s, bus, state) = session();
        s.full_stop(StopReport::default(), None, true);
        let mut rx = bus.subscribe();
        s.submit_task("полить цветы");
        s.submit_task_as("⚡ Сценарий «Наушники»", "Сработал мой сценарий");
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(drain(&mut rx).is_empty(), "nothing started");
        assert!(s.pause().is_on());

        assert_eq!(
            s.submit_from("привет", Origin::Telegram),
            Submitted::Started
        );
        assert!(!s.pause().is_on());
        let events = drain(&mut rx);
        assert_eq!(
            events.first(),
            Some(&Event::PauseChanged {
                paused: false,
                sleeping: false
            })
        );
        let line = remark_of(&events, REMARK_PAUSE).expect("the line of what was skipped");
        assert!(line.contains("«полить цветы»"), "{line}");
        assert!(line.contains("«⚡ Сценарий «Наушники»»"), "{line}");
        s.stop();
        wait_idle(&state).await;
    }

    #[tokio::test]
    async fn a_pause_that_skipped_nothing_ends_without_a_line() {
        let (s, bus, _state) = session();
        let mut rx = bus.subscribe();
        // No pause: being addressed changes nothing.
        s.addressed("test");
        assert!(drain(&mut rx).is_empty());
        s.full_stop(StopReport::default(), None, true);
        let mut rx = bus.subscribe();
        s.addressed("test");
        assert_eq!(
            drain(&mut rx),
            vec![Event::PauseChanged {
                paused: false,
                sleeping: false
            }]
        );
    }

    #[tokio::test]
    async fn a_direct_turn_and_a_voice_message_end_the_pause() {
        let (s, _bus, state) = session();
        s.full_stop(StopReport::default(), None, true);
        s.submit_direct("вопрос про экран", async {
            Ok("ответ".to_string())
        });
        assert!(!s.pause().is_on());
        tokio::time::sleep(Duration::from_millis(20)).await;
        wait_idle(&state).await;
        s.full_stop(StopReport::default(), None, true);
        assert!(s.submit_new_from("голосовое", Origin::Telegram).is_some());
        assert!(!s.pause().is_on());
        s.stop();
    }

    #[tokio::test]
    async fn stop_denies_open_question() {
        let (s, _bus, state) = session();
        s.submit("который час");
        wait_pending(&s).await;
        s.stop();
        wait_idle(&state).await;
        assert!(s.confirms.pending().is_none());
    }

    #[tokio::test]
    async fn a_question_of_this_computer_is_not_answered_from_telegram_before_it_is_shown_there() {
        let (s, bus, state) = session();
        // A turn of this computer: a scenario, a scheduled task or the chat.
        s.submit_task("check the time");
        wait_pending(&s).await;
        let id = s.confirms.pending().unwrap().id;
        assert_eq!(s.origin(), Origin::Local);
        assert!(s.question_unseen(Origin::Telegram));
        // The computer itself and the microphone at it see every question.
        assert!(!s.question_unseen(Origin::Local));
        assert!(!s.question_unseen(Origin::Voice));

        let mut rx = bus.subscribe();
        // Whatever is typed in Telegram: an answer in either language, a
        // permanent one, or something else.
        for typed in ["yes", "always allow", "no", "what is open?"] {
            assert_eq!(
                s.submit_from(typed, Origin::Telegram),
                Submitted::Unseen,
                "{typed}"
            );
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(rx.try_recv().is_err(), "nothing may reach the bus");
        assert_eq!(s.confirms.pending().unwrap().id, id, "the question stays");
        assert_eq!(s.origin(), Origin::Local, "the turn stays here");

        // Another question was shown, not this one: nothing changes.
        s.question_shown(id + 1, Origin::Telegram);
        assert!(s.question_unseen(Origin::Telegram));
        // The card went to the phone: the turn goes on there and the next
        // message answers.
        s.question_shown(id, Origin::Telegram);
        assert_eq!(s.origin(), Origin::Telegram);
        assert!(!s.question_unseen(Origin::Telegram));
        assert_eq!(s.submit_from("yes", Origin::Telegram), Submitted::Answered);
        tokio::time::sleep(Duration::from_millis(5)).await;
        wait_idle(&state).await;
        let events: Vec<Event> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert!(events.iter().any(|e| matches!(
            e,
            Event::ConfirmResolved {
                answer: Answer::Once,
                by: DecidedBy::Telegram,
                ..
            }
        )));
        // No question is open: nothing is unseen, and nothing can be marked.
        assert!(!s.question_unseen(Origin::Telegram));
        *s.origin.lock() = Origin::Local;
        s.question_shown(id, Origin::Telegram);
        assert_eq!(s.origin(), Origin::Local);
    }

    #[tokio::test]
    async fn a_telegram_question_must_be_delivered_before_a_reply() {
        let (s, _bus, state) = session();
        assert_eq!(
            s.submit_from("check the time", Origin::Telegram),
            Submitted::Started
        );
        wait_pending(&s).await;
        assert!(s.question_unseen(Origin::Telegram));
        assert_eq!(s.submit_from("yes", Origin::Telegram), Submitted::Unseen);
        s.question_shown(s.confirms.pending().unwrap().id, Origin::Telegram);
        assert!(!s.question_unseen(Origin::Telegram));
        assert_eq!(s.submit_from("yes", Origin::Telegram), Submitted::Answered);
        tokio::time::sleep(Duration::from_millis(5)).await;
        wait_idle(&state).await;
    }

    #[tokio::test]
    async fn text_that_was_not_typed_never_answers_a_question() {
        let (s, bus, state) = session();
        assert_eq!(s.submit("который час"), Submitted::Started);
        wait_pending(&s).await;
        let id = s.confirms.pending().unwrap().id;
        assert_eq!(s.origin(), Origin::Local);
        let mut rx = bus.subscribe();
        // A recognised «да» is not a yes, and neither is anything else.
        for heard in ["да", "Да.", "разреши всегда", "нет", "а погода?"]
        {
            assert_eq!(s.submit_new_from(heard, Origin::Telegram), None, "{heard}");
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(rx.try_recv().is_err(), "nothing may reach the bus");
        assert_eq!(s.confirms.pending().unwrap().id, id, "the question stays");
        assert_eq!(s.origin(), Origin::Local, "the origin stays");
        // Empty text is empty whether or not a question is open.
        assert_eq!(
            s.submit_new_from("  ", Origin::Telegram),
            Some(Submitted::Empty)
        );
        assert_eq!(s.origin(), Origin::Local);
        s.stop();
        wait_idle(&state).await;
    }

    #[tokio::test]
    async fn a_stop_token_tells_of_the_next_stop_only() {
        let (s, _bus, _state) = session();
        let before = s.stop_token();
        assert!(!before.is_cancelled());
        s.stop();
        assert!(before.is_cancelled(), "a stop that came after it was taken");
        let after = s.stop_token();
        assert!(!after.is_cancelled(), "a stop that came before is not told");
        s.stop();
        assert!(after.is_cancelled());
    }

    #[tokio::test]
    async fn text_that_was_not_typed_starts_a_turn_and_runs_a_command() {
        let bus = EventBus::new(64);
        let state = StateHandle::new(bus.clone());
        let db = Arc::new(Db::open_in_memory().unwrap());
        let confirms = Confirmations::new(bus.clone(), state.clone());
        let gate: Arc<dyn Gate> = Arc::new(PolicyGate::new(
            RuleStore::new(db.clone()),
            AuditLog::new(db.clone()),
            confirms.clone(),
        ));
        let agent = Arc::new(Agent::new(
            Arc::new(EchoLast),
            Arc::new(ToolRegistry::new()),
            gate,
            bus.clone(),
            state.clone(),
            "s".into(),
        ));
        let s = Session::new(agent, confirms, bus.clone());
        let store = CommandStore::new(db);
        store.save("Отбой", "Выключи звук").unwrap();
        s.set_commands(store);
        let mut rx = bus.subscribe();
        assert_eq!(
            s.submit_new_from(" Отбой. ", Origin::Telegram),
            Some(Submitted::Started)
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
        wait_idle(&state).await;
        // The origin is taken when the turn starts, not when it is queued.
        assert_eq!(s.origin(), Origin::Telegram);
        let events: Vec<Event> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert!(events.contains(&Event::UserText {
            text: "Отбой.".into()
        }));
        assert!(events.iter().any(
            |e| matches!(e, Event::AssistantText { text, .. } if text.ends_with("Выключи звук"))
        ));
    }

    async fn wait_state(state: &StateHandle, want: AssistantState) {
        for _ in 0..1000 {
            if state.get() == want {
                return;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        panic!("state {want:?} never came");
    }

    #[tokio::test]
    async fn direct_turn_during_a_question_gets_the_hint_and_is_not_run() {
        let (s, bus, _state) = session();
        s.submit("который час");
        wait_pending(&s).await;
        let mut rx = bus.subscribe();
        // What unrelated text gets while the question is open: the same hint.
        assert_eq!(s.submit("а погода?"), Submitted::Hinted);
        let polled = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = polled.clone();
        let got = s.submit_direct("вопрос про окно", async move {
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
            Ok("ответ".to_string())
        });
        assert_eq!(got, Submitted::Hinted);
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(!polled.load(std::sync::atomic::Ordering::SeqCst));
        assert!(s.confirms.pending().is_some());
        let events: Vec<Event> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        let said: Vec<&String> = events
            .iter()
            .filter_map(|e| match e {
                Event::AssistantText { text, .. } => Some(text),
                _ => None,
            })
            .collect();
        assert_eq!(said.len(), 2, "{said:?}");
        assert_eq!(said[0], said[1]);
        // The direct turn itself never reached the chat.
        assert!(!events
            .iter()
            .any(|e| matches!(e, Event::UserText { text } if text.contains("окно"))));
        s.stop();
    }

    #[tokio::test]
    async fn direct_turn_answers_on_this_computer() {
        let (s, bus, state) = session();
        *s.origin.lock() = Origin::Telegram;
        let mut rx = bus.subscribe();
        assert_eq!(
            s.submit_direct("  ", async { Ok("ответ".to_string()) }),
            Submitted::Empty
        );
        assert_eq!(s.origin(), Origin::Telegram);
        assert_eq!(
            s.submit_direct(" вопрос про окно ", async {
                Ok("ответ".to_string())
            }),
            Submitted::Started
        );
        let mut events = Vec::new();
        let reply = Event::AssistantText {
            text: "ответ".into(),
            spoken: None,
        };
        tokio::time::timeout(Duration::from_secs(5), async {
            while !events.contains(&reply) {
                events.push(rx.recv().await.unwrap());
            }
        })
        .await
        .expect("no reply");
        assert_eq!(
            events[0],
            Event::UserText {
                text: "вопрос про окно".into()
            }
        );
        assert!(
            events
                .iter()
                .any(|event| matches!(event, Event::OrderUpdated { order }
            if order.title == "вопрос про окно" && order.phase == crate::work_order::Phase::Doing))
        );
        wait_idle(&state).await;
        // The reply must not go to Telegram.
        assert_eq!(s.origin(), Origin::Local);
        assert_eq!(s.agent.history().len(), 2);
    }

    #[tokio::test]
    async fn direct_turn_takes_the_origin_only_when_it_begins() {
        let (s, _bus, state) = session();
        // A turn is running: it holds the turn until it is let go.
        let gate = Arc::new(tokio::sync::Notify::new());
        let open = gate.clone();
        assert_eq!(
            s.submit_direct("первый вопрос", async move {
                open.notified().await;
                Ok("первый ответ".to_string())
            }),
            Submitted::Started
        );
        wait_state(&state, AssistantState::Thinking).await;
        // As if that turn had come from Telegram: its questions go to the phone.
        *s.origin.lock() = Origin::Telegram;
        assert_eq!(
            s.submit_direct("второй вопрос", async {
                Ok("второй ответ".to_string())
            }),
            Submitted::Started
        );
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert_eq!(
            s.origin(),
            Origin::Telegram,
            "a waiting direct turn must not take the running turn's origin"
        );
        gate.notify_one();
        for _ in 0..1000 {
            if s.agent.history().len() == 4 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        assert_eq!(s.agent.history().len(), 4);
        assert_eq!(s.origin(), Origin::Local);
        wait_idle(&state).await;
    }

    #[tokio::test]
    async fn stop_cancels_a_direct_turn() {
        let (s, bus, state) = session();
        let mut rx = bus.subscribe();
        assert_eq!(
            s.submit_direct("вопрос", std::future::pending::<Result<String, String>>()),
            Submitted::Started
        );
        wait_state(&state, AssistantState::Thinking).await;
        s.stop();
        wait_idle(&state).await;
        let events: Vec<Event> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert!(!events
            .iter()
            .any(|e| matches!(e, Event::AssistantText { .. } | Event::Error { .. })));
        assert!(s.agent.history().is_empty());

        // The next one runs: «Стоп» ended only the turn that was running.
        assert_eq!(
            s.submit_direct("ещё вопрос", async {
                Ok("ответ".to_string())
            }),
            Submitted::Started
        );
        for _ in 0..1000 {
            if s.agent.history().len() == 2 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        assert_eq!(s.agent.history().len(), 2);
        wait_idle(&state).await;
    }

    /// Fails the test when asked: a quick command must not reach the model.
    struct NoModel;

    #[async_trait]
    impl LlmProvider for NoModel {
        fn name(&self) -> &str {
            "no-model"
        }
        async fn stream(&self, _req: LlmRequest) -> Result<LlmStream, LlmError> {
            panic!("the model was asked");
        }
    }

    /// Stands for the volume of Windows: remembers what it was asked.
    struct FakeVolume(Arc<Mutex<Vec<serde_json::Value>>>);

    #[async_trait]
    impl crate::tools::Tool for FakeVolume {
        fn spec(&self) -> crate::llm::ToolSpec {
            crate::tools::spec(
                "volume",
                "громкость",
                serde_json::json!({"type": "object", "properties": {}}),
            )
        }
        fn assess(
            &self,
            _args: &serde_json::Value,
        ) -> Result<crate::tools::Assessment, crate::tools::ToolError> {
            Ok(crate::tools::Assessment::new(
                crate::tools::RiskLevel::Low,
                "Сделать тише",
                "громкость Windows",
                "легко вернуть как было",
            ))
        }
        async fn run(
            &self,
            args: serde_json::Value,
            _a: crate::gate::Approval,
            _c: CancellationToken,
        ) -> Result<crate::tools::ToolOutput, crate::tools::ToolError> {
            self.0.lock().push(args);
            Ok(crate::tools::ToolOutput::new("Громкость 40% (была 50%).")
                .with_data(serde_json::json!({"kind": "volume", "level": 40, "was": 50})))
        }
    }

    fn quick_session(
        quick_on: bool,
        provider: Arc<dyn LlmProvider>,
    ) -> (
        Arc<Session>,
        EventBus,
        StateHandle,
        Arc<Mutex<Vec<serde_json::Value>>>,
    ) {
        let bus = EventBus::new(256);
        let state = StateHandle::new(bus.clone());
        let db = Arc::new(Db::open_in_memory().unwrap());
        let confirms = Confirmations::new(bus.clone(), state.clone());
        let gate: Arc<dyn Gate> = Arc::new(PolicyGate::new(
            RuleStore::new(db.clone()),
            AuditLog::new(db),
            confirms.clone(),
        ));
        let calls = Arc::new(Mutex::new(Vec::new()));
        let mut reg = ToolRegistry::new();
        reg.register(Arc::new(FakeVolume(calls.clone())));
        let agent = Arc::new(Agent::new(
            provider,
            Arc::new(reg),
            gate,
            bus.clone(),
            state.clone(),
            "s".into(),
        ));
        let s = Session::new(agent, confirms, bus.clone());
        s.set_quick(Arc::new(move || QuickSetup {
            enabled: quick_on,
            names: vec!["Мика".into()],
        }));
        (s, bus, state, calls)
    }

    #[tokio::test]
    async fn voice_delivery_without_a_verified_chat_never_becomes_a_text_send() {
        for enabled in [true, false] {
            let (s, bus, _, calls) = quick_session(enabled, Arc::new(NoModel));
            let mut rx = bus.subscribe();
            for request in [
                "Отправь Ивану голосовое сообщение от своего лица",
                "Отправь Ивану голосовое сообщение с твоим голосом с содержанием \"Привет, я на связи!\"",
                "Мика, пошли голосовуху Даше",
                "Разрешаю. Голосовое нужно",
                "Голосовое нужно",
            ] {
                assert_eq!(s.submit(request), Submitted::Hinted, "{request}");
                assert_eq!(s.capture_voice().submit(request), Submitted::Hinted);
                assert!(s.orders.active().is_empty());
                assert!(s.confirms.pending().is_none());
            }
            assert!(calls.lock().is_empty());
            assert!(!drain(&mut rx)
                .iter()
                .any(|e| matches!(e, Event::ToolStarted { .. })));
            for ordinary in [
                "Как отправить голосовое сообщение?",
                "Как отправить голосовое в Telegram?",
                "Можно ли отправить голосовое в Telegram?",
                "Расскажи, как записать голосовое в Телеграме",
                "Запиши заметку о том, как отправить голосовое сообщение в Telegram",
                "Отправь Ивану текст «Как записать голосовое в Telegram?»",
                "Запиши заметку о том, как отправить голосовое сообщение",
                "Отправь Ивану текст «Как записать голосовое?»",
                "Какое голосовое сообщение мне пришло?",
            ] {
                assert!(!s.local_hint(ordinary, Origin::Local), "{ordinary}");
            }
        }
    }

    #[tokio::test]
    async fn unclear_local_voice_memo_never_reaches_a_model_or_a_chat() {
        let (s, bus, _, calls) = quick_session(true, Arc::new(NoModel));
        let mut rx = bus.subscribe();
        for text in [
            "В Telegram без поиска найди Нину Орлову и отправь ей голосовое",
            "В Телеграме без поиска запиши Нине Орловой голосовое Привет, я уже рядом",
            "В Telegram без поиска найди Нину Орлову и отправь ей голосовое со словами Я рядом, но не отправляй",
            "В Telegram без поиска найди Нину Орлову и отправь ей голосовое «В семь",
            "В Telegram без поиска найди Нину Орлову и не отправляй ей голосовое со словами Я рядом",
            "В Telegram без поиска найди Нину Орлову и отправь ей голосовое «Привет»?",
        ]{
            assert_eq!(s.capture_voice().submit(text),Submitted::Hinted,"{text}");
            assert_eq!(s.submit_new_from(text,Origin::Local),Some(Submitted::Hinted));
            assert!(s.orders.active().is_empty());
        }
        assert!(calls.lock().is_empty());
        assert!(drain(&mut rx)
            .iter()
            .all(|e| !matches!(e, Event::ToolStarted { .. })));
    }

    #[tokio::test]
    async fn voice_timer_with_a_clock_reading_needs_units_before_any_action() {
        // A recording of "двадцать пять минут" can become "2:50". Neither
        // a local timer nor a model should guess which unit was intended.
        for enabled in [true, false] {
            let (s, bus, _, calls) = quick_session(enabled, Arc::new(NoModel));
            let mut rx = bus.subscribe();
            let ru = "Мика, поставь таймер на 2:50.";
            let en = "Set a timer for 2:50, please.";
            assert!(!s.local_hint(ru, Origin::Local));
            assert!(!s.local_hint(en, Origin::Telegram));
            assert_eq!(s.capture_voice().submit(ru), Submitted::Hinted);
            assert_eq!(
                s.submit_new_from(en, Origin::Voice),
                Some(Submitted::Hinted)
            );
            let events = drain(&mut rx);
            assert_eq!(
                events
                    .iter()
                    .filter(|e| matches!(e, Event::AssistantText { .. }))
                    .count(),
                2
            );
            assert!(!events
                .iter()
                .any(|e| matches!(e, Event::ToolStarted { .. })));
            assert!(calls.lock().is_empty());
            assert!(s.confirms.pending().is_none());
            assert!(s.orders.active().is_empty());
        }
    }

    #[tokio::test]
    async fn uncertain_scroll_is_not_forwarded_to_a_model_or_a_tool() {
        let (s, bus, _, calls) = quick_session(true, Arc::new(NoModel));
        let mut rx = bus.subscribe();
        let cases = [
            "Мика, прокрути область два в эх",
            "Прокрути здесь вверх на два штага.",
            "Не прокрути список 2 вниз.",
            "Не прокрути с 52 вниз.",
            "В окне написано «Прокрути здесь вниз».",
            "Прокрути список 2 вниз и нажми один.",
            "Scroll area three back and click here",
        ];
        for text in cases {
            assert_eq!(
                s.submit_from(text, Origin::Voice),
                Submitted::Hinted,
                "{text}"
            );
            assert_eq!(
                s.submit_new_from(text, Origin::Local),
                Some(Submitted::Hinted)
            );
            assert!(s.confirms.pending().is_none());
        }
        let events = drain(&mut rx);
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, Event::AssistantText { .. }))
                .count(),
            cases.len() * 2
        );
        assert!(events
            .iter()
            .all(|e| !matches!(e, Event::ToolStarted { .. })));
        assert!(calls.lock().is_empty());
        assert!(s.orders.active().is_empty());
    }

    #[tokio::test]
    async fn a_quick_command_goes_through_the_policy_and_never_asks_the_model() {
        let (s, bus, state, calls) = quick_session(true, Arc::new(NoModel));
        let mut rx = bus.subscribe();
        assert_eq!(s.submit("Мика, тише!"), Submitted::Started);
        // The policy asks about the first call of the tool, as for the model.
        wait_pending(&s).await;
        assert!(calls.lock().is_empty(), "nothing runs before the answer");
        assert_eq!(s.submit("да"), Submitted::Answered);
        tokio::time::sleep(Duration::from_millis(5)).await;
        wait_idle(&state).await;
        assert_eq!(*calls.lock(), vec![serde_json::json!({"action": "down"})]);
        let events = drain(&mut rx);
        assert!(events.contains(&Event::UserText {
            text: "Мика, тише!".into()
        }));
        assert!(events
            .iter()
            .any(|e| matches!(e, Event::ToolStarted { name, .. } if name == "volume")));
        assert!(events
            .iter()
            .any(|e| matches!(e, Event::ToolFinished { name, ok: true, .. } if name == "volume")));
        assert!(events.contains(&Event::AssistantText {
            text: "Громкость 40 %.".into(),
            spoken: None
        }));
        // The pair joins the history: the model knows what was done.
        let history = s.agent.history();
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].content, "Мика, тише!");
        assert_eq!(history[1].content, "Громкость 40 %.");
        assert_eq!(
            s.orders.history().last().unwrap().phase,
            crate::work_order::Phase::Completed
        );
    }

    #[tokio::test]
    async fn a_refused_quick_command_does_nothing() {
        let (s, bus, state, calls) = quick_session(true, Arc::new(NoModel));
        let mut rx = bus.subscribe();
        assert_eq!(s.submit("громче"), Submitted::Started);
        wait_pending(&s).await;
        assert_eq!(s.submit("нет"), Submitted::Answered);
        tokio::time::sleep(Duration::from_millis(5)).await;
        wait_idle(&state).await;
        assert!(calls.lock().is_empty(), "a refused action never runs");
        assert_eq!(
            s.orders.history().last().unwrap().phase,
            crate::work_order::Phase::Failed
        );
        let events = drain(&mut rx);
        assert!(events.iter().any(|e| matches!(
            e,
            Event::AssistantText { text, .. } if text.starts_with("Действие не выполнено")
        )));
    }

    #[tokio::test]
    async fn a_quick_command_queued_behind_a_stopped_reply_never_starts() {
        let (s, bus, state, calls) = quick_session(true, Arc::new(SlowEcho));
        let mut rx = bus.subscribe();
        assert_eq!(s.submit("расскажи сказку"), Submitted::Started);
        wait_state(&state, AssistantState::Thinking).await;
        assert_eq!(s.submit("громче"), Submitted::Started);
        tokio::time::sleep(Duration::from_millis(10)).await;
        s.stop();
        tokio::time::sleep(Duration::from_millis(150)).await;
        wait_idle(&state).await;
        assert!(calls.lock().is_empty());
        assert!(s.confirms.pending().is_none(), "nothing asks about it");
        let events = drain(&mut rx);
        assert!(!events.contains(&Event::UserText {
            text: "громче".into()
        }));
        assert!(!events
            .iter()
            .any(|e| matches!(e, Event::ToolStarted { .. })));
        assert_eq!(s.agent.history().len(), 1, "only the stopped request");
    }

    #[tokio::test]
    async fn a_message_queued_before_a_switch_never_lands_in_the_new_conversation() {
        let bus = EventBus::new(256);
        let state = StateHandle::new(bus.clone());
        let db = Arc::new(Db::open_in_memory().unwrap());
        let confirms = Confirmations::new(bus.clone(), state.clone());
        let gate: Arc<dyn Gate> = Arc::new(PolicyGate::new(
            RuleStore::new(db.clone()),
            AuditLog::new(db.clone()),
            confirms.clone(),
        ));
        let agent = Agent::new(
            Arc::new(SlowEcho),
            Arc::new(ToolRegistry::new()),
            gate,
            bus.clone(),
            state.clone(),
            "s".into(),
        )
        .with_store(db.clone(), "first");
        let s = Session::new(Arc::new(agent), confirms, bus.clone());
        let mut rx = bus.subscribe();
        assert_eq!(s.submit("первое"), Submitted::Started);
        wait_state(&state, AssistantState::Thinking).await;
        assert_eq!(s.submit("второе"), Submitted::Started);
        tokio::time::sleep(Duration::from_millis(10)).await;
        // What the list of conversations does: a stop, then the switch.
        s.stop();
        s.agent.switch_conversation("second").await.unwrap();
        tokio::time::sleep(Duration::from_millis(150)).await;
        wait_idle(&state).await;
        assert!(db.load_messages("second").unwrap().is_empty());
        assert!(s.agent.history().is_empty());
        assert!(!drain(&mut rx).contains(&Event::UserText {
            text: "второе".into()
        }));
    }

    #[tokio::test]
    async fn with_the_switch_off_a_quick_phrase_goes_to_the_model() {
        let (s, bus, state, calls) = quick_session(false, Arc::new(EchoLast));
        let mut rx = bus.subscribe();
        assert_eq!(s.submit("тише"), Submitted::Started);
        tokio::time::sleep(Duration::from_millis(20)).await;
        wait_idle(&state).await;
        assert!(calls.lock().is_empty());
        assert!(drain(&mut rx).contains(&Event::AssistantText {
            text: "тише".into(),
            spoken: None
        }));
    }

    fn note_file() -> crate::llm::Attachment {
        crate::llm::Attachment {
            kind: crate::llm::AttachmentKind::Text,
            name: "заметки.txt".into(),
            path: "c/1.txt".into(),
            description: None,
        }
    }

    #[tokio::test]
    async fn a_message_with_attachments_is_never_a_quick_command() {
        let (s, bus, state, calls) = quick_session(true, Arc::new(EchoLast));
        let mut rx = bus.subscribe();
        assert_eq!(
            s.submit_with_attachments("тише", vec![note_file()]),
            Submitted::Started
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
        wait_idle(&state).await;
        assert!(calls.lock().is_empty(), "the quick command did not run");
        let events = drain(&mut rx);
        assert!(events.contains(&Event::UserAttachments {
            items: vec![crate::attach::AttachmentCard {
                kind: crate::llm::AttachmentKind::Text,
                name: "заметки.txt".into(),
            }]
        }));
        // The model got the message with the line of the file.
        assert!(events.iter().any(|e| matches!(
            e,
            Event::AssistantText { text, .. } if text.starts_with("тише\n\n[файл: заметки.txt")
        )));
        // The history keeps the file with the message.
        assert_eq!(s.agent.history()[0].attachments, vec![note_file()]);
        // «Усни» with a file is not the sleep either.
        assert_eq!(
            s.submit_with_attachments("усни", vec![note_file()]),
            Submitted::Started
        );
        assert!(!s.pause().is_sleeping());
        wait_idle(&state).await;
    }

    #[tokio::test]
    async fn a_message_with_attachments_never_answers_a_question() {
        let (s, _bus, _state, calls) = quick_session(true, Arc::new(NoModel));
        assert_eq!(s.submit("тише"), Submitted::Started);
        wait_pending(&s).await;
        assert_eq!(
            s.submit_with_attachments("да", vec![note_file()]),
            Submitted::Hinted
        );
        assert!(s.confirms.pending().is_some(), "the question is still open");
        assert!(calls.lock().is_empty());
        s.stop();
    }

    #[tokio::test]
    async fn sleep_ends_a_reply_but_keeps_a_task_and_the_jobs() {
        let (s, bus, state) = slow_session();
        // A plain reply is being made: «усни» ends it.
        assert_eq!(s.submit("расскажи сказку"), Submitted::Started);
        wait_state(&state, AssistantState::Thinking).await;
        let mut rx = bus.subscribe();
        assert!(s.sleep(None));
        assert!(s.pause().is_sleeping());
        wait_idle(&state).await;
        tokio::time::sleep(Duration::from_millis(120)).await;
        let events = drain(&mut rx);
        assert!(!events
            .iter()
            .any(|e| matches!(e, Event::AssistantText { .. })));
        assert!(events.contains(&Event::PauseChanged {
            paused: true,
            sleeping: true
        }));
        assert_eq!(
            remark_of(&events, REMARK_SLEEP).as_deref(),
            Some("Сплю. Позови по имени.")
        );
        // Asleep again: nothing changes.
        assert!(!s.sleep(None));
        s.addressed("test");

        // A task with a plan runs, and a background job: both go on.
        let board = crate::task::TaskBoard::new(bus.clone());
        s.agent.set_task_board(board.clone());
        let jobs = crate::bgjobs::JobBoard::new(bus.clone());
        let job = jobs
            .submit(
                crate::bgjobs::JobSpec::live("screen_record", "rec", Duration::from_secs(5)),
                Box::new(|ctx: crate::bgjobs::JobCtx| {
                    Box::pin(async move {
                        ctx.cancel.cancelled().await;
                        Ok(crate::tools::ToolOutput::new("Запись сохранена."))
                    })
                }),
            )
            .unwrap();
        assert_eq!(s.submit("сделай отчёт"), Submitted::Started);
        wait_state(&state, AssistantState::Thinking).await;
        board.plan("Отчёт", vec!["собрать".into()]).unwrap();
        let mut rx = bus.subscribe();
        assert_eq!(s.submit("усни"), Submitted::Asleep);
        assert!(s.pause().is_sleeping());
        let mut replies = Vec::new();
        for _ in 0..2000 {
            while let Ok(e) = rx.try_recv() {
                if let Event::AssistantText { text, .. } = e {
                    replies.push(text);
                }
            }
            if !replies.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        assert!(!replies.is_empty(), "the task went on to its reply");
        assert!(
            jobs.active().iter().any(|j| j.id == job.job.id),
            "the job still runs"
        );
        // The request and her line are in the history for the model.
        assert!(s
            .agent
            .history()
            .iter()
            .any(|m| m.content == "Сплю. Позови по имени."));
        jobs.stop_all();
        wait_idle(&state).await;
    }

    #[tokio::test]
    async fn being_addressed_wakes_her_and_lists_what_the_sleep_skipped() {
        let (s, bus, state) = session();
        let mut rx = bus.subscribe();
        assert_eq!(s.submit_from("Усни.", Origin::Telegram), Submitted::Asleep);
        let events = drain(&mut rx);
        assert!(events.contains(&Event::UserText {
            text: "Усни.".into()
        }));
        s.submit_task("полить цветы");
        tokio::time::sleep(Duration::from_millis(20)).await;
        // «Усни» again does not wake her.
        assert_eq!(
            s.submit_new_from("спи", Origin::Telegram),
            Some(Submitted::Asleep)
        );
        assert!(s.pause().is_sleeping());
        let mut rx = bus.subscribe();
        assert_eq!(s.submit_from("привет", Origin::Local), Submitted::Started);
        assert!(!s.pause().is_on());
        let events = drain(&mut rx);
        assert_eq!(
            events.first(),
            Some(&Event::PauseChanged {
                paused: false,
                sleeping: false
            })
        );
        let line = remark_of(&events, REMARK_PAUSE).expect("the line of what was skipped");
        assert!(line.starts_with("Пока я спала"), "{line}");
        assert!(line.contains("«полить цветы»"), "{line}");
        s.stop();
        wait_idle(&state).await;
    }

    fn slow_session() -> (Arc<Session>, EventBus, StateHandle) {
        let bus = EventBus::new(256);
        let state = StateHandle::new(bus.clone());
        let db = Arc::new(Db::open_in_memory().unwrap());
        let confirms = Confirmations::new(bus.clone(), state.clone());
        let gate: Arc<dyn Gate> = Arc::new(PolicyGate::new(
            RuleStore::new(db.clone()),
            AuditLog::new(db),
            confirms.clone(),
        ));
        let agent = Arc::new(Agent::new(
            Arc::new(SlowEcho),
            Arc::new(ToolRegistry::new()),
            gate,
            bus.clone(),
            state.clone(),
            "s".into(),
        ));
        (Session::new(agent, confirms, bus.clone()), bus, state)
    }
}
