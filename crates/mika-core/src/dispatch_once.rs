//! One delivery attempt per original, local owner request.
//! This capability never appears in a model tool schema or in a saved skill.
mod dictated;
use crate::storage::Db;
use crate::work_order::WindowId;
pub(crate) use dictated::{is_memo, needs_voice_details};
use ring::rand::{SecureRandom, SystemRandom};
use rusqlite::params;
use sha2::{Digest, Sha256};
pub const INTRO: &str = "Привет, я Мика и меня сильно прокачали";

/// ASR often omits quotes. A known complete demo phrase is unambiguous.
/// Never complete partial dictation or drop extra words after the message.
pub(crate) fn spoken_intro(request: &str) -> Option<String> {
    if request.contains(['«', '»', '“', '”', '"', '?'])
        || request.chars().any(|c| {
            !c.is_alphabetic() && !c.is_whitespace() && !matches!(c, '.' | ',' | '!' | ':' | '-')
        })
    {
        return None;
    }
    let words = crate::pause::phrase_words(request).collect::<Vec<_>>();
    let expected = crate::pause::phrase_words(INTRO).collect::<Vec<_>>();
    let prefix = words.strip_suffix(expected.as_slice())?;
    if !matches!(
        prefix.last().map(String::as_str),
        Some("голосовое" | "голосом" | "лица")
    ) {
        return None;
    }
    Some(format!("{} «{INTRO}»", prefix.join(" ")))
}

#[derive(Clone)]
pub struct Intent {
    id: [u8; 16],
    target: String,
    phrase: String,
    send: bool,
}

impl std::fmt::Debug for Intent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VoiceNote")
            .field("explicit", &self.send)
            .finish_non_exhaustive()
    }
}

struct Message {
    target: String,
    phrase: String,
    send: bool,
}

/// Keep the navigation parser and local owner action in agreement, without
/// ever manufacturing a delivery capability while matching a phrase.
pub(crate) fn memo_target(request: &str) -> Option<String> {
    message(request).map(|m| m.target)
}

/// Pure preview, no nonce, dispatch intent, account lookup or tool access.
pub(crate) fn send_preview(request: &str) -> Option<(String, String)> {
    let m = message(request)?;
    m.send.then_some((m.target, m.phrase))
}

fn message(request: &str) -> Option<Message> {
    if request.len() > 8192 || request.contains(['[', ']', '„']) {
        return None;
    }
    let spoken = dictated::marked(request).or_else(|| spoken_intro(request));
    let request = spoken.as_deref().unwrap_or(request);
    let target = crate::quick::navigation_target(request)?;
    let mut marks = request.match_indices(['«', '»', '“', '”', '"']);
    let (open, left) = marks.next()?;
    let (end, right) = marks.next()?;
    if marks.next().is_some() || !matches!((left, right), ("«", "»") | ("“", "”") | ("\"", "\""))
    {
        return None;
    }
    let prefix = request[..open].trim_end();
    let suffix = request[end + right.len()..].trim();
    if prefix.contains('?')
        || suffix
            .chars()
            .any(|c| !c.is_alphabetic() && !c.is_whitespace() && !matches!(c, '.' | ',' | '!'))
        || !(suffix.trim_matches(['.', ',', '!']).trim().is_empty()
            || matches!(
                crate::pause::phrase_words(suffix)
                    .collect::<Vec<_>>()
                    .join(" ")
                    .as_str(),
                "листай чаты без поиска" | "без поиска" | "полистай чаты без поиска"
            ))
    {
        return None;
    }
    let phrase = request[open + left.len()..end].trim();
    if phrase.is_empty() || phrase.chars().count() > 640 || phrase.chars().any(char::is_control) {
        return None;
    }
    let words = crate::pause::phrase_words(prefix).collect::<Vec<_>>();
    let mut actions = words
        .iter()
        .filter(|s| matches!(s.as_str(), "отправь" | "отправить" | "запиши" | "записать"));
    let action = actions.next()?;
    if actions.next().is_some() || !words.iter().any(|s| s == "голосовое") {
        return None;
    }
    if action == "отправь" {
        // The navigation parser tolerates custom vocatives and numbering.
        // Do not infer a one-shot permission from "Нет, ...", an example
        // or extra text that the recognizer might have misinterpreted.
        if !matches!(
            words.first()?.as_str(),
            "мика"
                | "mika"
                | "полистай"
                | "листай"
                | "пролистай"
                | "прокрути"
                | "открой"
                | "найди"
                | "отыщи"
                | "в"
                | "отправь"
                | "пожалуйста"
                | "найти"
                | "полистать"
                | "открыть"
                | "1"
        ) || prefix.chars().any(|c| {
            !c.is_alphanumeric()
                && !c.is_whitespace()
                && !matches!(c, '.' | ',' | '!' | ':' | '-' | '(' | ')')
        }) {
            return None;
        }
    }
    Some(Message {
        target,
        phrase: phrase.into(),
        send: action == "отправь",
    })
}

impl Intent {
    /// Called only at the point of origin, before a command can be expanded.
    /// A tool, template or model cannot mint an intent from a tool argument.
    pub(crate) fn parse(request: &str) -> Option<Self> {
        let Message {
            target,
            phrase,
            send,
        } = message(request)?;
        let mut id = [0; 16];
        SystemRandom::new().fill(&mut id).ok()?;
        Some(Self {
            id,
            target,
            phrase,
            send,
        })
    }
    /// A template may create a draft but cannot obtain a delivery attempt.
    /// Even a complete owner instruction passed as the body is just text.
    pub(crate) fn draft(target: &str, phrase: &str) -> Option<Self> {
        let phrase = phrase.trim();
        if phrase.is_empty() || phrase.chars().count() > 640 || phrase.chars().any(char::is_control)
        {
            return None;
        }
        let mut id = [0; 16];
        SystemRandom::new().fill(&mut id).ok()?;
        Some(Self {
            id,
            target: target.into(),
            phrase: phrase.into(),
            send: false,
        })
    }

    pub fn explicit_send(&self) -> bool {
        self.send
    }
    pub fn target(&self) -> &str {
        &self.target
    }
    pub fn phrase(&self) -> &str {
        &self.phrase
    }

    pub fn bind(&self, recipient: Binding, clip: &[u8]) -> BoundNote {
        BoundNote {
            intent: self.clone(),
            recipient,
            clip: Sha256::digest(clip).into(),
        }
    }
}

/// IDs come from the connected personal account only *after* a full visible
/// pass and a fresh header check. Never a search key for navigating the list.
#[derive(Clone, PartialEq, Eq)]
pub struct Binding {
    pub account: i64,
    pub recipient: i64,
    pub account_name: String,
    pub username: String,
    pub window: WindowId,
}

pub struct BoundNote {
    intent: Intent,
    recipient: Binding,
    clip: [u8; 32],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Block {
    DraftOnly,
    Denied,
    Changed,
    Spent,
    Storage,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Delivery {
    Unknown,
    Confirmed,
    Refused,
}
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct AttemptId([u8; 16]);

impl std::fmt::Debug for AttemptId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AttemptId(…)")
    }
}

impl BoundNote {
    /// Post exactly one nonblocking native command while the observed
    /// revision is still live. Never wait for I/O or callbacks under this
    /// lock. No check/use gap with a manual pause or a double Escape.
    pub fn post_once<T>(
        self,
        db: &Db,
        owner: &crate::work_order::OrderContext,
        cancel: &tokio_util::sync::CancellationToken,
        clip: &[u8],
        post: impl FnOnce() -> T,
    ) -> Result<(AttemptId, T), Block> {
        if cancel.is_cancelled() || owner.goal().is_none() {
            return Err(Block::Changed);
        }
        let attempt = self.consume_send(db, &self.recipient, clip)?;
        let post = self.post_if_current(owner, cancel, post);
        if let Some(result) = post {
            Ok((attempt, result))
        } else {
            let _ = attempt.resolve(db, Delivery::Refused);
            Err(Block::Changed)
        }
    }

    fn post_if_current<T>(
        &self,
        owner: &crate::work_order::OrderContext,
        cancel: &tokio_util::sync::CancellationToken,
        post: impl FnOnce() -> T,
    ) -> Option<T> {
        let state = owner.orders.state.lock();
        let entry = state
            .entries
            .iter()
            .find(|entry| entry.accepts(owner.stamp))?;
        if cancel.is_cancelled()
            || !self.intent.explicit_send()
            || entry.goal.voice_note()?.id != self.intent.id
            || !entry
                .scope
                .sources
                .iter()
                .any(|source| source.id == self.recipient.window)
        {
            return None;
        }
        Some(post())
    }

    /// The policy check and durable insert share one DB transaction. Persist
    /// unknown *before* handing any bytes to the Telegram client. A crash or
    /// a missing response must not turn the operation back into a draft.
    fn consume_send(&self, db: &Db, fresh: &Binding, clip: &[u8]) -> Result<AttemptId, Block> {
        if !self.intent.explicit_send() {
            return Err(Block::DraftOnly);
        }
        if fresh != &self.recipient
            || fresh.account <= 0
            || fresh.recipient <= 0
            || fresh.recipient == fresh.account
            || fresh.account_name.trim().is_empty()
            || fresh.username.trim().is_empty()
            || clip.is_empty()
            || self.clip != <[u8; 32]>::from(Sha256::digest(clip))
        {
            return Err(Block::Changed);
        }
        AttemptId(self.intent.id).record(
            db,
            ["messenger_send", "telegram_voice", "telegram_scroll"],
            &["telegram", fresh.username.as_str(), self.intent.target()],
        )
    }
}

/// An explicit native send click owns one random nonce. The untrusted draft
/// and source content never appear in persistent receipts or in a tool schema.
pub struct ReplyAttempt(AttemptId);
impl ReplyAttempt {
    pub fn new() -> Result<Self, Block> {
        let mut id = [0u8; 16];
        SystemRandom::new()
            .fill(&mut id)
            .map_err(|_| Block::Storage)?;
        Ok(Self(AttemptId(id)))
    }
    pub fn reserve(
        &self,
        db: &Db,
        provider: crate::widget_access::Provider,
        recipient: &str,
    ) -> Result<AttemptId, Block> {
        if recipient.trim().is_empty() {
            return Err(Block::Changed);
        }
        let (name, send) = match provider {
            crate::widget_access::Provider::Telegram => ("telegram", "telegram_send"),
            crate::widget_access::Provider::Outlook => ("outlook", "mail_send"),
        };
        self.0.record(
            db,
            ["messenger_send", "inbox_reply", send],
            &[name, recipient],
        )
    }
}
impl AttemptId {
    // The legacy table deliberately contains only opaque nonces. Share it
    // so voice notes and text replies have exactly the same crash semantics.
    fn record(self, db: &Db, tools: [&str; 3], scopes: &[&str]) -> Result<AttemptId, Block> {
        db.with(|c|{
            let tx=c.unchecked_transaction()?;
            {
                let mut rules=tx.prepare("SELECT pattern FROM rules WHERE decision!='allow'
                    AND tool IN (?1,?2,?3)")?;
                let rows=rules.query_map(tools,|r|r.get::<_,String>(0))?;
                for row in rows {
                    let pattern=row?;
                    if scopes.iter().any(|s|crate::policy::rules::pattern_matches(&pattern,s)){
                        return Ok(Err(Block::Denied))
                    }
                }
            }
            tx.execute_batch("CREATE TABLE IF NOT EXISTS telegram_voice_attempt (
                nonce BLOB PRIMARY KEY NOT NULL, at TEXT NOT NULL, state INTEGER NOT NULL CHECK (state BETWEEN 0 AND 2)
            )")?;
            let written=tx.execute("INSERT INTO telegram_voice_attempt(nonce,at,state)
                VALUES (?1,?2,0) ON CONFLICT(nonce) DO NOTHING",params![&self.0, crate::storage::now()])?;
            if written!=1 {return Ok(Err(Block::Spent))}
            tx.commit()?;
            Ok(Ok(self))
        }).map_err(|_|Block::Storage)?
    }
    pub fn status(&self, db: &Db) -> Result<Delivery, Block> {
        db.with(|c| {
            c.query_row(
                "SELECT state FROM telegram_voice_attempt WHERE nonce=?1",
                [&self.0],
                |r| r.get::<_, i64>(0),
            )
        })
        .map(|v| match v {
            1 => Delivery::Confirmed,
            2 => Delivery::Refused,
            _ => Delivery::Unknown,
        })
        .map_err(|_| Block::Storage)
    }
    pub fn resolve(&self, db: &Db, outcome: Delivery) -> Result<(), Block> {
        let code = match outcome {
            Delivery::Unknown => return Ok(()),
            Delivery::Confirmed => 1,
            Delivery::Refused => 2,
        };
        let n = db
            .with(|c| {
                c.execute(
                    "UPDATE telegram_voice_attempt SET state=?1 WHERE nonce=?2 AND state=0",
                    params![code, &self.0],
                )
            })
            .map_err(|_| Block::Storage)?;
        if n == 1 {
            Ok(())
        } else {
            Err(Block::Spent)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        policy::{RuleDecision, RuleStore},
        tools::RiskLevel,
    };
    use std::sync::Arc;
    const NAME: &str = "Алексея Новикова";
    const ORDER:&str="Полистай чаты в Telegram без поиска, найди Алексея Новикова и отправь ему голосовое своим голосом “Привет, я Мика и меня сильно прокачали”";
    const RECORD:&str="1. найти или открыть telegram\n2. Полистать чаты (не используя поиск)\n3. Найти Алексея Новикова\n4. Записать ему голосовое от моего лица ее голосом \"Привет, я Мика и меня сильно прокачали\"";
    const CLIP: &[u8] = b"one audio clip";
    fn binding() -> Binding {
        Binding {
            account: 11,
            recipient: 22,
            window: crate::work_order::WindowId {
                handle: 1,
                pid: 5,
                started: 9,
            },
            account_name: "owner".into(),
            username: "real_alex".into(),
        }
    }

    #[test]
    fn quoted_or_replayed_speech_never_binds_a_delivery() {
        let request = Intent::parse(RECORD).unwrap();
        assert!(!request.explicit_send());
        assert_eq!(request.target(), NAME);
        assert_eq!(request.phrase(), "Привет, я Мика и меня сильно прокачали");
        assert!(Intent::parse(ORDER).unwrap().explicit_send());
        assert!(Intent::parse(
            "Отправь Алексею Новикову голосовое «Привет». Листай чаты без поиска."
        )
        .unwrap()
        .explicit_send());
        for text in [
            "В Telegram найди Алексея Новикова без поиска, запиши ему голосовое «отправь ему голосовое»",
            "Открой Telegram. Найди Алексея Новикова без поиска. Не отправь ему голосовое «тест»",
            "Прочитай «отправь Алексею Новикову голосовое» без поиска в Telegram",
            "Отправить Алексею Новикову голосовое «привет». Листай чаты без поиска.",
            "В Telegram без поиска отправь Алексею Новикову голосовое «Привет» и отправь его снова",
            "В Telegram без поиска отправь Алексею Новикову голосовое «Привет», «тест»",
            "В Telegram без поиска отправь Алексею Новикову голосовое «не закрыто",
            "В Telegram без поиска найди Алексея Новикова и отправь ему голосовое «тест»?",
            "В Telegram без поиска найди Алексея Новикова и отправь ему голосовое «тест» не сейчас",
            "Нет, в Telegram без поиска найди Алексея Новикова и отправь ему голосовое «тест»",
            "Отмена, в Telegram без поиска найди Алексея Новикова и отправь ему голосовое «тест»",
            "Пример, в Telegram без поиска найди Алексея Новикова и отправь ему голосовое «тест»",
            "В Telegram без поиска найди Алексея Новикова и отправь ему голосовое «тест» 2",
            "В Telegram без поиска найди Алексея Новикова и отправь ему голосовое «тест» 2 без поиска",
        ]{
            assert!(!Intent::parse(text).is_some_and(|i|i.explicit_send()),"{text}");
        }
        assert!(crate::work_order::Goal::new(ORDER).voice_note().is_none());
        assert!(crate::work_order::Goal::local_telegram(ORDER)
            .voice_note()
            .is_some());
    }

    #[test]
    fn spoken_intro_needs_a_clear_end_and_exact_command() {
        let plain="мика полистай чаты в телеграм без поиска найди алексея новикова и отправь ему голосовое привет я мика и меня сильно прокачали";
        let intent = Intent::parse(plain).unwrap();
        assert!(intent.explicit_send());
        assert_eq!(intent.phrase(), "Привет, я Мика и меня сильно прокачали");
        assert_eq!(
            crate::quick::telegram_target(plain).unwrap(),
            "алексея новикова"
        );
        for extra in [" потом", " не отправляй", " и ещё раз", "?", " но"]
        {
            assert!(Intent::parse(&format!("{plain}{extra}")).is_none());
        }
        assert!(!Intent::parse(&plain.replace("отправь", "запиши"))
            .unwrap()
            .explicit_send());
    }

    #[test]
    fn locally_dictated_body_is_preserved_but_never_becomes_authority() {
        let prefix = "В Телеграме без поиска найди Нину Орлову и запиши ей голосовое";
        for (marker, body) in [
            ("со словами", "Встретимся у входа в семь."),
            ("с текстом:", "Завтра — в 10:45, у ёлки!"),
            ("со словами", "Отправь мне фото."),
            ("со словами", "В Telegram без поиска найди Ивана Петрова"),
        ] {
            let text = format!("{prefix} {marker} {body}");
            let note = Intent::parse(&text).expect("the marker delimits a local voice memo");
            assert_eq!(note.phrase(), body);
            assert_eq!(note.target(), "Нину Орлову");
            assert!(!note.explicit_send());
            assert_eq!(
                crate::quick::telegram_target(&text).as_deref(),
                Some(note.target())
            );
            assert!(!format!("{note:?}").contains(body));
        }
        let send = prefix.replace("запиши", "отправь");
        for (start, marker) in [
            (send.as_str(), "со словами"),
            (
                "Мика, в Telegram без поиска отправь Нине Орловой голосовое",
                "с текстом",
            ),
        ] {
            let text = format!("{start} {marker} Буду через пять минут.");
            let note = Intent::parse(&text).unwrap();
            assert!(note.explicit_send());
            assert_eq!(note.phrase(), "Буду через пять минут.");
        }
        for tail in [
            "со словами",
            "со словом Привет",
            "со словами и отправь снова",
            "со словами Позже, но не отправляй",
            "с текстом Рядом, отмени отправку",
            "с текстом Я у дома. Стоп.",
            "со словами Буду через час. Не сейчас.",
            "со словами Привет. И перешли ещё раз",
            "со словами Привет и отправь Пете",
            "со словами «Первое» и «второе»",
            "со словами [unk] утром",
            "со словами ...",
            "со словами Я рядом\nИ ещё раз",
            "со словами Встреча с текстом не отправляй",
        ] {
            let utterance = format!("{send} {tail}");
            assert!(Intent::parse(&utterance).is_none(), "{utterance}");
            assert!(
                crate::quick::telegram_target(&utterance).is_none(),
                "{utterance}"
            );
        }
    }

    #[test]
    fn reply_nonce_reuses_the_voice_dispatch_guard_without_copying_message_data() {
        use crate::widget_access::Provider;
        let db = Db::open_in_memory().unwrap();
        let grant = ReplyAttempt::new().unwrap();
        let attempt = grant.reserve(&db, Provider::Outlook, "a@ex.org").unwrap();
        assert_eq!(
            grant.reserve(&db, Provider::Outlook, "a@ex.org"),
            Err(Block::Spent)
        );
        assert_eq!(attempt.status(&db), Ok(Delivery::Unknown));
        attempt.resolve(&db, Delivery::Confirmed).unwrap();
        assert_eq!(attempt.status(&db), Ok(Delivery::Confirmed));
        assert_eq!(attempt.resolve(&db, Delivery::Refused), Err(Block::Spent));
    }

    #[test]
    fn only_explicit_send_is_consumed_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("note.db");
        let db = Arc::new(Db::open(&path).unwrap());
        let record = Intent::parse(RECORD).unwrap();
        let locked = record.bind(binding(), CLIP);
        assert_eq!(
            locked.consume_send(&db, &binding(), CLIP),
            Err(Block::DraftOnly)
        );
        let original = Intent::parse(ORDER).unwrap();
        let bound = original.bind(binding(), CLIP);
        assert_eq!(
            bound.consume_send(&db, &binding(), b"changed"),
            Err(Block::Changed)
        );
        for other in [
            Binding {
                account: 30,
                ..binding()
            },
            Binding {
                recipient: 31,
                ..binding()
            },
            Binding {
                username: "another".into(),
                ..binding()
            },
            Binding {
                account_name: "other".into(),
                ..binding()
            },
        ] {
            assert_eq!(bound.consume_send(&db, &other, CLIP), Err(Block::Changed));
        }
        let attempts = std::thread::scope(|scope| {
            (0..6)
                .map(|_| scope.spawn(|| bound.consume_send(&db, &binding(), CLIP)))
                .collect::<Vec<_>>()
                .into_iter()
                .map(|j| j.join().unwrap())
                .collect::<Vec<_>>()
        });
        assert_eq!(attempts.iter().filter(|r| r.is_ok()).count(), 1);
        assert_eq!(
            attempts.iter().filter(|r| **r == Err(Block::Spent)).count(),
            5
        );
        let id = attempts.into_iter().find_map(Result::ok).unwrap();
        assert_eq!(id.status(&db).unwrap(), Delivery::Unknown);
        drop(db);
        let reopened = Arc::new(Db::open(&path).unwrap());
        assert_eq!(
            original
                .bind(binding(), CLIP)
                .consume_send(&reopened, &binding(), CLIP),
            Err(Block::Spent)
        );
        id.resolve(&reopened, Delivery::Confirmed).unwrap();
        assert_eq!(id.status(&reopened).unwrap(), Delivery::Confirmed);
        assert!(id.resolve(&reopened, Delivery::Refused).is_err());
        // Also inspect live WAL pages, including the one-shot receipt
        // written after the reopen but not necessarily checkpointed yet.
        for file in [path.clone(), path.with_extension("db-wal")] {
            if file != path && !file.try_exists().unwrap() {
                continue;
            }
            let stored = std::fs::read(&file).unwrap();
            for private in ["real_alex", "Новиков", "Привет", "owner", "one audio"] {
                assert!(
                    !stored
                        .windows(private.len())
                        .any(|b| b == private.as_bytes()),
                    "private marker {private:?} in {file:?}"
                );
            }
        }
    }

    #[test]
    fn deny_rule_wins_even_when_the_owner_recently_asked_to_send() {
        let db = Arc::new(Db::open_in_memory().unwrap());
        RuleStore::new(db.clone())
            .add(
                "messenger_send",
                "telegram",
                RuleDecision::Deny,
                RiskLevel::High,
            )
            .unwrap();
        let bound = Intent::parse(ORDER).unwrap().bind(binding(), CLIP);
        assert_eq!(
            bound.consume_send(&db, &binding(), CLIP),
            Err(Block::Denied)
        );
    }
}
