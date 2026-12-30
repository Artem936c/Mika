//! Question and commitment cues never cause any side effects. Matching
//! issue numbers only propose a pair; the owner has to confirm identity.
use super::{Incoming, Reason};
use regex::Regex;
use std::sync::LazyLock;

static KEY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b[a-zа-яё]{2,12}-[0-9]{1,12}\b").unwrap());
static DUE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:срок|дедлайн|deadline|due by)\b|\b(?:до|к|by)\s+(?:[0-9]|завтра|понедельник|вторник|сред|четверг|пятниц|tomorrow)").unwrap()
});
static ASK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:подскажи(?:те)?|прошу|ответь(?:те)?|пожалуйста|тебя|вас|could you|please)\b",
    )
    .unwrap()
});
static PROMISE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:(?:да|хорошо|ок)[,.\s]+)?(?:(?:я\s+)?(?:пришлю|сделаю|проверю|отправлю|отвечу|покажу|обещаю|уточню|вернусь)|i(?: will|'ll|’ll))\b").unwrap()
});

pub(super) fn reason(m: &Incoming) -> Reason {
    if m.outgoing {
        return if PROMISE.is_match(m.text.trim()) {
            Reason::Promise
        } else {
            Reason::Information
        };
    }
    let t = format!("{}\n{}", m.subject, m.text);
    if t.contains('?') {
        Reason::Question
    } else if DUE.is_match(&t) {
        Reason::Deadline
    } else if ASK.is_match(&t) {
        Reason::Addressed
    } else {
        Reason::Information
    }
}
pub(super) fn topic(m: &Incoming) -> Option<(String, String, String)> {
    if m.outgoing || m.text.len() > 1200 || !m.text.contains('?') || !m.can_reply {
        return None;
    }
    let clean = |s: &str| {
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    let mut keys = KEY
        .find_iter(&format!("{} {}", m.subject, m.text))
        .map(|x| x.as_str().to_lowercase())
        .collect::<Vec<_>>();
    keys.sort_unstable();
    keys.dedup();
    if keys.len() != 1 {
        return None;
    }
    let title = clean(
        KEY.replace_all(&m.subject, "")
            .trim_matches([' ', '[', ']', '-', ':']),
    );
    Some((keys.pop()?, title, clean(&m.text)))
}
pub(super) fn similar(a: &Incoming, b: &Incoming) -> bool {
    let left = topic(a);
    left.is_some() && left == topic(b)
}
