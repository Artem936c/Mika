//! The same TDLib thread handles optional, explicitly opened inbox reviews.
//! Nothing auto-subscribes to message events or marks a message read.
use super::super::{protocol::users, Job, Personal};
use super::{Json, Worker};
use crate::inbox::{label, Address, Endpoint, Error, Feed, Incoming, Reply, Result};
use crate::inbox_source::Route;
use mika_core::{dispatch_once::Delivery, storage::Db, work_order::WorkOrders};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::oneshot;

type Answer<T> = oneshot::Sender<Result<T>>;
type Page = (Vec<Incoming>, bool);
type Choices = (Vec<Endpoint>, bool);
pub(in crate::personal_telegram) enum Request {
    Chats(Answer<Choices>),
    History(Feed, WorkOrders, Answer<Page>),
    Original(Feed, WorkOrders, Box<Incoming>, Answer<String>),
    Post(Arc<Reply>, Arc<Db>, Answer<Delivery>),
}
impl Personal {
    async fn query<T>(&self, job: impl FnOnce(Answer<T>) -> Request) -> Result<T> {
        let (tx, rx) = oneshot::channel();
        let sender = self
            .handle
            .lock()
            .as_ref()
            .filter(|h| !h.disconnect.is_cancelled() && h.status.lock().phase == "ready")
            .map(|h| h.sender.clone())
            .ok_or(Error::NoAccount)?;
        sender
            .try_send(Job::Inbox(Box::new(job(tx))))
            .map_err(|_| Error::Busy)?;
        rx.await.map_err(|_| Error::Unavailable)?
    }
    pub async fn inbox_chats(&self) -> Result<Choices> {
        self.query(Request::Chats).await
    }
    pub async fn inbox_read(&self, feed: &Feed, orders: &WorkOrders) -> Result<Page> {
        if !feed.valid(orders) {
            return Err(Error::Expired);
        }
        self.query(|tx| Request::History(feed.clone(), orders.clone(), tx))
            .await
    }
    pub async fn inbox_original(
        &self,
        feed: &Feed,
        item: &Incoming,
        orders: &WorkOrders,
    ) -> Result<String> {
        if !feed.valid(orders) {
            return Err(Error::Expired);
        }
        self.query(|tx| Request::Original(feed.clone(), orders.clone(), Box::new(item.clone()), tx))
            .await
    }
    pub async fn inbox_post(&self, reply: Arc<Reply>, db: Arc<Db>) -> Result<Delivery> {
        self.query(|tx| Request::Post(reply, db, tx)).await
    }
}
fn sender(v: &Value) -> Result<i64> {
    let user = &v["sender_id"];
    if user["@type"] != "messageSenderUser" {
        return Err(Error::Unavailable);
    }
    user["user_id"]
        .as_i64()
        .filter(|n| *n > 0)
        .ok_or(Error::Changed)
}
fn target(feed: &Feed) -> Result<(i64, i64, bool)> {
    match feed.source().address {
        Address::Telegram {
            account,
            chat,
            group,
        } => Ok((account, chat, group)),
        _ => Err(Error::Changed),
    }
}
fn endpoint(owner: &Value, chat: &Value) -> Result<Endpoint> {
    if owner["@type"] != "user"
        || owner["type"]["@type"] != "userTypeRegular"
        || chat["@type"] != "chat"
    {
        return Err(Error::Changed);
    }
    let me = owner["id"]
        .as_i64()
        .filter(|id| *id > 0)
        .ok_or(Error::Changed)?;
    let account = users(owner)
        .first()
        .map(|s| format!("@{s}"))
        .unwrap_or_else(|| format!("Telegram · {me}"));
    let id = chat["id"]
        .as_i64()
        .filter(|id| *id != me && *id != 0)
        .ok_or(Error::Changed)?;
    let group = match chat["type"]["@type"].as_str() {
        Some("chatTypePrivate") if chat["type"]["user_id"] == id && id > 0 => false,
        Some("chatTypeBasicGroup") if id < 0 => true,
        Some("chatTypeSupergroup") if id < 0 && chat["type"]["is_channel"] == false => true,
        _ => return Err(Error::Changed),
    };
    let caption = chat["title"]
        .as_str()
        .filter(|s| label(s, 256))
        .ok_or(Error::Changed)?;
    // Include the true chat number, even for two visually identical names.
    let name = format!("{} · {}", caption.chars().take(75).collect::<String>(), id);
    Endpoint::telegram(me, id, &account, &name, group).ok_or(Error::Changed)
}
fn topic(v: &Value) -> Result<String> {
    let topic = &v["topic_id"];
    if !topic.is_null() {
        if topic["@type"] != "messageTopicForum" {
            return Err(Error::Unavailable);
        }
        return topic["forum_topic_id"]
            .as_i64()
            .filter(|x| *x > 0)
            .map(|x| format!("forum:{x}"))
            .ok_or(Error::Changed);
    }
    Ok(format!(
        "main:{}",
        v["message_thread_id"].as_i64().unwrap_or_default()
    ))
}
fn decode(feed: &Feed, v: &Value, author: &str, allow: bool) -> Result<Incoming> {
    let (account, chat, group) = target(feed)?;
    let peer = sender(v)?;
    let outgoing = v["is_outgoing"].as_bool().ok_or(Error::Changed)?;
    if v["@type"] != "message"
        || v["chat_id"] != chat
        || outgoing != (peer == account)
        || (!group && !outgoing && peer != chat)
    {
        return Err(Error::Changed);
    }
    if v["content"]["@type"] != "messageText"
        || !v["sending_state"].is_null()
        || !v["self_destruct_type"].is_null()
        || v["can_be_saved"] == false
        || v["is_content_secret"] == true
    {
        return Err(Error::Unavailable);
    }
    let thread = topic(v)?;
    let id = v["id"].as_i64().filter(|n| *n > 0).ok_or(Error::Changed)?;
    let reply = &v["reply_to"];
    let reply = if reply["@type"] == "messageReplyToMessage"
        && (reply["chat_id"] == chat || reply["chat_id"] == 0)
    {
        reply["message_id"]
            .as_i64()
            .and_then(|id| Route::telegram(account, chat, id))
    } else {
        None
    };
    let text = v["content"]["text"]["text"]
        .as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= 32768)
        .ok_or(Error::Unavailable)?;
    let editable = thread == "main:0" || thread.starts_with("forum:");
    Ok(Incoming {
        route: Route::telegram(account, chat, id).ok_or(Error::Changed)?,
        peer: peer.to_string(),
        author: author.into(),
        thread,
        at: v["date"].as_i64().ok_or(Error::Changed)?,
        version: v["edit_date"].as_i64().ok_or(Error::Changed)?.to_string(),
        text: text.to_owned(),
        subject: String::new(),
        outgoing,
        reply,
        can_reply: allow
            && !outgoing
            && editable
            && v["via_bot_user_id"].as_i64().unwrap_or_default() == 0,
    })
}
impl<J: Json> Worker<J> {
    pub(super) fn inbox(&mut self, job: Request) {
        let until = Instant::now() + Duration::from_secs(15);
        match job {
            Request::Chats(tx) => {
                let result = self.choices(until, &|| tx.is_closed());
                let _ = tx.send(result);
            }
            Request::History(feed, orders, tx) => {
                let stop = || tx.is_closed() || !feed.valid(&orders);
                let result = self.history(&feed, until, &stop);
                let checked = if stop() { Err(Error::Expired) } else { result };
                let _ = tx.send(checked);
            }
            Request::Original(feed, orders, item, tx) => {
                let stop = || tx.is_closed() || !feed.valid(&orders);
                let result = self
                    .recheck(&feed, &item, until, &stop, false)
                    .map(|i| i.text);
                let checked = if stop() { Err(Error::Expired) } else { result };
                let _ = tx.send(checked);
            }
            Request::Post(reply, db, tx) => {
                let stop = || tx.is_closed() || reply.stop.is_cancelled();
                let result = self.post_text(&reply, &db, until, &stop);
                let _ = tx.send(result);
            }
        }
    }
    fn inspect(
        &mut self,
        request: Value,
        until: Instant,
        stop: &impl Fn() -> bool,
    ) -> Result<Value> {
        if stop() || Instant::now() >= until {
            return Err(Error::Expired);
        }
        self.read(request, until, stop)
            .map_err(|_| Error::Unavailable)
    }
    fn choices(&mut self, until: Instant, stop: &impl Fn() -> bool) -> Result<Choices> {
        let me = self.inspect(json!({"@type":"getMe"}), until, stop)?;
        let v = self.inspect(
            json!({"@type":"getChats","chat_list":{"@type":"chatListMain"},"limit":64}),
            until,
            stop,
        )?;
        let ids = v["chat_ids"].as_array().ok_or(Error::Unavailable)?;
        let mut list = vec![];
        let mut partial =
            ids.len() >= 64 || v["total_count"].as_u64().unwrap_or_default() > ids.len() as u64;
        for id in ids.iter().take(64) {
            let Some(n) = id.as_i64() else { continue };
            let chat = self.inspect(json!({"@type":"getChat","chat_id":n}), until, stop)?;
            if chat["id"] != n {
                return Err(Error::Changed);
            }
            if let Ok(source) = endpoint(&me, &chat) {
                if !list.contains(&source) {
                    list.push(source)
                }
            } else {
                partial = true
            }
        }
        Ok((list, partial))
    }
    fn bound(
        &mut self,
        feed: &Feed,
        until: Instant,
        stop: &impl Fn() -> bool,
        send: bool,
    ) -> Result<()> {
        let (_, chat, _) = target(feed)?;
        let me = self.inspect(json!({"@type":"getMe"}), until, stop)?;
        let dest = self.inspect(json!({"@type":"getChat","chat_id":chat}), until, stop)?;
        if &endpoint(&me, &dest)? != feed.source() || dest["has_protected_content"] == true {
            return Err(Error::Changed);
        }
        if send && !dest["draft_message"].is_null() {
            return Err(Error::Busy);
        }
        Ok(())
    }
    fn identify(
        &mut self,
        peer: i64,
        until: Instant,
        stop: &impl Fn() -> bool,
    ) -> Result<(String, bool)> {
        let user = self.inspect(json!({"@type":"getUser","user_id":peer}), until, stop)?;
        if user["id"] != peer || user["@type"] != "user" {
            return Err(Error::Changed);
        }
        let title = format!(
            "{} {}",
            user["first_name"].as_str().unwrap_or_default(),
            user["last_name"].as_str().unwrap_or_default()
        );
        let title = users(&user).first().map_or_else(
            || title.trim().chars().take(84).collect::<String>(),
            |s| format!("@{s}"),
        );
        let valid = user["type"]["@type"] == "userTypeRegular"
            && user["is_fake"] != true
            && user["is_scam"] != true
            && label(&title, 100);
        let safe = if valid { title } else { "Telegram".into() };
        Ok((format!("{safe} · {peer}"), valid))
    }
    fn history(&mut self, feed: &Feed, until: Instant, stop: &impl Fn() -> bool) -> Result<Page> {
        self.bound(feed, until, stop, false)?;
        let (account, chat, _) = target(feed)?;
        let v = self.inspect(
            json!({"@type":"getChatHistory","chat_id":chat,"from_message_id":0,
            "offset":0,"limit":32,"only_local":false}),
            until,
            stop,
        )?;
        let items = v["messages"].as_array().ok_or(Error::Changed)?;
        let mut partial =
            items.len() >= 32 || v["total_count"].as_u64().unwrap_or_default() > items.len() as u64;
        let mut authors = HashMap::from([(account, (feed.source().account().to_owned(), false))]);
        let mut rows = vec![];
        for v in items.iter().take(32) {
            if v["chat_id"] != chat {
                return Err(Error::Changed);
            }
            if v["content"]["@type"] != "messageText" {
                partial = true;
                continue;
            }
            let Ok(peer) = sender(v) else {
                partial = true;
                continue;
            };
            if let std::collections::hash_map::Entry::Vacant(entry) = authors.entry(peer) {
                entry.insert(self.identify(peer, until, stop)?);
            }
            let (author, allow) = &authors[&peer];
            match decode(feed, v, author, *allow) {
                Ok(item) => rows.push(item),
                Err(Error::Unavailable) => partial = true,
                Err(err) => return Err(err),
            }
        }
        Ok((rows, partial))
    }
    fn recheck(
        &mut self,
        feed: &Feed,
        item: &Incoming,
        until: Instant,
        stop: &impl Fn() -> bool,
        send: bool,
    ) -> Result<Incoming> {
        self.bound(feed, until, stop, send)?;
        let (account, chat, _) = target(feed)?;
        let id = item.route.telegram_id().ok_or(Error::Changed)?;
        let v = self.inspect(
            json!({"@type":"getMessage","chat_id":chat,"message_id":id}),
            until,
            stop,
        )?;
        if v["chat_id"] != chat || v["id"] != id {
            return Err(Error::Changed);
        }
        let peer = sender(&v)?;
        let (title, allow) = if peer == account {
            (feed.source().account().to_owned(), false)
        } else {
            self.identify(peer, until, stop)?
        };
        let fresh = decode(feed, &v, &title, allow)?;
        if &fresh != item {
            return Err(Error::Changed);
        }
        Ok(fresh)
    }
    fn post_text(
        &mut self,
        reply: &Reply,
        db: &Db,
        until: Instant,
        stop: &impl Fn() -> bool,
    ) -> Result<Delivery> {
        let feed = &reply.feed;
        let (_, chat, _) = target(feed)?;
        let fresh = self.recheck(feed, &reply.original, until, stop, true)?;
        let original = fresh.route.telegram_id().ok_or(Error::Changed)?;
        let tag = self.tag();
        let mut request = json!({"@type":"sendMessage","@extra":tag,"chat_id":chat,
            "reply_to":{"@type":"inputMessageReplyToMessage","message_id":original},
            "input_message_content":{"@type":"inputMessageText","clear_draft":false,
               "link_preview_options":{"@type":"linkPreviewOptions","is_disabled":true},
               "text":{"@type":"formattedText","text":reply.text,"entities":[]}}});
        if let Some(s) = fresh.thread.strip_prefix("forum:") {
            let id = s.parse::<i64>().map_err(|_| Error::Changed)?;
            request["topic_id"] = json!({"@type":"messageTopicForum","forum_topic_id":id});
            request["message_thread_id"] = json!(id);
        }
        // Refuse a draft or identity update queued while verifying the item.
        self.bound(feed, until, stop, true)?;
        if stop() || self.receive(0.).map_err(|_| Error::Changed)?.is_some() || self.live().is_err()
        {
            return Err(Error::Changed);
        }
        let receipt = reply.reserve(db, &fresh)?;
        let outcome = if stop() || self.disconnect.is_cancelled() {
            Delivery::Refused
        } else if self.pipe.send(&request).is_err() {
            Delivery::Unknown
        } else {
            self.wait_text(reply, &tag, stop)
        };
        receipt.resolve(db, outcome).map_err(|_| Error::Unknown)?;
        Ok(outcome)
    }
    fn wait_text(&mut self, reply: &Reply, tag: &str, stop: &impl Fn() -> bool) -> Delivery {
        let Ok((account, chat, _)) = target(&reply.feed) else {
            return Delivery::Unknown;
        };
        let Some(original) = reply.original.route.telegram_id() else {
            return Delivery::Unknown;
        };
        let start = Instant::now();
        let mut pending = None;
        while !stop()
            && !self.disconnect.is_cancelled()
            && start.elapsed() < Duration::from_secs(20)
        {
            let item = match self.receive(0.03) {
                Ok(Some(v)) => v,
                Ok(None) => continue,
                Err(_) => break,
            };
            let msg = if item["@extra"] == tag {
                if item["@type"] == "error" {
                    return Delivery::Refused;
                }
                &item
            } else if pending.is_some()
                && item["old_message_id"].as_i64() == pending
                && item["message"]["chat_id"] == chat
            {
                match item["@type"].as_str() {
                    Some("updateMessageSendFailed") => return Delivery::Refused,
                    Some("updateMessageSendSucceeded") => &item["message"],
                    _ => continue,
                }
            } else {
                continue;
            };
            if msg["@type"] != "message"
                || msg["chat_id"] != chat
                || sender(msg) != Ok(account)
                || msg["is_outgoing"] != true
                || msg["content"]["@type"] != "messageText"
                || msg["content"]["text"]["text"] != reply.text
                || msg["reply_to"]["@type"] != "messageReplyToMessage"
                || msg["reply_to"]["message_id"] != original
                || !(msg["reply_to"]["chat_id"] == chat || msg["reply_to"]["chat_id"] == 0)
                || topic(msg).as_ref() != Ok(&reply.original.thread)
            {
                break;
            }
            let Some(id) = msg["id"].as_i64().filter(|x| *x != 0) else {
                break;
            };
            if msg["sending_state"].is_null() && id > 0 {
                return Delivery::Confirmed;
            }
            if msg["sending_state"]["@type"] == "messageSendingStateFailed" {
                return Delivery::Refused;
            }
            if msg["sending_state"]["@type"] != "messageSendingStatePending" {
                break;
            }
            pending = Some(id);
        }
        Delivery::Unknown
    }
}
