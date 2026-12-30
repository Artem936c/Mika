//! A temporary shortlist of chats the user wants to choose. A display name
//! never grants access, triggers a draft or selects a recipient.

use std::sync::Arc;

use async_trait::async_trait;
use mika_core::gate::Approval;
use mika_core::llm::ToolSpec;
use mika_core::tools::{
    arg_str, arg_str_opt, spec, Assessment, RiskLevel, Tool, ToolError, ToolOutput,
};
use parking_lot::Mutex;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::util::{arg_u64, failed, schema};

/// Longest watch, minutes.
pub const MAX_MINUTES: u64 = 240;
const DEFAULT_MINUTES: u64 = 60;

/// One person whose messages she answers for a while.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Watch {
    pub contact: String,
    /// How to answer, in the user's words: «скажи, что я занят».
    pub note: String,
    /// Unix seconds when the watch ends.
    pub until: i64,
}

/// Local selection requests, completely separate from message routes.
#[derive(Clone, Default)]
pub struct ChatWatches(Arc<Mutex<Vec<Watch>>>);

fn now() -> i64 {
    chrono::Local::now().timestamp()
}

/// Lower case words without punctuation.
fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

impl ChatWatches {
    pub fn start(&self, contact: &str, note: &str, minutes: u64, at: i64) {
        let mut list = self.0.lock();
        list.retain(|w| !w.contact.eq_ignore_ascii_case(contact) && w.contact != contact);
        list.push(Watch {
            contact: contact.trim().to_string(),
            note: note.trim().to_string(),
            until: at + minutes.clamp(1, MAX_MINUTES) as i64 * 60,
        });
    }

    /// True when a watch was removed.
    pub fn stop(&self, contact: &str) -> bool {
        let want = words(contact);
        let mut list = self.0.lock();
        let before = list.len();
        list.retain(|w| words(&w.contact) != want);
        list.len() != before
    }

    pub fn stop_all(&self) {
        self.0.lock().clear();
    }

    /// The watches still running at `at`; ended ones are dropped.
    pub fn active(&self, at: i64) -> Vec<Watch> {
        let mut list = self.0.lock();
        list.retain(|w| w.until > at);
        list.clone()
    }
}

pub struct ChatWatchTool(pub ChatWatches);

#[async_trait]
impl Tool for ChatWatchTool {
    fn spec(&self) -> ToolSpec {
        spec(
            "chat_watch",
            "Временно добавить имя в список для выбора чатов Telegram. Имя не даёт доступа к переписке. Для чтения нужен выбор аккаунта и чата в поручении. start — добавить имя, stop — убрать, list — показать список.",
            schema(
                &[
                    ("action", "string", "one of: start, stop, list"),
                    ("contact", "string", "Имя собеседника, как в Telegram"),
                    ("note", "string", "Как отвечать, словами пользователя"),
                    ("minutes", "integer", "Сколько минут следить, по умолчанию 60, не больше 240"),
                ],
                &["action"],
            ),
        )
    }

    fn assess(&self, args: &Value) -> Result<Assessment, ToolError> {
        let action = arg_str(args, "action")?;
        let (summary, target) = match action {
            "list" => (
                "Показать список для выбора чатов".to_string(),
                "список".to_string(),
            ),
            "start" | "stop" => {
                let contact = arg_str_opt(args, "contact").unwrap_or("").trim();
                if contact.is_empty() && action == "start" {
                    return Err(ToolError::BadArguments("нужно имя contact".into()));
                }
                let what = if action == "start" {
                    "Добавить чат в список для выбора"
                } else {
                    "Убрать из списка для выбора"
                };
                let who = if contact.is_empty() {
                    "все чаты"
                } else {
                    contact
                };
                (what.to_string(), who.to_string())
            }
            other => {
                return Err(ToolError::BadArguments(format!(
                    "неизвестное действие {other}"
                )))
            }
        };
        Ok(Assessment::new(
            RiskLevel::Low,
            summary,
            target,
            "временный список не даёт доступа к сообщениям",
        )
        .with_scope(action))
    }

    async fn run(
        &self,
        args: Value,
        _a: Approval,
        _c: CancellationToken,
    ) -> Result<ToolOutput, ToolError> {
        let at = now();
        match arg_str(&args, "action")? {
            "start" => {
                let contact = arg_str(&args, "contact")?.trim().to_string();
                let note = arg_str_opt(&args, "note").unwrap_or("");
                let minutes = arg_u64(&args, "minutes").unwrap_or(DEFAULT_MINUTES);
                self.0.start(&contact, note, minutes, at);
                Ok(ToolOutput::new(format!(
                    "Добавила «{contact}» в список на {} мин. Для чтения выбери аккаунт и точный чат Telegram. Автоматических ответов нет.",
                    minutes.clamp(1, MAX_MINUTES)
                )))
            }
            "stop" => {
                let contact = arg_str_opt(&args, "contact").unwrap_or("").trim();
                if contact.is_empty() {
                    self.0.stop_all();
                    return Ok(ToolOutput::new("Очистила список для выбора чатов."));
                }
                if self.0.stop(contact) {
                    Ok(ToolOutput::new(format!("Убрала «{contact}» из списка.")))
                } else {
                    Err(failed(format!("«{contact}» нет в списке")))
                }
            }
            _ => {
                let list = self.0.active(at);
                if list.is_empty() {
                    return Ok(ToolOutput::new("Список для выбора чатов пуст."));
                }
                let lines: Vec<String> = list
                    .iter()
                    .map(|w| format!("«{}» ещё {} мин", w.contact, (w.until - at + 59) / 60))
                    .collect();
                Ok(ToolOutput::new(format!(
                    "К выбору чатов — {}.",
                    lines.join("; ")
                )))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::run;
    use serde_json::json;

    #[test]
    fn shortlist_expires_without_becoming_a_source_grant() {
        let w = ChatWatches::default();
        w.start("Алексей Новиков", "я на встрече", 30, 1000);
        assert_eq!(w.active(1001).len(), 1);
        assert_eq!(w.active(1001)[0].note, "я на встрече");
        assert!(w.active(1000 + 30 * 60).is_empty());
        w.start("Аня", "", 9999, 0);
        assert_eq!(w.active(0)[0].until, MAX_MINUTES as i64 * 60);
        assert!(w.stop("аня"));
        assert!(!w.stop("аня"));
    }

    #[tokio::test]
    async fn the_tool_starts_lists_and_stops() {
        let w = ChatWatches::default();
        let tool = ChatWatchTool(w.clone());
        let out = run(
            &tool,
            json!({"action": "start", "contact": "Аня", "minutes": 15}),
        )
        .await
        .unwrap()
        .text;
        assert!(out.contains("15 мин"), "{out}");
        assert!(
            out.contains("выбери аккаунт") && !out.contains("предложу ответ"),
            "{out}"
        );
        let list = run(&tool, json!({"action": "list"})).await.unwrap().text;
        assert!(list.contains("«Аня» ещё 15 мин"), "{list}");
        run(&tool, json!({"action": "stop"})).await.unwrap();
        assert!(w.active(now()).is_empty());
        assert!(tool.assess(&json!({"action": "start"})).is_err());
        assert_eq!(
            tool.assess(&json!({"action": "list"})).unwrap().level,
            RiskLevel::Low
        );
    }
}
