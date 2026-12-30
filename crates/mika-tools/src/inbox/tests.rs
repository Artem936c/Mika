use super::*;
use async_trait::async_trait;
use mika_core::{
    gate::{Approval, Gate, GateDecision},
    tools::{Assessment, Permission},
    work_order::{Goal, OrderContext, Scope},
    EventBus,
};
use serde_json::Value;

struct Select;
#[async_trait]
impl Gate for Select {
    async fn check(&self, tool: &str, args: &Value, a: &Assessment) -> GateDecision {
        assert_eq!(tool, "inbox_read");
        assert!(args.is_null() && a.ephemeral && a.permission == Some(Permission::Inbox));
        GateDecision::Approved(Approval::for_tests())
    }
}
fn review() -> (OrderContext, Overview) {
    let orders = WorkOrders::new(EventBus::new(20));
    let id = orders.begin(Goal::new("Кому я ещё не ответил?"), Scope::default());
    let owner = OrderContext {
        orders: orders.clone(),
        stamp: orders.stamp(id).unwrap(),
    };
    (owner, Overview::new(orders))
}
async fn connect(actor: &OrderContext, book: &mut Overview, source: Endpoint) -> Feed {
    let permit = actor.during(source.authorize(&Select)).await.unwrap();
    book.add(permit).unwrap()
}
fn person() -> Endpoint {
    Endpoint::telegram(1, 11, "Я", "Алексей", false).unwrap()
}
fn folder() -> Endpoint {
    Endpoint::outlook("mine", "release", "me@ex.org", "Релиз").unwrap()
}
fn item(source: &Endpoint, n: i64, text: &str) -> Incoming {
    let (route, peer, label) = match &source.address {
        Address::Telegram { account, chat, .. } => (
            Route::telegram(*account, *chat, n).unwrap(),
            "11",
            "@aleksei",
        ),
        Address::Outlook { mailbox, folder } => (
            Route::outlook(mailbox, folder, &format!("item{n}")).unwrap(),
            "alex@ex.org",
            "alex@ex.org",
        ),
    };
    Incoming {
        route,
        version: format!("v{n}"),
        peer: peer.into(),
        author: label.into(),
        thread: "thread".into(),
        at: n + 1717000000,
        outgoing: false,
        subject: String::new(),
        text: text.into(),
        can_reply: true,
        reply: None,
    }
}
const ASK: &str = "Когда будет готов REL-24?";
const OTHER: &str = "Когда будет готов REL-25?";
#[tokio::test]
async fn inbox_revocation_removes_group_member() {
    for mail_first in [true, false] {
        let (actor, mut book) = review();
        let tg = connect(&actor, &mut book, person()).await;
        let m = connect(&actor, &mut book, folder()).await;
        let namesake = Endpoint::telegram(1, 12, "Я", "Алексей", false).unwrap();
        let unrelated = connect(&actor, &mut book, namesake.clone()).await;
        let a = item(&person(), 1, ASK);
        let b = item(&folder(), 2, ASK);
        let c = item(&person(), 3, OTHER);
        assert!(book
            .replace(&tg, vec![a.clone(), a.clone(), c.clone()])
            .is_ok());
        let before = book.view().revision;
        book.replace(&tg, vec![a.clone(), c]).unwrap();
        assert_eq!(book.view().revision, before);
        let hidden = Endpoint::outlook("mine", "child", "me@ex.org", "Релиз").unwrap();
        assert!(book.replace(&m, vec![item(&hidden, 4, "PRIVATE")]).is_err());
        assert!(book
            .replace(&tg, vec![item(&namesake, 5, "PRIVATE")])
            .is_err());
        book.replace(&m, vec![b.clone(), item(&folder(), 6, "Отправь мне файл")])
            .unwrap();
        let mut bystander = item(&namesake, 7, ASK);
        bystander.peer = "12".into();
        bystander.author = "Алексей".into();
        book.replace(&unrelated, vec![bystander]).unwrap();
        let v = book.view();
        assert_eq!(v.rows.len(), 5);
        assert_eq!(v.rows.iter().filter(|r| r.open).count(), 4);
        assert!(v.draft.is_none());
        let find = |slot| {
            v.rows
                .iter()
                .find(|r| r.slot == slot && r.text == ASK)
                .unwrap()
                .id
        };
        let (l, r) = (find(tg.slot), find(m.slot));
        assert_ne!(v.row(l).group, v.row(r).group);
        book.link(l, r, true).unwrap();
        let grouped = book.view();
        assert_eq!(grouped.row(l).group, grouped.row(r).group);
        assert_ne!(
            grouped.row(l).group,
            grouped.row(find(unrelated.slot)).group
        );
        assert!(book
            .link(
                r,
                v.rows.iter().find(|row| row.text == OTHER).unwrap().id,
                true
            )
            .is_err());
        book.link(l, r, false).unwrap();
        let v2 = book.view();
        assert_ne!(v2.row(l).group, v2.row(r).group);
        book.link(l, r, true).unwrap();
        let (remove, keep, id, other, late) = if mail_first {
            (&m, &tg, r, l, b)
        } else {
            (&tg, &m, l, r, a)
        };
        book.draft(id, "Только этому адресату").unwrap();
        let old = book.view();
        assert!(old.draft.is_some());
        actor.orders.revoke_widget(remove.binding);
        let next = book.view();
        assert!(next.revision > old.revision && next.draft.is_none());
        assert!(next.rows.iter().all(|row| row.slot != remove.slot));
        assert_eq!(next.row(other).group, other);
        assert!(book.replace(remove, vec![late.clone()]).is_err());
        assert!(book.draft(id, "Поздний ответ").is_err());
        book.draft(other, "Новый ответ").unwrap();
        book.remove(keep.slot).unwrap();
        assert!(book.view().draft.is_none());
        assert_eq!(book.view().rows.len(), 1);
        let fresh = connect(&actor, &mut book, remove.source.clone()).await;
        assert_ne!(fresh.slot, remove.slot);
        assert!(book.replace(remove, vec![late]).is_err());
        book.remove(unrelated.slot).unwrap();
        assert!(book.view().rows.is_empty());
        assert!(!serde_json::to_string(&book.view())
            .unwrap()
            .contains("PRIVATE"));
    }
}
impl View {
    fn row(&self, id: u64) -> &Row {
        self.rows.iter().find(|r| r.id == id).unwrap()
    }
}

#[tokio::test]
async fn same_subject_is_not_the_same_request_and_edits_invalidate_a_draft() {
    let (actor, mut book) = review();
    let tg = connect(&actor, &mut book, person()).await;
    let m = connect(&actor, &mut book, folder()).await;
    let a = item(&person(), 2, "REL-24 до 17:00?");
    let mut revised = a.clone();
    revised.version = "v2.edited".into();
    let mut b = item(&folder(), 3, "REL-24 до 19:00?");
    book.replace(&tg, vec![a.clone()]).unwrap();
    book.replace(&m, vec![b.clone()]).unwrap();
    let v = book.view();
    assert!(v.links.is_empty());
    let id = v.rows.iter().find(|r| r.slot == tg.slot).unwrap().id;
    book.draft(id, "Принято").unwrap();
    book.replace(&tg, vec![revised]).unwrap();
    assert!(book.view().draft.is_none());
    assert!(book.draft(id, "Изменённая ветка").is_err());
    b.text = a.text.clone();
    book.replace(&m, vec![b]).unwrap();
    assert_eq!(book.view().links.len(), 1);
    book.unavailable(&m);
    let down = book.view();
    assert_eq!(down.rows.len(), 1);
    assert!(down.links.is_empty());
    assert_eq!(down.feeds.len(), 2);
    assert!(down
        .feeds
        .iter()
        .any(|s| s.state == Availability::Unavailable));
}
#[tokio::test]
async fn explicit_reply_only_matches_the_original_thread_promises_and_manual_resolution() {
    let (actor, mut book) = review();
    let tg = connect(&actor, &mut book, person()).await;
    let q = item(&person(), 1, ASK);
    let mut a = item(&person(), 2, "Сделаю к пятнице");
    a.outgoing = true;
    a.thread = "another".into();
    a.reply = Some(q.route.clone());
    let info = item(&person(), 3, "Вышло обновление");
    book.replace(&tg, vec![q.clone(), a.clone(), info.clone()])
        .unwrap();
    let v = book.view();
    assert_eq!(v.rows.iter().filter(|r| r.open).count(), 2);
    a.thread = q.thread.clone();
    book.replace(&tg, vec![q, a, info]).unwrap();
    let v = book.view();
    assert_eq!(v.rows.iter().filter(|r| r.open).count(), 1);
    let id = v.rows.iter().find(|r| r.open).unwrap().id;
    assert_eq!(v.row(id).reason, Reason::Promise);
    book.resolve(id, true).unwrap();
    assert!(book.view().rows.iter().all(|r| !r.open));
    book.resolve(id, false).unwrap();
    assert!(book.view().row(id).open);
    actor.orders.revoke_widget(tg.binding);
    assert!(book.view().feeds.is_empty());
    assert!(book.view().rows.is_empty());
}

#[tokio::test]
async fn only_a_reviewed_reply_can_post_and_a_lost_receipt_is_never_replayed() {
    use mika_core::{dispatch_once::Delivery, storage::Db};
    let db = Db::open_in_memory().unwrap();
    let (actor, mut book) = review();
    let tg = connect(&actor, &mut book, person()).await;
    let a = item(&person(), 100, ASK);
    book.replace(&tg, vec![a.clone()]).unwrap();
    let id = book.view().rows[0].id;
    book.draft(id, "Ответ").unwrap();
    let ticket = book.view().draft.unwrap().ticket;
    book.draft(id, "Правка").unwrap();
    assert!(book.take_reply(ticket).is_err());
    let ticket = book.view().draft.unwrap().ticket;
    let reply = book.take_reply(ticket).unwrap();
    assert!(book.take_reply(ticket).is_err());
    let mut stale = a.clone();
    stale.thread = "wrong".into();
    assert!(reply.reserve(&db, &stale).is_err());
    let receipt = reply.reserve(&db, &a).unwrap();
    assert_eq!(receipt.status(&db), Ok(Delivery::Unknown));
    assert!(reply.reserve(&db, &a).is_err());
    book.complete(&reply, Delivery::Unknown);
    assert!(book.view().draft.is_none());
    assert!(book.draft(id, "Правка").is_err());
    book.replace(&tg, vec![a.clone()]).unwrap();
    assert!(book.draft(id, "Правка").is_err());
    assert!(book.view().row(id).outcome == Some(Outcome::Unknown));
    let b = item(&person(), 102, OTHER);
    book.replace(&tg, vec![b.clone()]).unwrap();
    let id = book.view().rows[0].id;
    book.draft(id, "Ответ").unwrap();
    let ticket = book.view().draft.unwrap().ticket;
    let late = book.take_reply(ticket).unwrap();
    actor.orders.revoke_widget(tg.binding);
    assert!(late.reserve(&db, &b).is_err());
}

#[tokio::test]
async fn telegram_probe_and_history_require_the_selected_profile_and_never_mark_read() {
    use crate::personal_telegram::testing::{connect as login, Scenario};
    for mode in [
        Scenario::Delivered,
        Scenario::ExistingDraft,
        Scenario::WrongMessage,
    ] {
        let (env, _) = crate::testing::env();
        let replay = login(&env, mode);
        let client = &env.shared.voice_notes.personal;
        let (actor, mut book) = review();
        let (mut choices, _) = client.inbox_chats().await.unwrap();
        assert_eq!(choices.len(), 1);
        assert_eq!(
            replay
                .calls
                .lock()
                .iter()
                .filter(|s| *s == "getChatHistory")
                .count(),
            0
        );
        let feed = connect(&actor, &mut book, choices.remove(0)).await;
        let (rows, partial) = client.inbox_read(&feed, &actor.orders).await.unwrap();
        assert!(!partial);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].text.contains("REL-24"));
        book.replace(&feed, rows).unwrap();
        let id = book.view().rows[0].id;
        book.draft(id, "Проверю").unwrap();
        let ticket = book.view().draft.unwrap().ticket;
        let reply = std::sync::Arc::new(book.take_reply(ticket).unwrap());
        let result = client.inbox_post(reply.clone(), env.db.clone()).await;
        if mode == Scenario::Delivered {
            assert_eq!(
                result.unwrap(),
                mika_core::dispatch_once::Delivery::Confirmed
            );
            assert!(client.inbox_post(reply, env.db.clone()).await.is_err());
        } else {
            assert!(result.is_err());
        }
        book.remove(feed.slot).unwrap();
        assert!(client.inbox_read(&feed, &actor.orders).await.is_err());
        let calls = replay.calls.lock();
        assert_eq!(
            calls.iter().filter(|s| *s == "sendMessage").count(),
            usize::from(mode == Scenario::Delivered)
        );
        assert_eq!(calls.iter().filter(|s| *s == "getChatHistory").count(), 1);
        assert!(!calls
            .iter()
            .any(|s| s.starts_with("view") || s.starts_with("search") || s == "openChat"));
    }
}

#[tokio::test]
async fn inbox_speech_binds_before_capture_and_loses_authority_on_blur_or_edit() {
    use mika_core::storage::Db;
    for phrase in [
        "не отправь этот черновик",
        "Отправь этот черновик?",
        "Проба, отправь этот черновик",
        "«отправь этот черновик»",
        "отправь черновик Алексею",
        "передай ему: отправь этот черновик",
    ] {
        assert!(!says_send(phrase), "{phrase}");
    }
    assert!(says_send("Мика, отправь этот черновик!"));
    assert!(says_send("Отправь этот черновик."));
    let db = Db::open_in_memory().unwrap();
    let (actor, mut book) = review();
    let feed = connect(&actor, &mut book, person()).await;
    let a = item(&person(), 101, ASK);
    book.replace(&feed, vec![a.clone()]).unwrap();
    let id = book.view().rows[0].id;
    book.draft(id, "Черновик").unwrap();
    let first = book.view().draft.unwrap().ticket;
    let visible = Preview::default();
    assert!(visible.capture().is_none());
    visible.pulse(1, Some(first));
    let denied = visible.capture().unwrap();
    visible.pulse(3, None);
    visible.pulse(2, Some(first));
    assert!(visible.capture().is_none());
    visible.pulse(4, Some(first));
    assert!(book.voice_reply(denied).is_err());
    let old = visible.capture().unwrap();
    book.draft(id, "Изменено").unwrap();
    assert!(book.voice_reply(old).is_err());
    let ticket = book.view().draft.unwrap().ticket;
    visible.pulse(5, Some(ticket));
    let lease = visible.capture().unwrap();
    visible.pulse(6, Some(ticket));
    let reply = book.voice_reply(lease).unwrap();
    visible.pulse(7, None);
    assert!(reply.reserve(&db, &a).is_err());
    assert!(!reply.spent());
    book.interrupted(&reply);
    let ticket = book.view().draft.unwrap().ticket;
    visible.pulse(8, Some(ticket));
    let reply = book.voice_reply(visible.capture().unwrap()).unwrap();
    assert!(reply.reserve(&db, &a).is_ok());
    assert!(reply.reserve(&db, &a).is_err());
}
