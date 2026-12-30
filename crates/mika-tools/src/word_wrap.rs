//! Local Notepad word wrap. A request to show never operates a menu, and
//! an explicit state change has one attempt and a separate postcondition check.
use crate::desktop_route::Step;
use crate::sys::{Rect, WindowInfo};
use crate::ui::UiEnv;
use crate::util::failed;
use async_trait::async_trait;
use mika_core::gate::Approval;
use mika_core::llm::ToolSpec;
use mika_core::tools::{spec, Assessment, RiskLevel, Tool, ToolError, ToolOutput};
use mika_core::word_wrap::{Action, Request};
use mika_core::work_order::{captured, current, OrderContext, Phase};
use serde_json::{json, Value};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

#[cfg(test)]
mod tests;

pub struct NotepadWrapTool(pub UiEnv);

/// No UIA inspection, screenshot or document read after the task ends.
/// Only keep a frame on the original, unobscured window at the same position.
pub fn guide_visible(
    orders: &mika_core::work_order::WorkOrders,
    task: mika_core::work_order::TaskId,
    windows: &dyn crate::sys::Windows,
    [x, y, w, h]: [i32; 4],
    [left, top, width, height]: [i32; 4],
) -> bool {
    let Some(id) = orders.notepad_guide(task) else {
        return false;
    };
    windows.identity(id.handle) == Some(id)
        && windows.surface(id.handle) == Some(Rect { x, y, w, h })
        && windows.owns_point(
            id.handle,
            left.saturating_add(width / 2),
            top.saturating_add(height / 2),
        )
        && orders.notepad_guide(task) == Some(id)
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Operation {
    Inspect,
    Open,
    /// Recheck the state on the UIA thread, then change it at most once.
    Ensure(bool),
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Place {
    Setting,
    Format,
    View,
}

/// Win32 mnemonic markers and shortcut hints are not part of a command.
#[cfg(any(windows, test))]
pub(crate) fn menu_label(name: &str) -> Option<Place> {
    let label = name.split('\t').next()?.replace('&', "").to_lowercase();
    match label.trim() {
        "перенос по словам" | "перенос строк" | "word wrap" | "wordwrap" => {
            Some(Place::Setting)
        }
        "формат" | "format" => Some(Place::Format),
        "вид" | "view" => Some(Place::View),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Reading {
    pub place: Place,
    pub rect: Rect,
    pub checked: Option<bool>,
}
impl Reading {
    fn needs_menu(&self) -> bool {
        self.place != Place::Setting && self.checked.is_none()
    }
}

fn message(ru: &'static str, en: &'static str) -> &'static str {
    if mika_core::i18n::lang() == mika_core::i18n::Lang::En {
        en
    } else {
        ru
    }
}

fn request(args: &Value) -> Result<(OrderContext, Request), ToolError> {
    if !args.as_object().is_some_and(|object| object.is_empty()) {
        return Err(ToolError::BadArguments("У команды нет аргументов.".into()));
    }
    let ctx = current().ok_or(ToolError::Cancelled)?;
    let request = ctx
        .goal()
        .and_then(|g| g.word_wrap().cloned())
        .ok_or_else(|| failed("Нужна прямая локальная команда для Блокнота."))?;
    if request.intent.continuation && request.previous.is_none() {
        return Err(failed(message(
            "Уточни, в каком окне показать перенос строк.",
            "Tell me which window to use for word wrap.",
        )));
    }
    Ok((ctx, request))
}

impl NotepadWrapTool {
    fn window(&self, request: &Request) -> Result<WindowInfo, ToolError> {
        let mut candidates = self.0.windows.list().into_iter().filter(|w| {
            w.process.eq_ignore_ascii_case("notepad.exe") && !w.title.trim().is_empty()
        });
        let assigned = current().and_then(|ctx| {
            ctx.sources()
                .into_iter()
                .find(|s| s.process.eq_ignore_ascii_case("notepad.exe"))
        });
        if let Some(previous) = request.previous.as_ref().or(assigned.as_ref()) {
            return candidates
                .find(|w| {
                    w.id == previous.id.handle
                        && crate::observation::select(&*self.0.windows, w).as_ref() == Ok(previous)
                })
                .ok_or_else(|| {
                    failed(message(
                        "Окно Блокнота изменилось. Покажи нужное окно ещё раз.",
                        "The Notepad window has changed. Select it again.",
                    ))
                });
        }
        let first = candidates.next().ok_or_else(|| {
            failed(message(
                "Открой Блокнот и повтори команду.",
                "Open Notepad and try again.",
            ))
        })?;
        if candidates.next().is_some() {
            return Err(failed(message(
                "Открыто несколько окон Блокнота. Оставь одно или уточни выбор.",
                "Several Notepad windows are open. Choose just one.",
            )));
        }
        Ok(first)
    }

    async fn observe(
        &self,
        id: u64,
        op: Operation,
        cancel: &CancellationToken,
    ) -> Result<Reading, ToolError> {
        if cancel.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        let step = Step::prepare(&self.0, id)?;
        step.method(false)?;
        if op == Operation::Open {
            step.ready(None)?;
        }
        let ui = self.0.ui.clone();
        let halted = cancel.clone();
        let read = tokio::task::spawn_blocking(captured(move || {
            if halted.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            if let Operation::Ensure(want) = op {
                if !current().is_some_and(|ctx| ctx.begin_notepad_change(id, want)) {
                    return Err(failed(message(
                        "Попытка изменения уже была. Проверь перенос в Блокноте.",
                        "I already attempted the change. Check word wrap in Notepad.",
                    )));
                }
            }
            ui.notepad_wrap(id, op).map_err(failed)
        }))
        .await
        .map_err(|_| failed("Сбой чтения меню Блокнота."))??;
        if cancel.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        step.verify()?;
        Ok(read)
    }

    async fn reveal(&self, id: u64, cancel: &CancellationToken) -> Result<Reading, ToolError> {
        self.observe(id, Operation::Open, cancel).await?;
        for _ in 0..6 {
            tokio::time::sleep(Duration::from_millis(60)).await;
            let next = self.observe(id, Operation::Inspect, cancel).await?;
            if !next.needs_menu() {
                return Ok(next);
            }
        }
        Err(failed(message(
            "Пункт переноса не появился. Ничего больше не нажимаю.",
            "The Word Wrap item did not appear. I stopped.",
        )))
    }

    async fn perform(
        &self,
        id: u64,
        action: Action,
        ctx: &OrderContext,
        cancel: &CancellationToken,
    ) -> Result<ToolOutput, ToolError> {
        let step = Step::prepare(&self.0, id)?;
        ctx.progress(Phase::Checking);
        let mut seen = self.observe(id, Operation::Inspect, cancel).await?;
        let mut lease = None;
        if action == Action::Show {
            let (x, y) = seen.rect.center();
            if !self.0.windows.owns_point(id, x, y) {
                lease = step
                    .foreground(message(
                        "Чтобы показать пункт, нужно вывести Блокнот на передний план.",
                        "Bring Notepad to the front so I can point to its menu.",
                    ))
                    .await?;
                seen = self.observe(id, Operation::Inspect, cancel).await?;
                step.ready(Some(seen.rect.center()))?;
            }
            step.verify()?;
            if cancel.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            let frame = crate::observation::WindowScope::granted(&self.0, id, None)
                .and_then(|scope| scope.verify())
                .map_err(|e| failed(e.to_string()))?;
            let b = frame.bounds;
            let r = crate::observation::clip(seen.rect, b)
                .ok_or_else(|| failed("Элемент за пределами Блокнота."))?;
            let selected = ctx
                .orders
                .source(ctx.stamp, id)
                .ok_or(ToolError::Cancelled)?;
            if !ctx.remember_notepad(selected.id) {
                return Err(ToolError::Cancelled);
            }
            self.0.bus.publish(mika_core::Event::UiGuide {
                task: ctx.stamp.task_id,
                area: [r.x, r.y, r.w, r.h],
                bounds: [b.x, b.y, b.w, b.h],
            });
            let text = match seen.place {
                Place::Format => message(
                    "Подсветила «Формат». В нём выбери «Перенос по словам».",
                    "I highlighted Format. Choose Word Wrap there.",
                ),
                Place::View => message(
                    "Подсветила «Вид». В нём выбери «Перенос по словам».",
                    "I highlighted View. Choose Word Wrap there.",
                ),
                Place::Setting => message(
                    "Подсветила переключатель переноса строк.",
                    "I highlighted the Word Wrap switch.",
                ),
            };
            drop(lease);
            return Ok(ToolOutput::new(text).with_data(json!({"wrap":"shown"})));
        }
        let reason = message(
            "Нужно открыть меню Блокнота, чтобы прочитать состояние переключателя.",
            "I need to open Notepad’s menu to check Word Wrap.",
        );
        if seen.needs_menu() {
            lease = step.foreground(reason).await?;
            seen = self.reveal(id, cancel).await?;
        }
        let want = action == Action::Enable;
        let initial = seen.checked.ok_or_else(|| {
            failed(message(
                "Блокнот не сообщил состояние переноса. Ничего не меняла.",
                "Notepad did not report its current setting. I made no change.",
            ))
        })?;
        if initial == want {
            let text = if want {
                message("Перенос строк уже включён.", "Word wrap is already on.")
            } else {
                message("Перенос строк уже выключен.", "Word wrap is already off.")
            };
            return Ok(ToolOutput::new(text).with_data(json!({"wrap":"unchanged","enabled":want})));
        }
        step.verify()?;
        ctx.progress(Phase::Doing);
        if lease.is_some() {
            step.ready(None)?;
        }
        self.observe(id, Operation::Ensure(want), cancel).await?;
        ctx.progress(Phase::Checking);
        for attempt in 0..5 {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_millis(80)).await;
            }
            let mut after = self.observe(id, Operation::Inspect, cancel).await?;
            if after.needs_menu() {
                if lease.is_none() {
                    lease = step.foreground(reason).await?;
                }
                after = self.reveal(id, cancel).await?;
            }
            if after.checked == Some(want) {
                step.verify()?;
                let text = if want {
                    message(
                        "Проверила, перенос строк включён.",
                        "I checked that word wrap is on.",
                    )
                } else {
                    message(
                        "Проверила, перенос строк выключен.",
                        "I checked that word wrap is off.",
                    )
                };
                return Ok(
                    ToolOutput::new(text).with_data(json!({"wrap":"verified","enabled":want}))
                );
            }
        }
        Err(failed(message(
            "Не смогла подтвердить изменение. Повторно нажимать не буду.",
            "I could not verify the change. I will not toggle it again.",
        )))
    }
}

#[async_trait]
impl Tool for NotepadWrapTool {
    fn spec(&self) -> ToolSpec {
        spec(
            "notepad_wrap",
            "Локальная команда Блокнота. Действие задаётся пользователем на компьютере.",
            json!({"type":"object","properties":{},"additionalProperties":false}),
        )
    }
    fn assess(&self, args: &Value) -> Result<Assessment, ToolError> {
        let (_, req) = request(args)?;
        let window = self.window(&req)?;
        let label = match req.intent.action {
            Action::Show => message(
                "Показать перенос строк в Блокноте",
                "Show word wrap in Notepad",
            ),
            Action::Enable => message(
                "Включить перенос строк в Блокноте",
                "Enable word wrap in Notepad",
            ),
            Action::Disable => message(
                "Выключить перенос строк в Блокноте",
                "Disable word wrap in Notepad",
            ),
        };
        let reason = if req.intent.action == Action::Show {
            message(
                "Подсвечу пункт меню. Настройка останется прежней.",
                "I will highlight the menu item and leave the setting as it is.",
            )
        } else {
            message("Проверю исходное состояние. Изменю его только при необходимости и сверю результат.","I will check the current value, change it only if necessary and verify the result.")
        };
        self.0.bind(
            &window,
            Assessment::new(
                RiskLevel::Medium,
                label,
                format!("{} · {}", window.title, window.process),
                reason,
            )
            .with_scope("notepad"),
            true,
        )
    }
    async fn run(
        &self,
        args: Value,
        _approval: Approval,
        cancel: CancellationToken,
    ) -> Result<ToolOutput, ToolError> {
        let (ctx, req) = request(&args)?;
        let window = self.window(&req)?;
        let selected = ctx
            .orders
            .source(ctx.stamp, window.id)
            .ok_or(ToolError::Cancelled)?;
        let result = self
            .perform(window.id, req.intent.action, &ctx, &cancel)
            .await?;
        if cancel.is_cancelled()
            || (req.intent.action != Action::Show && !ctx.remember_notepad(selected.id))
        {
            return Err(ToolError::Cancelled);
        }
        Ok(result)
    }
}
