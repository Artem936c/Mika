use super::{verified, view, Area, ChatViewport, Move, Scan, LIMIT};
use crate::apps::OpenAppTool;
use crate::desktop_route::Step;
use crate::screen::ScreenEnv;
use crate::sys::{Launcher, MouseButton, WindowInfo};
use crate::util::failed;
use async_trait::async_trait;
use mika_core::gate::Approval;
use mika_core::llm::ToolSpec;
use mika_core::tools::{
    arg_str, spec, Assessment, Permission, RiskLevel, Tool, ToolError, ToolOutput,
};
use mika_core::work_order::{captured, current, OrderContext, Phase};
use serde_json::{json, Value};
use std::{sync::Arc, time::Duration};
use tokio_util::sync::CancellationToken;

pub struct TelegramScrollTool {
    pub env: ScreenEnv,
    pub launcher: Arc<dyn Launcher>,
    pub notes: crate::voice_note::Notes,
    pub db: Arc<mika_core::storage::Db>,
}

pub(crate) fn is_client(process: &str) -> bool {
    matches!(
        process.to_ascii_lowercase().as_str(),
        "telegram.exe" | "ayugram.exe" | "kotatogram.exe"
    )
}

pub(crate) fn unique(env: &ScreenEnv) -> Result<Option<WindowInfo>, ToolError> {
    let rights = current().map(|ctx| ctx.sources()).unwrap_or_default();
    let windows = env
        .ui
        .windows
        .list()
        .into_iter()
        .filter(|w| is_client(&w.process) && !w.title.trim().is_empty())
        .collect::<Vec<_>>();
    let selected = windows
        .iter()
        .filter(|w| rights.iter().any(|a| a.id.handle == w.id))
        .collect::<Vec<_>>();
    match (&selected[..], &windows[..]) {
        ([one], _) => Ok(Some((*one).clone())),
        (_, []) => Ok(None),
        (_, [one]) => Ok(Some(one.clone())),
        _ => Err(failed(
            "Открыто несколько окон Telegram. Выбери одно для этого поручения.",
        )),
    }
}

fn active(cancel: &CancellationToken) -> Result<OrderContext, ToolError> {
    let context = current()
        .filter(|_| !cancel.is_cancelled())
        .ok_or(ToolError::Cancelled)?;
    let goal = context.goal().ok_or(ToolError::Cancelled)?;
    if goal
        .chat_walk()
        .is_some_and(|b| !b.active(std::time::Instant::now()))
    {
        return Err(failed("Время просмотра чатов закончилось."));
    }
    Ok(context)
}

fn target(args: &Value) -> Result<&str, ToolError> {
    let name = arg_str(args, "contact")?.trim();
    if name.chars().count() > 90
        || name.chars().any(char::is_control)
        || name.split_whitespace().count() < 2
        || args.as_object().is_none_or(|a| a.len() != 1)
    {
        return Err(ToolError::BadArguments(
            "Нужны только полные имя и фамилия собеседника.".into(),
        ));
    }
    let goal = current().and_then(|ctx| ctx.goal());
    if goal
        .as_ref()
        .is_some_and(|g| g.no_search && g.chat_target.is_none())
    {
        return Err(failed(
            "Уточни, какой один личный чат требуется найти, и укажи полное имя.",
        ));
    }
    if let Some(intended) = goal.and_then(|g| g.chat_target) {
        if !super::matches_contact(name, &intended) {
            return Err(failed("Имя не совпадает с исходным поручением."));
        }
    }
    Ok(name)
}

fn note(code: &str, message: impl Into<String>) -> ToolOutput {
    ToolOutput::new(message).with_data(json!({"telegram":code}))
}

fn draft(code: &str, seq: u64, message: impl Into<String>) -> ToolOutput {
    ToolOutput::new(message).with_data(json!({"telegram":code,"draft_id":seq.to_string()}))
}

impl TelegramScrollTool {
    async fn window(&self, cancel: &CancellationToken) -> Result<u64, ToolError> {
        let ctx = active(cancel)?;
        let opened = match unique(&self.env)? {
            Some(w) => w,
            None => {
                if ctx.sources().iter().any(|s| is_client(&s.process)) {
                    return Err(failed(
                        "Разрешённое окно Telegram закрыто. Запускать другое не буду.",
                    ));
                }
                let launch = OpenAppTool::with_start_menu(self.launcher.clone());
                let path = launch
                    .telegram_target()
                    .ok_or_else(|| failed("Не нашла Telegram Desktop в меню «Пуск»."))?;
                active(cancel)?;
                self.launcher.open(&path, None).map_err(failed)?;
                let wait = tokio::time::Instant::now() + launch.wait;
                loop {
                    active(cancel)?;
                    if let Some(w) = unique(&self.env)? {
                        break w;
                    }
                    if tokio::time::Instant::now() >= wait {
                        return Err(failed("Окно Telegram не появилось. Повторно не запускаю."));
                    }
                    tokio::select! {
                        _=cancel.cancelled()=>return Err(ToolError::Cancelled),
                        _=tokio::time::sleep(Duration::from_millis(150))=>{}
                    }
                }
            }
        };
        let source = crate::observation::select(&*self.env.ui.windows, &opened)
            .map_err(|e| failed(e.to_string()))?;
        if ctx
            .sources()
            .iter()
            .any(|s| is_client(&s.process) && *s != source)
        {
            return Err(failed(
                "Выбранное окно Telegram изменилось. Нужна повторная проверка.",
            ));
        }
        ctx.orders
            .request_window(ctx.stamp, source)
            .await
            .map_err(|_| failed("Нет доступа к этому окну Telegram."))?;
        Step::prepare(&self.env.ui, opened.id)?.verify()?;
        Ok(opened.id)
    }

    async fn page(&self, id: u64, cancel: &CancellationToken) -> Result<ChatViewport, ToolError> {
        active(cancel)?.progress(Phase::Checking);
        let page = view::read(&self.env, id).await?;
        active(cancel)?;
        Ok(page)
    }

    /// Background invocation first. A refusal or an uncertain result never
    /// becomes another click. Only an unsupported pattern permits a fallback.
    async fn act(
        &self,
        id: u64,
        before: &ChatViewport,
        area: Area,
        lines: i32,
        cancel: &CancellationToken,
    ) -> Result<(), ToolError> {
        let step = Step::prepare(&self.env.ui, id)?;
        active(cancel)?.progress(Phase::Doing);
        if let Some(n) = area.node {
            step.node(n, true).await?;
            let ui = self.env.ui.ui.clone();
            active(cancel)?;
            let ok = tokio::task::spawn_blocking(captured(move || {
                if ui.rect(id, n)? != area.rect {
                    return Err("Элемент Telegram переместился.".into());
                }
                if lines == 0 {
                    ui.invoke(id, n).map(|op| op.is_some())
                } else {
                    ui.scroll(id, n, lines)
                }
            }))
            .await
            .map_err(|e| failed(e.to_string()))?
            .map_err(failed)?;
            active(cancel)?;
            step.verify()?;
            if ok {
                return Ok(());
            }
        }
        let _lease = step
            .foreground("Telegram не поддерживает это действие в фоне.")
            .await?;
        let now = self.page(id, cancel).await?;
        if &now != before {
            return Err(failed(
                "Список чатов изменился во время ожидания. Нужна новая проверка.",
            ));
        }
        let (x, y) = area.rect.center();
        active(cancel)?.progress(Phase::Doing);
        use crate::pointer::{Hit, Motion};
        let motion = if lines == 0 {
            Motion::Click(MouseButton::Left, false)
        } else {
            Motion::Wheel(lines)
        };
        step.pointer(
            Hit::new((x, y), area.node.map(|n| (n, area.rect))),
            motion,
            None,
            cancel,
        )
        .await?;
        step.verify()
    }

    async fn change(
        &self,
        id: u64,
        page: &ChatViewport,
        dir: i32,
        cancel: &CancellationToken,
    ) -> Result<ChatViewport, ToolError> {
        // Keep overlap between consecutive viewports. Observe twice at a
        // boundary to allow delayed rendering. Equality never proves an end.
        let context = active(cancel)?;
        if context.goal().is_some_and(|g| {
            g.chat_walk()
                .is_some_and(|b| !b.reserve(std::time::Instant::now()))
        }) {
            return Err(failed(
                "Лимит просмотра чатов исчерпан. Поиск не использовала.",
            ));
        }
        let delta = (page.rows.len().saturating_sub(1).clamp(1, 3) as i32) * dir;
        self.act(id, page, page.list, delta, cancel).await?;
        let mut latest = None;
        for ms in [100, 180] {
            settle(ms, cancel).await?;
            let next = self.page(id, cancel).await?;
            if &next != page {
                return Ok(next);
            }
            latest = Some(next);
        }
        latest.ok_or(ToolError::Cancelled)
    }

    async fn browse(
        &self,
        id: u64,
        person: &str,
        cancel: &CancellationToken,
    ) -> Result<ToolOutput, ToolError> {
        let context = active(cancel)?;
        if context.goal().is_some_and(|g| {
            g.chat_walk()
                .is_some_and(|b| !b.open(std::time::Instant::now()))
        }) {
            return Err(failed("Время просмотра чатов закончилось."));
        }
        let mut page = self.page(id, cancel).await?;
        if page.account.is_none() {
            return Ok(note(
                "recheck",
                "Не вижу подпись активного аккаунта Telegram. Остановилась до выбора чата.",
            ));
        }
        // The list might have been left in the middle. A partial pass
        // cannot distinguish one person from namesakes higher in the list.
        for _ in 0..LIMIT {
            if page.start {
                break;
            }
            let before = page;
            page = self.change(id, &before, -1, cancel).await?;
            if before.account != page.account {
                return Ok(recheck());
            }
            if !page.start && super::signature(&before) == super::signature(&page) {
                return Ok(recheck());
            }
        }
        if !page.start {
            return Ok(note(
                "recheck",
                "Не получилось проверить начало списка чатов. Ничего не открывала.",
            ));
        }
        let mut scan = Scan::default();
        loop {
            active(cancel)?;
            match scan.visit(&page, person) {
                Move::Up => page = self.change(id, &page, -1, cancel).await?,
                Move::Down => page = self.change(id, &page, 1, cancel).await?,
                Move::Missing => {
                    return Ok(note(
                        "missing",
                        "В просмотренном списке нет точного совпадения. Поиск не использовала.",
                    ))
                }
                Move::Choose => return Ok(note(
                    "choose",
                    "Вижу несколько совпадений. Уточни, какой личный чат нужен. Чаты не открывала.",
                )),
                Move::Recheck => return Ok(recheck()),
                Move::Pick(i) => {
                    let selected = &page.rows[i];
                    let fresh = self.page(id, cancel).await?;
                    if fresh != page {
                        return Ok(recheck());
                    }
                    if !verified(&scan.account, selected, &fresh) {
                        self.act(id, &page, selected.area, 0, cancel).await?;
                    }
                    settle(180, cancel).await?;
                    let after = self.page(id, cancel).await?;
                    if !verified(&scan.account, selected, &after) {
                        return Ok(recheck());
                    }
                    let context = active(cancel)?;
                    if let Some(intent) = context.goal().and_then(|goal| goal.voice_note().cloned())
                    {
                        if !super::matches_contact(&selected.title, intent.target()) {
                            return Ok(recheck());
                        }
                        let seq = self.notes.start();
                        let step = Step::prepare(&self.env.ui, id)?;
                        context.progress(Phase::Doing);
                        let clip = tokio::select! {
                            biased;
                            _=context.revoked()=>return Err(ToolError::Cancelled),
                            result=self.notes.prepare(&intent,cancel)=>match result {
                                Ok(clip)=>clip,
                                Err(crate::voice_note::NoteError::Stopped)=>return Err(ToolError::Cancelled),
                                Err(crate::voice_note::NoteError::Conversion)=>return Ok(note("conversion","Для этой фразы нужен FFmpeg с кодеком Opus. Ничего не отправила.")),
                                Err(_)=>return Ok(note("voice","Не смогла подготовить запись. Проверь выбранный голос. Ничего не отправила.")),
                            }
                        };
                        let fresh = self.page(id, cancel).await?;
                        step.verify()?;
                        if !verified(&scan.account, selected, &fresh)
                            || fresh.header != after.header
                        {
                            return Ok(recheck());
                        }
                        let account = fresh.account.as_deref().ok_or(ToolError::Cancelled)?;
                        active(cancel)?;
                        if intent.explicit_send() {
                            use crate::personal_telegram::{Error, Visible};
                            let scope =
                                crate::observation::WindowScope::granted(&self.env.ui, id, None)
                                    .map_err(|_| ToolError::Cancelled)?;
                            let visible = Visible::new(
                                scope.source.id,
                                account,
                                &selected.title,
                                fresh.header.as_ref().and_then(|h| h.key.as_deref()),
                            );
                            let staged = match visible {
                                Ok(visible) => tokio::select! {
                                    biased;
                                    _=context.revoked()=>return Err(ToolError::Cancelled),
                                    _=cancel.cancelled()=>return Err(ToolError::Cancelled),
                                    check=self.notes.personal.stage(visible,cancel.clone())=>check,
                                },
                                Err(e) => Err(e),
                            };
                            match staged {
                                Ok(staged) => {
                                    let final_page = self.page(id, cancel).await?;
                                    if !verified(&scan.account, selected, &final_page)
                                        || final_page.header != fresh.header
                                    {
                                        return Ok(recheck());
                                    }
                                    step.method(false)?;
                                    active(cancel)?.progress(Phase::Doing);
                                    let send = staged.deliver(
                                        self.db.clone(),
                                        scope,
                                        clip,
                                        cancel.clone(),
                                    );
                                    let result = tokio::select! {
                                        biased;
                                        _=context.revoked()=>return Err(ToolError::Cancelled),
                                        _=cancel.cancelled()=>return Err(ToolError::Cancelled),
                                        answer=send=>answer
                                    };
                                    return delivery(result, &context);
                                }
                                Err(Error::Unbound) => {}
                                Err(e) => return delivery(Err(e), &context),
                            }
                        }
                        if !self.notes.keep(
                            seq,
                            &intent,
                            clip,
                            &selected.title,
                            account,
                            context.control_lifetime(),
                        ) {
                            return Err(ToolError::Cancelled);
                        }
                        if active(cancel).is_err() {
                            self.notes.discard(seq);
                            return Err(ToolError::Cancelled);
                        }
                        if intent.explicit_send() {
                            return Ok(draft("unbound",seq,"Запись готова. Для отправки нужно сверить личный аккаунт и адресата. Оставила черновик у тебя на компьютере."));
                        }
                        context.progress(Phase::Verified);
                        return Ok(draft("draft",seq,format!("Голосовое для чата «{}» готово. Можно прослушать или удалить запись. В Telegram ничего не отправила.", selected.title)));
                    }
                    context.progress(Phase::Verified);
                    return Ok(note("verified",format!("Проверила аккаунт и открытый личный чат «{}». Поиск не использовала. Ничего не записывала и не отправляла.",selected.title)));
                }
            }
        }
    }
}

fn delivery(
    outcome: Result<mika_core::dispatch_once::Delivery, crate::personal_telegram::Error>,
    ctx: &OrderContext,
) -> Result<ToolOutput, ToolError> {
    use crate::personal_telegram::Error;
    use mika_core::dispatch_once::Delivery;
    Ok(match outcome {
        Ok(Delivery::Confirmed) => {
            ctx.progress(Phase::Verified);
            note("sent","Telegram подтвердил отправку голосового от твоего аккаунта в проверенный личный чат.")
        }
        Ok(Delivery::Refused) => note("refused", "Telegram отклонил отправку. Повторять не буду."),
        Ok(Delivery::Unknown) | Err(Error::Spent) => note(
            "unknown",
            "Попытка уже была. Проверь, появилось ли голосовое в диалоге. Повторять не буду.",
        ),
        Err(Error::Denied) => note(
            "denied",
            "Правило владельца запрещает отправку. Ничего не отправила.",
        ),
        Err(Error::ExistingDraft) => note(
            "occupied",
            "В личном чате уже есть черновик. Сохранила его без изменений. Ничего не отправила.",
        ),
        Err(Error::Changed) => note(
            "changed",
            "Аккаунт или данные диалога изменились. Ничего не отправила.",
        ),
        Err(Error::Stopped) => return Err(ToolError::Cancelled),
        Err(_) => note(
            "unavailable",
            "Не смогла безопасно проверить подключение и сохранить попытку. Ничего не отправила.",
        ),
    })
}

fn recheck() -> ToolOutput {
    note("recheck","Не удалось подтвердить аккаунт и собеседника по видимым данным. Остановилась. Ничего не отправила.")
}

async fn settle(ms: u64, cancel: &CancellationToken) -> Result<(), ToolError> {
    tokio::select! {
        biased;
        _=cancel.cancelled()=>Err(ToolError::Cancelled),
        _=tokio::time::sleep(Duration::from_millis(ms))=>Ok(())
    }
}

#[async_trait]
impl Tool for TelegramScrollTool {
    fn spec(&self) -> ToolSpec {
        spec("telegram_scroll","Найти и проверить личный чат Telegram по полному имени. Только прокрутка видимого списка. Этот инструмент ничего не отправляет.",
            json!({"type":"object","properties":{"contact":{"type":"string","description":"Имя и фамилия из поручения"}},"required":["contact"],"additionalProperties":false}))
    }

    fn assess(&self, args: &Value) -> Result<Assessment, ToolError> {
        let name = target(args)?;
        let intent = current()
            .and_then(|ctx| ctx.goal())
            .and_then(|goal| goal.voice_note().cloned());
        let voice = intent.as_ref().map(|i| i.explicit_send());
        let send = voice == Some(true);
        let level = if send {
            RiskLevel::High
        } else {
            RiskLevel::Medium
        };
        let phrase = intent.as_ref().map(|i| format!("«{}»", i.phrase()));
        let summary = match voice {
            Some(true) => format!("Однократно отправить голосовое в чат «{name}» после проверки"),
            Some(false) => format!("Подготовить голосовое для чата «{name}»"),
            None => format!("Проверить чат «{name}» без поиска"),
        };
        let reason = match voice {
            Some(true)=>"Пролистаю список без поиска. Проверю аккаунт и получателя перед одной попыткой отправки. Открытие чата может отметить сообщения прочитанными.",
            Some(false)=>"Пролистаю список без поиска, проверю личный чат и подготовлю запись только на компьютере. Открытие чата может отметить сообщения прочитанными.",
            None=>"Пролистаю список, проверю тёзок и заголовок. Открытие чата может отметить сообщения прочитанными. Ничего не отправлю.",
        };
        let Some(window) = unique(&self.env)? else {
            let path = OpenAppTool::with_start_menu(self.launcher.clone())
                .telegram_target()
                .ok_or_else(|| failed("Telegram не открыт и не найден в меню «Пуск»."))?;
            return Ok(Assessment::new(
                level,
                summary,
                phrase.map_or_else(|| path.clone(), |text| format!("{path}\n{text}")),
                "Запущу Telegram один раз. Для открывшегося окна отдельно попрошу доступ.",
            )
            .temporary(Permission::Window));
        };
        self.env.ui.bind(
            &window,
            Assessment::new(
                level,
                summary,
                match phrase {
                    Some(text) if send && current().is_some_and(|c| c.orders.simplified()) => text,
                    Some(text) => format!("{} · {}\n{text}", window.title, window.process),
                    None => format!("{} · {}", window.title, window.process),
                },
                reason,
            )
            .with_scope("telegram"),
            !send,
        )
    }

    async fn run(
        &self,
        args: Value,
        _approval: Approval,
        cancel: CancellationToken,
    ) -> Result<ToolOutput, ToolError> {
        let name = target(&args)?;
        let id = self.window(&cancel).await?;
        self.browse(id, name, &cancel).await
    }
}
