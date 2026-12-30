use super::*;
use mika_core::policy::{RuleDecision, RuleStore};
use mika_core::tools::RiskLevel;
use serde_json::json;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Scenario {
    Delivered,
    WrongMessage,
    Unknown,
    SwitchedAccount,
    ExistingDraft,
    UsernameChange,
    Denied,
    RecordOnly,
    PlanOnly,
    DelayedOwner,
    LateDraft,
}
#[derive(Default)]
pub(crate) struct Replay {
    pub calls: Mutex<Vec<String>>,
    pub paths: Mutex<Vec<PathBuf>>,
    fail: AtomicBool,
    pub waiting: CancellationToken,
    pub release: CancellationToken,
}
struct Script {
    mode: Scenario,
    replay: Arc<Replay>,
    queue: VecDeque<Value>,
}
fn user(n: i64, name: &str) -> Value {
    json!({"@type":"user","id":n,"type":{"@type":"userTypeRegular"},"usernames":{"active_usernames":[name]}})
}
fn chat() -> Value {
    json!({"@type":"chat","id":22,"type":{"@type":"chatTypePrivate","user_id":22},"title":"Алексей Новиков"})
}
fn incoming() -> Value {
    json!({"@type":"message","id":91,"chat_id":22,"date":1750000000,"is_outgoing":false,"edit_date":0,
    "sender_id":{"@type":"messageSenderUser","user_id":22},
    "content":{"@type":"messageText","text":{"@type":"formattedText","text":"Что с REL-24?"}}})
}
impl Json for Script {
    fn send(&mut self, req: &Value) -> Result<()> {
        let kind = req["@type"].as_str().unwrap();
        if !matches!(kind, "close" | "logOut") && req["@extra"] != "auth.me" {
            self.replay.calls.lock().push(kind.into());
        }
        if kind == "getMe" && req["@extra"] != "auth.me" && self.mode == Scenario::DelayedOwner {
            self.replay.waiting.cancel();
            for _ in 0..2500 {
                if self.replay.release.is_cancelled() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        let mut result = match kind {
            "getMe" if req["@extra"] != "auth.me" && self.mode == Scenario::SwitchedAccount => {
                user(51, "another")
            }
            "getMe" => user(11, "owner"),
            "getUser" if self.mode == Scenario::UsernameChange => user(22, "new_alias"),
            "getUser" => user(22, "real_alex"),
            "getChat" => {
                let mut chat = chat();
                if self.mode == Scenario::ExistingDraft {
                    chat["draft_message"] = json!({"@type":"draftMessage"});
                }
                chat
            }
            "getChats" => json!({"@type":"chats","chat_ids":[22],"total_count":1}),
            "getChatHistory" => {
                assert_eq!(req["chat_id"], 22);
                json!({"@type":"messages","total_count":1,"messages":[incoming()]})
            }
            "getMessage" => {
                let mut message = incoming();
                if self.mode == Scenario::WrongMessage {
                    message["content"]["text"]["text"] = json!("Другая тема");
                }
                message
            }
            "sendMessage" if req["input_message_content"]["@type"] == "inputMessageText" => {
                assert_eq!(req["chat_id"], 22);
                assert_eq!(req["reply_to"]["message_id"], 91);
                assert_eq!(req["input_message_content"]["text"]["text"], "Проверю");
                json!({"@type":"message","id":92,"chat_id":22,"is_outgoing":true,
                    "sender_id":{"@type":"messageSenderUser","user_id":11},
                    "reply_to":{"@type":"messageReplyToMessage","chat_id":22,"message_id":91},
                    "content":{"@type":"messageText","text":{"text":"Проверю"}}})
            }
            "sendMessage" => {
                let content = &req["input_message_content"];
                assert_eq!(content["@type"], "inputMessageVoiceNote");
                let path = PathBuf::from(content["voice_note"]["path"].as_str().unwrap());
                assert_eq!(
                    std::fs::read(&path).unwrap(),
                    include_bytes!("../../assets/mika-intro.ogg")
                );
                self.replay.paths.lock().push(path);
                assert_eq!(req["chat_id"], 22);
                if self.mode == Scenario::Unknown {
                    self.replay.fail.store(true, Ordering::Relaxed);
                    return Ok(());
                }
                let mut sent = json!({"@type":"message","id":33,"chat_id":22,"sender_id":{"@type":"messageSenderUser","user_id":11},
                  "is_outgoing":true,"content":{"@type":"messageVoiceNote","voice_note":{"duration":4}}});
                if self.mode == Scenario::WrongMessage {
                    sent["content"]["@type"] = json!("messageAudio");
                }
                sent
            }
            "close" | "logOut" => {
                json!({"@type":"updateAuthorizationState","authorization_state":{"@type":"authorizationStateClosed"}})
            }
            _ => panic!("unexpected request: {kind}"),
        };
        result["@extra"] = req["@extra"].clone();
        self.queue.push_back(result);
        if kind == "getChat" && self.mode == Scenario::LateDraft {
            self.queue.push_back(json!({"@type":"updateChatDraftMessage","chat_id":22,"draft_message":{"@type":"draftMessage"}}));
        }
        Ok(())
    }
    fn receive(&mut self, wait: f64) -> Result<Option<Value>> {
        if self.replay.fail.swap(false, Ordering::Relaxed) {
            return Err(Error::Protocol);
        }
        if self.queue.is_empty() && wait > 0. {
            std::thread::sleep(Duration::from_millis(3));
        }
        Ok(self.queue.pop_front())
    }
}
pub(crate) fn connect(env: &crate::ToolEnv, mode: Scenario) -> Arc<Replay> {
    if mode == Scenario::Denied {
        RuleStore::new(env.db.clone())
            .add(
                "messenger_send",
                "telegram",
                RuleDecision::Deny,
                RiskLevel::High,
            )
            .unwrap();
    }
    let temp = tempfile::tempdir().unwrap();
    let secrets = mika_core::secrets::MemorySecretStore::default();
    let login = login::Login::new(temp.path(), &secrets, 42, Secret::new("a".repeat(32))).unwrap();
    let replay = Arc::new(Replay::default());
    let script = Script {
        mode,
        replay: replay.clone(),
        queue: VecDeque::from([
            json!({"@type":"updateConnectionState","state":{"@type":"connectionStateReady"}}),
            json!({"@type":"updateUser","user":user(22,"real_alex")}),
            json!({"@type":"updateNewChat","chat":chat()}),
            json!({"@type":"updateAuthorizationState","authorization_state":{"@type":"authorizationStateReady"}}),
        ]),
    };
    let (handle, rx) = Handle::pair();
    let mut worker = worker::Worker::new(
        script,
        login,
        handle.status.clone(),
        handle.disconnect.clone(),
    );
    let status = handle.status.clone();
    *env.shared.voice_notes.personal.handle.lock() = Some(handle);
    std::thread::spawn(move || {
        let _ = worker.run(rx);
        drop(temp);
    });
    for _ in 0..200 {
        if status.lock().phase == "ready" {
            return replay;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("scripted login did not finish");
}
