use super::{Error, Result};
use mika_core::dispatch_once::{Binding, Delivery};
use mika_core::work_order::WindowId;
use serde_json::{json, Value};
use std::collections::HashMap;
/// Only handles read from the selected account label and the open private
/// header may be resolved. Row order and arbitrary message text are excluded.
#[derive(Clone)]
pub(crate) struct Visible {
    pub window: WindowId,
    owner: String,
    peer: String,
    title: String,
}

fn handle(value: &str) -> Option<String> {
    let value = value.strip_prefix('@').unwrap_or(value);
    ((3..=32).contains(&value.len())
        && value
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == b'_'))
    .then(|| value.to_ascii_lowercase())
}
fn normalized(title: &str) -> String {
    title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
impl Visible {
    pub fn new(window: WindowId, owner: &str, title: &str, peer: Option<&str>) -> Result<Self> {
        let label = owner.rsplit_once(" · ").map_or(owner, |(_, last)| last);
        let owner = handle(label.strip_prefix('@').ok_or(Error::Unbound)?).ok_or(Error::Unbound)?;
        let peer = peer.and_then(handle).ok_or(Error::Unbound)?;
        let title = normalized(title);
        if title.is_empty() || owner == peer {
            return Err(Error::Unbound);
        }
        Ok(Self {
            window,
            owner,
            peer,
            title,
        })
    }
}

fn id(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .filter(|v| (1..=9_007_199_254_740_991).contains(v))
}
pub(super) fn users(v: &Value) -> Vec<String> {
    if v["@type"] != "user"
        || v["type"]["@type"] != "userTypeRegular"
        || v["is_scam"] == true
        || v["is_fake"] == true
    {
        return vec![];
    }
    v["usernames"]["active_usernames"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().and_then(handle))
        .take(64)
        .collect()
}

/// Keep only active handles and numbers of private chats already supplied by
/// this session. No text, photos, contact list or message history is retained.
#[derive(Default)]
pub(super) struct Directory {
    users: HashMap<i64, Vec<String>>,
    chats: HashMap<i64, bool>,
    overflow: bool,
    pub changed: u64,
}
impl Directory {
    pub fn event(&mut self, update: &Value) {
        match update["@type"].as_str() {
            Some("updateUser") => {
                let user = &update["user"];
                if let Some(n) = id(&user["id"]) {
                    let names = users(user);
                    if names.is_empty() {
                        self.users.remove(&n);
                    } else if self.users.len() < 50000 || self.users.contains_key(&n) {
                        self.users.insert(n, names);
                    } else {
                        self.overflow = true;
                    }
                }
            }
            Some("updateNewChat") => {
                let chat = &update["chat"];
                if let Some(n) = id(&chat["id"]) {
                    if chat["type"]["@type"] == "chatTypePrivate"
                        && chat["type"]["user_id"] == n
                        && self.chats.len() < 50000
                    {
                        self.chats.insert(n, !chat["draft_message"].is_null());
                    } else {
                        self.chats.remove(&n);
                    }
                }
            }
            Some("updateChatDraftMessage") => {
                if let Some(entry) = id(&update["chat_id"]).and_then(|v| self.chats.get_mut(&v)) {
                    *entry = !update["draft_message"].is_null();
                }
            }
            Some("updateChatTitle" | "updateAuthorizationState") => {}
            _ => return,
        }
        self.changed = self.changed.wrapping_add(1);
    }
    fn unique(&self, name: &str) -> Result<i64> {
        if self.overflow {
            return Err(Error::Unbound);
        }
        let mut matches = self
            .users
            .iter()
            .filter(|(_, names)| names.iter().any(|s| s == name));
        match (matches.next(), matches.next()) {
            (Some((uid, _)), None) => Ok(*uid),
            _ => Err(Error::Unbound),
        }
    }
    pub fn lookup(&self, visible: &Visible) -> Result<i64> {
        let recipient = self.unique(&visible.peer)?;
        match self.chats.get(&recipient) {
            Some(false) => Ok(recipient),
            Some(true) => Err(Error::ExistingDraft),
            None => Err(Error::Unbound),
        }
    }
    pub fn validate(&self, v: &Visible, me: &Value, user: &Value, chat: &Value) -> Result<Binding> {
        let account = self.unique(&v.owner)?;
        let recipient = self.lookup(v)?;
        if account == recipient
            || me["id"] != account
            || user["id"] != recipient
            || !users(me).contains(&v.owner)
            || !users(user).contains(&v.peer)
            || chat["@type"] != "chat"
            || chat["id"] != recipient
            || chat["type"]["@type"] != "chatTypePrivate"
            || chat["type"]["user_id"] != recipient
            || normalized(chat["title"].as_str().unwrap_or_default()) != v.title
        {
            return Err(Error::Changed);
        }
        if !chat["draft_message"].is_null() {
            return Err(Error::ExistingDraft);
        }
        Ok(Binding {
            account,
            recipient,
            window: v.window,
            account_name: v.owner.clone(),
            username: v.peer.clone(),
        })
    }
}

fn seconds(millis: u32) -> u32 {
    ((millis + 500) / 1000).max(1)
}
pub(super) fn voice_request(b: &Binding, path: &str, millis: u32) -> Value {
    json!({
        "@type":"sendMessage",
        "chat_id":b.recipient,
        "input_message_content":{
            "@type":"inputMessageVoiceNote",
            "voice_note":{"@type":"inputFileLocal","path":path},
            "duration":seconds(millis),"waveform":""
        },
    })
}
pub(super) struct Receipt<'a> {
    binding: &'a Binding,
    millis: u32,
    pending: Option<i64>,
}
impl<'a> Receipt<'a> {
    pub fn new(binding: &'a Binding, millis: u32) -> Self {
        Self {
            binding,
            millis,
            pending: None,
        }
    }
    fn mine(&self, v: &Value) -> bool {
        v["@type"] == "message"
            && v["chat_id"] == self.binding.recipient
            && v["is_outgoing"] == true
            && v["sender_id"]["@type"] == "messageSenderUser"
            && v["sender_id"]["user_id"] == self.binding.account
            && v["content"]["@type"] == "messageVoiceNote"
            && v["content"]["voice_note"]["duration"] == seconds(self.millis)
            && v["id"].as_i64().is_some_and(|id| id != 0)
    }
    pub fn response(&mut self, v: &Value) -> Option<Delivery> {
        if v["@type"] == "error" {
            return Some(Delivery::Refused);
        }
        if !self.mine(v) {
            return Some(Delivery::Unknown);
        }
        if v["sending_state"].is_null() {
            return Some(Delivery::Confirmed);
        }
        match v["sending_state"]["@type"].as_str() {
            Some("messageSendingStatePending") => {
                self.pending = v["id"].as_i64();
                None
            }
            Some("messageSendingStateFailed") => Some(Delivery::Refused),
            _ => Some(Delivery::Unknown),
        }
    }
    pub fn update(&self, v: &Value) -> Option<Delivery> {
        let old = self.pending?;
        if v["old_message_id"] != old || !self.mine(&v["message"]) {
            return None;
        }
        match v["@type"].as_str() {
            Some("updateMessageSendSucceeded") if v["message"]["sending_state"].is_null() => {
                Some(Delivery::Confirmed)
            }
            Some("updateMessageSendFailed") => Some(Delivery::Refused),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn person(id: i64, name: &str) -> Value {
        json!({"@type":"user","id":id,"type":{"@type":"userTypeRegular"},"usernames":{"active_usernames":[name]}})
    }
    fn private() -> Value {
        json!({"@type":"chat","id":22,"type":{"@type":"chatTypePrivate","user_id":22},"title":"Алексей Новиков"})
    }
    fn listing() -> (Directory, Visible) {
        let mut directory = Directory::default();
        for user in [person(11, "owner"), person(22, "real_alex")] {
            directory.event(&json!({"@type":"updateUser","user":user}));
        }
        directory.event(&json!({"@type":"updateNewChat","chat":private()}));
        let visible = Visible::new(
            WindowId {
                handle: 8,
                pid: 18,
                started: 77,
            },
            "Артём · @Owner",
            "Алексей Новиков",
            Some("real_alex"),
        )
        .unwrap();
        (directory, visible)
    }
    #[test]
    fn ordinary_names_including_the_owner_never_resolve_to_a_tdlib_chat() {
        let (mut directory, visible) = listing();
        assert!(Visible::new(
            visible.window,
            "Артём",
            "Алексей Новиков",
            Some("real_alex")
        )
        .is_err());
        assert!(Visible::new(visible.window, "@owner", "Алексей Новиков", None).is_err());
        assert!(Visible::new(
            visible.window,
            "@owner",
            "Алексей Новиков",
            Some("@two people")
        )
        .is_err());
        assert!(Directory::default().lookup(&visible).is_err());
        assert_eq!(directory.lookup(&visible).unwrap(), 22);
        directory.event(&json!({"@type":"updateUser","user":person(30,"real_alex")}));
        assert!(directory.lookup(&visible).is_err());
        directory.event(&json!({"@type":"updateUser","user":person(30,"unrelated")}));
        assert_eq!(directory.lookup(&visible).unwrap(), 22);
        directory.event(&json!({"@type":"updateUser","user":person(22,"changed")}));
        assert!(directory.lookup(&visible).is_err());
    }
    #[test]
    fn validate_personal_account_against_visible_window_and_private_recipient() {
        let (directory, visible) = listing();
        let me = person(11, "OWNER");
        let peer = person(22, "real_alex");
        let chat = private();
        let binding = directory.validate(&visible, &me, &peer, &chat).unwrap();
        assert_eq!(binding.account, 11);
        assert_eq!(binding.recipient, 22);
        assert_eq!(binding.window, visible.window);
        for (path, replacement) in [
            ("/type/@type", json!("chatTypeSupergroup")),
            ("/title", json!("Другой")),
            ("/type/user_id", json!(1)),
            ("/id", json!(1)),
        ] {
            let mut wrong = chat.clone();
            *wrong.pointer_mut(path).unwrap() = replacement;
            assert!(directory.validate(&visible, &me, &peer, &wrong).is_err());
        }
        let mut occupied = chat.clone();
        occupied["draft_message"] = json!({"@type":"draftMessage"});
        assert!(matches!(
            directory.validate(&visible, &me, &peer, &occupied),
            Err(Error::ExistingDraft)
        ));
        let mut bot = peer.clone();
        bot["type"]["@type"] = json!("userTypeBot");
        for (account, user) in [
            (person(12, "owner"), peer.clone()),
            (person(11, "other"), peer.clone()),
            (me.clone(), bot),
            (me.clone(), person(42, "real_alex")),
        ] {
            assert!(directory
                .validate(&visible, &account, &user, &chat)
                .is_err());
        }
    }
    fn ack(id: i64, pending: bool) -> Value {
        let mut msg = json!({"@type":"message","id":id,"chat_id":22,"is_outgoing":true,
            "sender_id":{"@type":"messageSenderUser","user_id":11},
            "content":{"@type":"messageVoiceNote","voice_note":{"duration":4}}});
        if pending {
            msg["sending_state"] = json!({"@type":"messageSendingStatePending"});
        }
        msg
    }
    #[test]
    fn personal_delivery_waits_for_the_right_voice_note_and_sender() {
        let (d, v) = listing();
        let b = d
            .validate(
                &v,
                &person(11, "owner"),
                &person(22, "real_alex"),
                &private(),
            )
            .unwrap();
        let mut reply = Receipt::new(&b, 4200);
        let req = voice_request(&b, "note.ogg", 4200);
        assert_eq!(req["@type"], "sendMessage");
        assert_eq!(req["chat_id"], 22);
        let content = &req["input_message_content"];
        assert_eq!(content["@type"], "inputMessageVoiceNote");
        assert_eq!(content["voice_note"]["@type"], "inputFileLocal");
        assert_eq!(content["duration"], 4);
        assert!(content["caption"].is_null());
        assert_eq!(reply.response(&ack(44, true)), None);
        let update = json!({"@type":"updateMessageSendSucceeded","message":ack(66,false),"old_message_id":44});
        for (path, value) in [
            ("/old_message_id", json!(45)),
            ("/message/chat_id", json!(55)),
            ("/message/sender_id/user_id", json!(33)),
            ("/message/content/@type", json!("messageAudio")),
            ("/message/is_outgoing", json!(false)),
            ("/message/content/voice_note/duration", json!(15)),
        ] {
            let mut other = update.clone();
            *other.pointer_mut(path).unwrap() = value;
            assert_ne!(reply.update(&other), Some(Delivery::Confirmed));
        }
        assert_eq!(reply.update(&update), Some(Delivery::Confirmed));
        assert_eq!(
            reply.response(&json!({"@type":"error","code":403})),
            Some(Delivery::Refused)
        );
        assert_eq!(reply.response(&ack(66, false)), Some(Delivery::Confirmed));
    }
}
