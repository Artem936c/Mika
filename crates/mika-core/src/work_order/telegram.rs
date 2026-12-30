//! One local editor session for one saved visual command. A template may
//! supply a loop shape, never an owner instruction, body or recipient.
use super::{Goal, LocalRequest, ScrollBudget, WorkOrders};
use crate::{
    agent::Agent,
    flow::{Library, TelegramPath, Version},
    llm::ToolCall,
    quick::QuickAction,
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};
use tokio_util::sync::CancellationToken;

/// The instruction field is a new local message. A flow cannot combine its
/// stored draft with an additional boolean, name, button or activation.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum OwnerInput {
    Find { contact: String },
    Draft { contact: String, phrase: String },
    Instruction { original: String },
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Error {
    Busy,
    Input,
    Stopped,
    Stale,
    Blocked,
}

fn checked_name(contact: &str) -> Result<String, Error> {
    if contact.chars().count() > 90 || contact.chars().any(char::is_control) {
        return Err(Error::Input);
    }
    let mut words = contact.split_whitespace();
    let (Some(first), Some(last), None) = (words.next(), words.next(), words.next()) else {
        return Err(Error::Input);
    };
    if [first, last].iter().any(|word| {
        word.chars().count() < 2
            || word
                .split('-')
                .any(|part| part.is_empty() || !part.chars().all(char::is_alphabetic))
    }) {
        return Err(Error::Input);
    }
    Ok(format!("{first} {last}"))
}
fn instruction_route(original: &str) -> bool {
    original.chars().count() <= 1200
        && crate::quick::match_quick(original, crate::i18n::Lang::Ru, &["мика", "mika"])
            == Some(QuickAction::TelegramScroll)
}

fn bind(path: &TelegramPath, input: OwnerInput) -> Result<Goal, Error> {
    let mut goal = Goal::new("Telegram");
    match input {
        OwnerInput::Find { contact } if path.voice.is_none() && path.send.is_none() => {
            goal.chat_target = Some(checked_name(&contact)?);
        }
        OwnerInput::Draft { contact, phrase } if path.voice.is_some() && path.send.is_none() => {
            let name = checked_name(&contact)?;
            goal.voice_note =
                Some(crate::dispatch_once::Intent::draft(&name, &phrase).ok_or(Error::Input)?);
            goal.chat_target = Some(name);
        }
        OwnerInput::Instruction { original } if path.voice.is_some() && path.send.is_some() => {
            if !instruction_route(&original) {
                return Err(Error::Input);
            }
            goal = Goal::local_telegram(&original);
            if !goal.no_search
                || !goal.voice_note().is_some_and(|intent| {
                    intent.explicit_send() && Some(intent.target()) == goal.chat_target.as_deref()
                })
            {
                return Err(Error::Input);
            }
        }
        _ => return Err(Error::Input),
    }
    goal.title = crate::i18n::tr("telegramFlow.title");
    goal.no_search = true;
    goal.scroll_only = true;
    goal.chat_walk = Some(ScrollBudget::new(path.limit, path.seconds));
    Ok(goal)
}

struct Open {
    id: String,
    version: Version,
    request: Option<LocalRequest>,
    cancellation: CancellationToken,
}

#[derive(Default)]
pub struct TelegramRuns(Mutex<Option<Open>>);

struct Lease<'a>(&'a TelegramRuns, String);
impl Drop for Lease<'_> {
    fn drop(&mut self) {
        let mut slot = self.0 .0.lock();
        slot.take_if(|s| s.id == self.1);
    }
}

struct Claim<'a> {
    _lease: Lease<'a>,
    request: LocalRequest,
    goal: Goal,
    version: Version,
}

/// Echo only the fields of the local utterance. This does not confirm
/// a match in Telegram and cannot be used in place of an OwnerInput.
#[derive(Serialize)]
pub struct InstructionPreview {
    pub version: Version,
    pub contact: String,
    pub phrase: String,
}

#[derive(Serialize)]
pub struct Receipt {
    pub version: Version,
    pub status: String,
    pub scrolls: u16,
    pub note: Option<String>,
    pub message: String,
}

impl TelegramRuns {
    pub fn open(
        &self,
        orders: &WorkOrders,
        book: &Library<'_>,
        version: Version,
    ) -> Result<String, Error> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let request = orders.queue_local();
        TelegramPath::current(book, version).ok_or(Error::Stale)?;
        let mut slot = self.0.lock();
        if !request.is_current() {
            return Err(Error::Stopped);
        }
        if let Some(current) = slot.as_ref() {
            if current.request.is_none() {
                return Err(Error::Busy);
            }
            current.cancellation.cancel();
        }
        let id = NEXT.fetch_add(1, Ordering::Relaxed).to_string();
        *slot = Some(Open {
            id: id.clone(),
            version,
            cancellation: request.cancel_handle(),
            request: Some(request),
        });
        Ok(id)
    }
    fn revoke(&self, when: impl FnOnce(&Open) -> bool) {
        let mut slot = self.0.lock();
        if let Some(current) = slot.as_ref().filter(|entry| when(entry)) {
            current.cancellation.cancel();
            if current.request.is_some() {
                *slot = None
            }
        }
    }
    pub fn stop(&self) {
        self.revoke(|_| true)
    }
    pub fn close(&self, id: &str) {
        self.revoke(|entry| entry.id == id)
    }
    pub fn changed(&self, id: u64) {
        self.revoke(|entry| entry.version.id == id)
    }
    pub fn preview(
        &self,
        book: &Library<'_>,
        id: &str,
        original: &str,
    ) -> Result<InstructionPreview, Error> {
        let slot = self.0.lock();
        let current = slot.as_ref().filter(|s| s.id == id).ok_or(Error::Stale)?;
        let pending = current.request.as_ref().ok_or(Error::Busy)?;
        if !pending.is_current() {
            return Err(Error::Stopped);
        }
        let version = current.version;
        let path = TelegramPath::current(book, version).ok_or(Error::Stale)?;
        if path.send.is_none() || !instruction_route(original) {
            return Err(Error::Input);
        }
        let (contact, phrase) = crate::dispatch_once::send_preview(original).ok_or(Error::Input)?;
        if !pending.is_current() {
            return Err(Error::Stopped);
        }
        Ok(InstructionPreview {
            version,
            contact,
            phrase,
        })
    }

    fn claim(&self, book: &Library<'_>, id: &str, input: OwnerInput) -> Result<Claim<'_>, Error> {
        let mut slot = self.0.lock();
        let current = slot
            .as_mut()
            .filter(|entry| entry.id == id)
            .ok_or(Error::Stale)?;
        let request = current.request.as_ref().ok_or(Error::Busy)?;
        if !request.is_current() {
            return Err(Error::Stopped);
        }
        let path = TelegramPath::current(book, current.version).ok_or(Error::Stale)?;
        // An invalid entry can be corrected. After the handoff every result,
        // including a timeout or an unknown delivery, consumes the attempt.
        let goal = bind(&path, input)?;
        Ok(Claim {
            _lease: Lease(self, current.id.clone()),
            version: current.version,
            request: current.request.take().ok_or(Error::Busy)?,
            goal,
        })
    }

    pub async fn execute(
        &self,
        book: &Library<'_>,
        id: &str,
        input: OwnerInput,
        agent: &Agent,
    ) -> Result<Receipt, Error> {
        let claim = self.claim(book, id, input)?;
        let Claim {
            _lease,
            request,
            goal,
            version,
        } = claim;
        let name = goal.chat_target.clone().ok_or(Error::Input)?;
        let walk = goal.chat_walk.clone().ok_or(Error::Input)?;
        let title = goal.title.clone();
        let expected = match goal.voice_note() {
            None => "verified",
            Some(note) if note.explicit_send() => "sent",
            Some(_) => "draft",
        };
        let turn = request.orders.start_goal(goal, &request.queued);
        if !turn.start_local() || !request.is_current() {
            return Err(Error::Stopped);
        }
        let number = crate::journal::next_turn();
        let call = ToolCall {
            id: format!("telegram-flow-{number}"),
            name: "telegram_scroll".into(),
            arguments: serde_json::json!({"contact":name}),
        };
        let mut code = String::new();
        let mut note = None;
        let run = agent.handle_quick(
            &title,
            call,
            |done| {
                if let Some(data) = done.data.as_ref().filter(|_| done.ok) {
                    code = data
                        .get("telegram")
                        .and_then(|c| c.as_str())
                        .unwrap_or_default()
                        .to_owned();
                    if matches!(code.as_str(), "draft" | "unbound") {
                        note = data
                            .get("draft_id")
                            .and_then(|c| c.as_str())
                            .map(str::to_owned);
                    }
                }
                done.text.clone()
            },
            turn.token(),
        );
        let result = crate::journal::in_turn(number, turn.during(run)).await;
        let stopped = turn.token().is_cancelled() || !request.is_current();
        let ok = code == expected && !stopped && result.is_some();
        turn.finish(ok);
        if stopped {
            return Err(Error::Stopped);
        }
        let message = result.ok_or(Error::Stopped)?;
        if code.is_empty() {
            code = if walk.exhausted() { "limit" } else { "failed" }.into();
        } else if !ok && matches!(code.as_str(), "draft" | "sent" | "verified") {
            code = "unknown".into();
            note = None;
        }
        Ok(Receipt {
            version,
            status: code,
            scrolls: walk.used(),
            note,
            message,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const OWNER:&str="В Telegram полистай чаты без поиска, найди Алексея Новикова и отправь ему голосовое «Привет, я Мика и меня сильно прокачали»";

    fn setup() -> (crate::storage::Db, WorkOrders, Version) {
        let db = crate::storage::Db::open_in_memory().unwrap();
        let f=serde_json::from_value(json!({"v":1,"name":"отправь","phrase":"","no_search":true,"first":"s1",
            "params":[
              {"id":"p1","kind":"window","name":"Окно","preset":null},
              {"id":"p2","kind":"chat","name":"Личный чат","preset":null},
              {"id":"p3","kind":"text","name":"Фраза","preset":null}
            ],
            "nodes":[
              {"id":"s1","label":"","op":{"kind":"repeat","job":"scroll","until":"found","seconds":40,"limit":12,"input":"p1"},"next":"s2","fallback":"stop"},
              {"id":"s2","label":"","op":{"kind":"do","job":"draft_voice","args":["p2","p3"]},"next":"s3","fallback":"stop"},
              {"id":"s3","label":"","op":{"kind":"do","job":"send","args":["p2"]},"next":"s4","fallback":"stop"},
              {"id":"s4","label":"","op":{"kind":"do","job":"present","args":[]},"next":"end","fallback":"stop"}
            ]})).unwrap();
        let version = Library::new(&db).save(None, &f).unwrap();
        (db, WorkOrders::new(crate::EventBus::new(32)), version)
    }
    fn instruction(text: &str) -> OwnerInput {
        OwnerInput::Instruction {
            original: text.into(),
        }
    }
    fn draft() -> OwnerInput {
        OwnerInput::Draft {
            contact: "Алексей Новиков".into(),
            phrase: OWNER.into(),
        }
    }

    #[test]
    fn only_a_new_unambiguous_owner_imperative_can_authorize_delivery() {
        let (db, _, v) = setup();
        let mut path = TelegramPath::current(&Library::new(&db), v).unwrap();
        let explicit = bind(&path, instruction(OWNER)).unwrap();
        assert!(explicit.voice_note().unwrap().explicit_send());
        assert!(explicit.no_search && explicit.permits_tool("telegram_scroll"));
        assert!(!explicit.permits_tool("messenger_send"));
        assert_eq!(
            explicit.voice_note().unwrap().phrase(),
            crate::dispatch_once::INTRO
        );
        assert!(!explicit.title.contains("Новиков"));
        assert!(!explicit.title.contains("прокачали"));
        assert!(bind(&path, draft()).is_err());
        for changed in [
            OWNER.replace("отправь", "не отправь"),
            OWNER.replace("отправь", "запиши"),
            OWNER.replace("отправь", "отправить"),
            OWNER.replace("без поиска", "с поиском"),
            format!("Скажи, как {OWNER}"),
            format!("{OWNER}?"),
            OWNER.replace("Новикова", "Новикова или Ивана Иванова"),
        ] {
            assert!(bind(&path, instruction(&changed)).is_err(), "{changed}");
        }
        path.send = None;
        assert!(bind(&path, instruction(OWNER)).is_err());
        let only = bind(&path, draft()).unwrap();
        assert!(!only.voice_note().unwrap().explicit_send());
        assert_eq!(only.voice_note().unwrap().phrase(), OWNER);
        path.voice = None;
        assert!(bind(&path, draft()).is_err());
        let lookup = bind(
            &path,
            OwnerInput::Find {
                contact: "Алексей Новиков".into(),
            },
        )
        .unwrap();
        assert!(lookup.voice_note().is_none());
        assert!(!lookup.permits_tool("window_type"));
        for name in [
            "",
            "Алексей",
            "Алексей\nНовиков",
            "Алексей Новиков или Анна Новикова",
            "101 111",
            "@test id",
        ] {
            assert!(bind(
                &path,
                OwnerInput::Find {
                    contact: name.into()
                }
            )
            .is_err());
        }
        assert!(serde_json::from_value::<OwnerInput>(
            json!({"kind":"draft","contact":"A B","phrase":"test","send":true})
        )
        .is_err());
    }
    #[test]
    fn preview_reads_only_the_new_instruction_and_cannot_open_or_spend_a_task() {
        let (db, orders, v) = setup();
        let book = Library::new(&db);
        let host = TelegramRuns::default();
        let id = host.open(&orders, &book, v).unwrap();
        let spoken="В Телеграме без поиска найди Нину Орлову и отправь ей голосовое со словами Буду в семь.";
        for bad in [
            spoken.replace("отправь", "запиши"),
            spoken.replace("без поиска", "через поиск"),
            format!("{spoken} Отмена."),
        ] {
            assert!(host.preview(&book, &id, &bad).is_err());
        }
        let show = host.preview(&book, &id, spoken).unwrap();
        assert_eq!(show.contact, "Нину Орлову");
        assert_eq!(show.phrase, "Буду в семь.");
        assert_eq!(show.version, v);
        assert!(orders.active().is_empty());
        let again = host.preview(&book, &id, OWNER).unwrap();
        assert_eq!(again.contact, "Алексея Новикова");
        assert_eq!(again.phrase, crate::dispatch_once::INTRO);
        assert!(orders.active().is_empty());
        let claim = host.claim(&book, &id, instruction(spoken)).unwrap();
        assert_eq!(claim.goal.voice_note().unwrap().target(), show.contact);
        assert!(host.preview(&book, &id, OWNER).is_err());
        drop(claim);
        let changed = host.open(&orders, &book, v).unwrap();
        assert!(host.preview(&book, &id, OWNER).is_err());
        orders.stop_control();
        assert!(host.preview(&book, &changed, OWNER).is_err());
    }

    #[test]
    fn changed_revision_stop_and_stale_form_cannot_spend_a_new_attempt() {
        let (db, orders, v) = setup();
        let book = Library::new(&db);
        let host = TelegramRuns::default();
        let a = host.open(&orders, &book, v).unwrap();
        let b = host.open(&orders, &book, v).unwrap();
        host.close(&a);
        assert!(host.claim(&book, &a, instruction(OWNER)).is_err());
        assert!(host.claim(&book, &b, instruction("сделай")).is_err());
        let first = host.claim(&book, &b, instruction(OWNER)).unwrap();
        assert!(host.claim(&book, &b, instruction(OWNER)).is_err());
        assert!(host.open(&orders, &book, v).is_err());
        host.changed(v.id + 1);
        assert!(first.request.is_current());
        host.changed(v.id);
        assert!(!first.request.is_current());
        drop(first);
        assert!(host.claim(&book, &b, instruction(OWNER)).is_err());
        let c = host.open(&orders, &book, v).unwrap();
        orders.stop_control();
        assert!(host.claim(&book, &c, instruction(OWNER)).is_err());
        let d = host.open(&orders, &book, v).unwrap();
        let mut f = book.read(v).unwrap();
        f.name = "Изменено".into();
        book.save(Some(v), &f).unwrap();
        assert!(host.claim(&book, &d, instruction(OWNER)).is_err());
        assert!(host.open(&orders, &book, v).is_err());
    }
}
