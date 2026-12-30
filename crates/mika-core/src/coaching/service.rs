use super::{
    coach_next, meter, Action, CoachMode, CoachStep, Cue, Evidence, Intent, Preference,
    PreferenceSource,
};
use crate::gate::Approval;
use crate::llm::ToolSpec;
use crate::tools::{spec, Assessment, RiskLevel, Tool, ToolError, ToolOutput};
use crate::work_order::{current, OrderContext};
use async_trait::async_trait;
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Request {
    pub intent: Intent,
    pub revision: u64,
    pub source: PreferenceSource,
}

/// Device ids never cross IPC or enter a user's remembered preference.
#[derive(Default, Clone)]
pub struct Inputs {
    pub configured: String,
    pub devices: Vec<(String, String)>,
    pub selected: String,
    pub allowed: bool,
    pub quiet: bool,
    pub home: Option<Preference>,
}
impl Inputs {
    pub fn identity(&self, name: &str) -> Option<&str> {
        let mut options = self
            .devices
            .iter()
            .filter(|(n, id)| n == name && !n.is_empty() && !id.is_empty());
        let (_, id) = options.next()?;
        options.next().is_none().then_some(id)
    }
    fn evidence(&self) -> Evidence {
        Evidence {
            devices: self.devices.iter().map(|(name, _)| name.clone()).collect(),
            selected: self.selected.clone(),
            allowed: self.allowed,
            quiet: self.quiet,
            ..Default::default()
        }
    }
}

pub enum Change {
    Select(String),
    Quiet(bool),
    Profile(crate::workplace::Mode),
    Workday,
    Player,
    Load,
    Inbox,
    EndInbox,
    Remember(Option<Preference>),
}
pub type Progress = Arc<dyn Fn(u8) + Send + Sync>;

#[async_trait]
pub trait Port: Send + Sync {
    async fn read(&self) -> Result<Inputs, ToolError>;
    /// Compare the current selection with the supplied observation under the
    /// same lock as the change. No fallback to the default device.
    fn apply(
        &self,
        change: Change,
        expected: &Inputs,
        stop: &CancellationToken,
    ) -> Result<(), ToolError>;
    async fn measure(
        &self,
        device: &str,
        identity: &str,
        progress: Progress,
        stop: CancellationToken,
    ) -> Result<Vec<f32>, ToolError>;
}

#[derive(Clone, Serialize)]
pub struct View {
    pub revision: u64,
    pub devices: Vec<String>,
    pub selected: String,
    pub target: Option<String>,
    pub allowed: bool,
    pub quiet: bool,
    pub home: Option<Preference>,
    pub action: Action,
    pub levels: Vec<u8>,
}
#[derive(Clone)]
struct Active {
    view: View,
    identities: Vec<(String, String)>,
    taken: Instant,
    stop: CancellationToken,
}
#[derive(Default)]
struct Slot {
    revision: u64,
    lesson: Option<Active>,
}
#[derive(Default, Clone)]
pub struct Lesson {
    slot: Arc<Mutex<Slot>>,
    changed: Arc<Notify>,
}

impl Lesson {
    pub async fn changed(&self) {
        self.changed.notified().await
    }
    fn current(&self) -> Option<Active> {
        let mut slot = self.slot.lock();
        let active = slot.lesson.as_ref()?;
        if !active.stop.is_cancelled() && active.taken.elapsed() < Duration::from_secs(300) {
            return Some(active.clone());
        }
        slot.revision += 1;
        slot.lesson = None;
        self.changed.notify_one();
        None
    }
    pub fn revision(&self) -> u64 {
        self.slot.lock().revision
    }
    pub fn view(&self) -> Option<View> {
        self.current().map(|v| v.view)
    }
    pub fn dismiss(&self, revision: u64) -> bool {
        let mut slot = self.slot.lock();
        if slot.revision != revision {
            return false;
        }
        if let Some(previous) = slot.lesson.take() {
            previous.stop.cancel();
            slot.revision += 1;
            self.changed.notify_one();
            return true;
        }
        false
    }
    pub(crate) fn clear(&self) {
        let mut slot = self.slot.lock();
        if let Some(prior) = slot.lesson.take() {
            prior.stop.cancel();
            slot.revision += 1;
            self.changed.notify_one();
        }
    }

    fn show(
        &self,
        revision: u64,
        devices: &Inputs,
        cue: &Cue,
        stop: CancellationToken,
        levels: Vec<u8>,
    ) -> Result<u64, ToolError> {
        let mut slot = self.slot.lock();
        if slot.revision != revision || stop.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        slot.revision += 1;
        let view = View {
            revision: slot.revision,
            devices: devices.evidence().devices,
            selected: devices.selected.clone(),
            target: cue.target.clone(),
            allowed: devices.allowed,
            quiet: devices.quiet,
            home: devices.home.clone(),
            action: cue.action,
            levels,
        };
        slot.lesson = Some(Active {
            view,
            identities: devices.devices.clone(),
            taken: Instant::now(),
            stop,
        });
        self.changed.notify_one();
        Ok(slot.revision)
    }
    fn level(&self, revision: u64, level: u8) {
        let mut slot = self.slot.lock();
        let Some(active) = &mut slot.lesson else {
            return;
        };
        if active.view.revision != revision
            || active.stop.is_cancelled()
            || active.view.action != Action::Measure
        {
            return;
        }
        if active.view.levels.len() >= 48 {
            active.view.levels.remove(0);
        }
        active.view.levels.push(level.min(100));
        self.changed.notify_one();
    }

    /// A manual selection in Mika's card edits the existing device setting.
    /// This never grants microphone access or starts the level check.
    pub async fn choose(
        &self,
        revision: u64,
        name: &str,
        port: &dyn Port,
    ) -> Result<(), ToolError> {
        let active = self
            .current()
            .filter(|a| a.view.revision == revision && a.view.action != Action::Measure)
            .ok_or_else(stale)?;
        let obs = port.read().await?;
        if self.revision() != revision
            || active.identities != obs.devices
            || obs.identity(name).is_none()
        {
            return Err(stale());
        }
        if obs.selected != name {
            port.apply(Change::Select(name.into()), &obs, &active.stop)?;
        }
        let now = port.read().await?;
        if now.selected != name || now.identity(name) != obs.identity(name) {
            return Err(stale());
        }
        let step = CoachStep {
            target: Some(name.into()),
            ..Default::default()
        };
        let cue = coach_next(&step, &now.evidence(), CoachMode::Explain);
        self.show(revision, &now, &cue, active.stop, vec![])?;
        Ok(())
    }
}

pub struct CoachTool(pub Arc<dyn Port>);

fn msg(ru: &'static str, en: &'static str) -> &'static str {
    if crate::i18n::lang() == crate::i18n::Lang::En {
        en
    } else {
        ru
    }
}
fn stale() -> ToolError {
    ToolError::Failed(
        msg(
            "Устройство или подсказка изменились. Выбери микрофон ещё раз.",
            "The input or lesson changed. Choose the microphone again.",
        )
        .into(),
    )
}

fn request(args: &Value) -> Result<(OrderContext, Request), ToolError> {
    if !args.as_object().is_some_and(|m| m.is_empty()) {
        return Err(ToolError::BadArguments(
            "Локальная команда без аргументов.".into(),
        ));
    }
    let ctx = current().ok_or(ToolError::Cancelled)?;
    let req = ctx
        .goal()
        .and_then(|g| g.coach)
        .ok_or(ToolError::Cancelled)?;
    let book = &ctx.orders.lesson;
    if req.revision != book.revision() || (req.intent == Intent::TakeOver && book.view().is_none())
    {
        return Err(stale());
    }
    Ok((ctx, req))
}

fn status(c: &Cue) -> &'static str {
    use Action::*;
    match c.action {
        Missing => msg(
            "Нужного микрофона нет в списке. Выбери доступный вход.",
            "That input is unavailable. Choose a connected microphone.",
        ),
        Choose => msg(
            "Есть одноимённые устройства. Выбери однозначный вход.",
            "Several inputs have the same name. Choose a unique input.",
        ),
        Permission => msg(
            "Микрофон выключен в настройках Мики. Без разрешения звук не проверяю.",
            "Microphone access is off in Mika. I need permission to check the level.",
        ),
        Point => msg(
            "Показываю нужный вход. Выбери его или скажи «дальше сама».",
            "Here is the input. Select it or say “take over”.",
        ),
        Ready => msg(
            "Этот вход уже выбран. Скажи «дальше сама», чтобы проверить уровень.",
            "This input is already selected. Say “take over” to check its level.",
        ),
        Changed => msg(
            "Не удалось подтвердить выбор. Повторять действие не буду.",
            "Could not verify the selection. I will not repeat it.",
        ),
        Measure | Select => msg(
            "Скажи пару слов для проверки уровня.",
            "Say a few words to test the level.",
        ),
        NoSignal => msg(
            "Уровень не менялся достаточно для проверки. Скажи пару слов и повтори тест.",
            "The input level was too steady. Speak a few words and try again.",
        ),
        Verified => msg(
            "Микрофон выбран. Вижу отклик шкалы.",
            "Microphone selected. The meter responded.",
        ),
    }
}

fn output(text: &str, completed: bool, verified: bool) -> ToolOutput {
    ToolOutput::new(text).with_data(json!({"completed":completed,"verified":verified}))
}
#[async_trait]
impl Tool for CoachTool {
    fn spec(&self) -> ToolSpec {
        spec(
            "mic_coach",
            "Местная настройка микрофона по прямой просьбе владельца.",
            json!({"type":"object","properties":{},"additionalProperties":false}),
        )
    }
    fn assess(&self, args: &Value) -> Result<Assessment, ToolError> {
        let (_, req) = request(args)?;
        let label = match req.intent {
            Intent::Explain => msg("Показать вход USB Audio", "Show the USB Audio input"),
            Intent::TakeOver => msg(
                "Завершить настройку и проверить сигнал",
                "Finish setup and check the signal",
            ),
            Intent::Check => msg("Проверить выбранный вход", "Check the selected input"),
            Intent::Remember => msg(
                "Запомнить микрофон для дома",
                "Remember this input for home",
            ),
            Intent::Forget => msg("Забыть домашний микрофон", "Forget the home microphone"),
            Intent::Home => msg(
                "Выбрать домашний микрофон и проверить сигнал",
                "Use the home input and check the signal",
            ),
            Intent::Profile(crate::workplace::Mode::Work) => {
                msg("Включить профиль «Работа»", "Switch to Work")
            }
            Intent::Profile(crate::workplace::Mode::Play) => {
                msg("Включить профиль «Игра»", "Switch to Play")
            }
            Intent::Inbox => msg("Открыть вопросы без ответа", "Show unanswered questions"),
            Intent::EndInbox => msg("Закончить обзор входящих", "End inbox review"),
            Intent::Load => msg("Показать измеренную нагрузку", "Show system measurements"),
            Intent::Player => msg(
                "Выбрать плеер на время звонка",
                "Choose a player for the call",
            ),
            Intent::Workday => msg("Показать план размещения окон", "Preview the workspace"),
            Intent::Quiet(true) => msg("Перейти в тихий режим", "Enter quiet mode"),
            Intent::Quiet(false) => msg("Выйти из тихого режима", "Leave quiet mode"),
        };
        let note = match req.intent {
            Intent::Explain => msg(
                "Покажу список без записи звука.",
                "Show the list without recording audio.",
            ),
            Intent::TakeOver | Intent::Home | Intent::Check => msg(
                "Проверю уровень около двух секунд. Не сохраняю и не отправляю звук.",
                "Check the level for about two seconds. No audio is stored or sent.",
            ),
            _ => msg(
                "Только настройка Мики на этом компьютере.",
                "Only changes Mika on this computer.",
            ),
        };
        let mut a = Assessment::new(
            if req.intent == Intent::Explain {
                RiskLevel::Low
            } else {
                RiskLevel::Medium
            },
            label,
            "Mika",
            note,
        )
        .with_scope("mic_lesson");
        a.ephemeral = true;
        Ok(a)
    }
    async fn run(
        &self,
        args: Value,
        approval: Approval,
        cancel: CancellationToken,
    ) -> Result<ToolOutput, ToolError> {
        if !approval.explicit_once() {
            return Err(ToolError::Cancelled);
        }
        let (ctx, req) = request(&args)?;
        let until = ctx.control_lifetime();
        if until.is_cancelled() || cancel.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        let guard = until.clone().drop_guard();
        let result = tokio::select! {
            biased;
            _=ctx.revoked()=>Err(ToolError::Cancelled),
            _=cancel.cancelled()=>Err(ToolError::Cancelled),
            _=until.cancelled()=>Err(ToolError::Cancelled),
            result=self.perform(&ctx,req,until.clone())=>result
        };
        if result.is_ok() {
            guard.disarm();
        }
        result
    }
}

impl CoachTool {
    async fn perform(
        &self,
        ctx: &OrderContext,
        req: Request,
        stop: CancellationToken,
    ) -> Result<ToolOutput, ToolError> {
        use Intent::*;
        let book = &ctx.orders.lesson;
        let prior = book.current();
        let mut inputs = self.0.read().await?;
        let check = || {
            if stop.is_cancelled() || ctx.goal().is_none() {
                return Err(ToolError::Cancelled);
            }
            if req.revision != book.revision() {
                return Err(stale());
            }
            Ok(())
        };
        check()?;
        let change = match req.intent {
            Profile(mode) => Some((
                Change::Profile(mode),
                match mode {
                    crate::workplace::Mode::Work => {
                        msg("Включила профиль «Работа».", "Work profile selected.")
                    }
                    crate::workplace::Mode::Play => {
                        msg("Включила профиль «Игра».", "Play profile selected.")
                    }
                },
            )),
            Inbox => Some((
                Change::Inbox,
                msg(
                    "Открою вопросы без ответа в выбранных источниках.",
                    "I'll open unanswered questions from the selected sources.",
                ),
            )),
            EndInbox => Some((
                Change::EndInbox,
                msg("Завершила обзор входящих.", "Inbox review ended."),
            )),
            Load => Some((
                Change::Load,
                msg(
                    "Покажу графики и сравнение замеров. Программы закрывать не буду.",
                    "I'll show the graphs and compare measurements. I’ll leave apps running.",
                ),
            )),
            Player => Some((
                Change::Player,
                msg(
                    "Выбери плеер и громкость на время звонка.",
                    "Choose a player and a volume for the call.",
                ),
            )),
            Workday => Some((
                Change::Workday,
                msg(
                    "Покажу рабочее место. Отметь окна для перемещения.",
                    "Choose the windows to move in the workspace preview.",
                ),
            )),
            Quiet(value) => Some((
                Change::Quiet(value),
                if value {
                    msg(
                        "На звонке. Отвечаю текстом.",
                        "On a call. Text replies only.",
                    )
                } else {
                    msg("Тихий режим выключен.", "Quiet mode is off.")
                },
            )),
            Forget => Some((
                Change::Remember(None),
                msg(
                    "Удалила выбор микрофона для дома.",
                    "Home microphone preference removed.",
                ),
            )),
            Remember => {
                if inputs.identity(&inputs.selected).is_none() {
                    return Err(stale());
                }
                Some((
                    Change::Remember(Some(Preference {
                        name: inputs.selected.clone(),
                        source: req.source,
                    })),
                    msg(
                        "Запомнила этот микрофон для дома.",
                        "Remembered this microphone for home.",
                    ),
                ))
            }
            _ => None,
        };
        if let Some((change, text)) = change {
            self.0.apply(change, &inputs, &stop)?;
            if let Some(mut active) = prior {
                let now = self.0.read().await?;
                check()?;
                // A call or preference change must not re-issue a cue or
                // claim that the meter of another input has responded.
                if active.identities != now.devices || active.view.selected != now.selected {
                    book.dismiss(req.revision);
                } else {
                    active.view.quiet = now.quiet;
                    active.view.home = now.home;
                    let mut slot = book.slot.lock();
                    if slot.revision != req.revision {
                        return Err(stale());
                    }
                    slot.revision += 1;
                    active.view.revision = slot.revision;
                    slot.lesson = Some(active);
                    book.changed.notify_one();
                }
            }
            return Ok(output(text, true, false));
        }

        let mode = if req.intent == Explain {
            CoachMode::Explain
        } else {
            CoachMode::TakeOver
        };
        let mut step = CoachStep::default();
        match req.intent {
            Check => step.target = Some(inputs.selected.clone()),
            Home => {
                step.target = Some(inputs.home.as_ref().map(|h| h.name.clone()).ok_or_else(
                    || {
                        ToolError::Failed(
                            msg(
                                "Сначала выбери и запомни микрофон для дома.",
                                "Choose and remember a home microphone first.",
                            )
                            .into(),
                        )
                    },
                )?)
            }
            TakeOver => {
                let a = prior.as_ref().ok_or_else(stale)?;
                let name = a.view.target.clone().ok_or_else(stale)?;
                let previous = a
                    .identities
                    .iter()
                    .find_map(|(n, id)| (n == &name).then_some(id.as_str()));
                if inputs
                    .identity(&name)
                    .is_some_and(|id| Some(id) != previous)
                    || (a.view.selected != inputs.selected && inputs.selected != name)
                {
                    return Err(stale());
                }
                step.target = Some(name);
            }
            Explain => step.last = prior.as_ref().map(|a| a.view.action),
            Quiet(_) | Remember | Forget | Profile(_) | Workday | Player | Load | Inbox
            | EndInbox => unreachable!(),
        }

        let mut cue = coach_next(&step, &inputs.evidence(), mode);
        if cue.action == Action::Select {
            let target = cue.target.as_deref().ok_or_else(stale)?;
            let identity = inputs.identity(target).ok_or_else(stale)?.to_string();
            check()?;
            self.0
                .apply(Change::Select(target.into()), &inputs, &stop)?;
            inputs = self.0.read().await?;
            check()?;
            if inputs.identity(target) != Some(identity.as_str()) {
                return Err(stale());
            }
            step.attempted = true;
            step.target = Some(target.to_string());
            cue = coach_next(&step, &inputs.evidence(), mode);
        }

        let mut revision = req.revision;
        let mut levels = vec![];
        if cue.action == Action::Measure {
            let name = cue.target.as_deref().ok_or_else(stale)?;
            let id = inputs.identity(name).ok_or_else(stale)?;
            check()?;
            revision = book.show(revision, &inputs, &cue, stop.clone(), vec![])?;
            let notify = book.clone();
            let value = self
                .0
                .measure(
                    name,
                    id,
                    Arc::new(move |v| notify.level(revision, v)),
                    stop.clone(),
                )
                .await?;
            let after = self.0.read().await?;
            if !after.allowed
                || after.selected != name
                || after.identity(name) != Some(id)
                || revision != book.revision()
            {
                return Err(stale());
            }
            let mut observed = after.evidence();
            observed.meter = meter(&value);
            levels = value.iter().take(48).map(|v| level_percent(*v)).collect();
            inputs = after;
            cue = coach_next(&step, &observed, mode);
        }
        if ctx.goal().is_none() {
            return Err(ToolError::Cancelled);
        }
        book.show(revision, &inputs, &cue, stop, levels)?;
        let completed = cue.verified
            || (mode == CoachMode::Explain && matches!(cue.action, Action::Point | Action::Ready));
        let text = if step.last == Some(cue.action) {
            msg("Подсказка уже открыта.", "The guide is already open.")
        } else {
            status(&cue)
        };
        Ok(output(text, completed, cue.verified))
    }
}

pub fn level_percent(level: f32) -> u8 {
    if !level.is_finite() || level <= 0.0 {
        return 0;
    }
    ((level.log10() * 20.0 + 60.0) / 0.6)
        .round()
        .clamp(0., 100.) as u8
}
