//! Locate a Russian spoken message without changing its spelling or
//! punctuation. A message body has no authority over recipient or delivery.
use crate::pause::phrase_words;

fn tokens(text: &str) -> Vec<(usize, &str)> {
    let mut offset = 0;
    let mut out = vec![];
    for word in text
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|s| !s.is_empty())
    {
        // Each slice is borrowed from text. Offsets must be byte positions
        // in the original, not in a lower-cased or punctuation-free copy.
        let i = offset + text[offset..].find(word).unwrap();
        out.push((i, word));
        offset = i + word.len();
    }
    out
}

fn unclear_send(text: &str) -> bool {
    let words = phrase_words(text).collect::<Vec<_>>();
    let w: Vec<_> = words.iter().map(String::as_str).collect();
    w.iter().any(|v| {
        matches!(
            *v,
            "отмена"
                | "отмени"
                | "отменить"
                | "стоп"
                | "остановись"
                | "подожди"
                | "погоди"
                | "отправь"
                | "отправить"
                | "запиши"
                | "записать"
                | "перешли"
                | "отправляй"
                | "отсылай"
                | "посылай"
                | "пересылай"
                | "удали"
                | "черновик"
                | "передумал"
                | "передумала"
        )
    }) || w.windows(2).any(|v| {
        matches!(
            v,
            ["не", "сейчас" | "надо" | "нужно"] | ["со", "словами"] | ["с", "текстом"]
        )
    }) || w.ends_with(&["и", "ещё", "раз"])
        || w.ends_with(&["и", "еще", "раз"])
        || w.last()
            .is_some_and(|v| matches!(*v, "но" | "или" | "нет" | "отбой"))
}

pub(super) fn marked(request: &str) -> Option<String> {
    if request.len() > 8192 || request.contains(['«', '»', '“', '”', '"', '„', '[', ']']) {
        return None;
    }
    let words = tokens(request);
    let mut start = None;
    for triple in words.windows(3) {
        if !matches!(
            triple[0].1.to_lowercase().as_str(),
            "голосовое" | "голосом" | "лица"
        ) {
            continue;
        }
        let a = triple[1];
        let b = triple[2];
        let delimiter = &request[triple[0].0 + triple[0].1.len()..a.0];
        let sep = &request[a.0 + a.1.len()..b.0];
        if !delimiter
            .chars()
            .all(|c| c.is_whitespace() || matches!(c, ',' | '.'))
            || !sep.chars().all(char::is_whitespace)
        {
            continue;
        }
        if matches!(
            (a.1.to_lowercase().as_str(), b.1.to_lowercase().as_str()),
            ("со", "словами") | ("с", "текстом")
        ) {
            if start.is_some() {
                return None;
            }
            start = Some((triple[0].0 + triple[0].1.len(), b.0 + b.1.len()));
        }
    }
    let (i, j) = start?;
    let prefix = &request[..i];
    let raw = &request[j..];
    if !raw.starts_with(|c: char| c.is_whitespace() || matches!(c, ':' | ',' | '.')) {
        return None;
    }
    let body = raw
        .trim_start_matches(|c: char| c.is_whitespace() || matches!(c, ':' | ',' | '.'))
        .trim_end();
    if !body.chars().any(char::is_alphanumeric)
        || body.chars().any(char::is_control)
        || phrase_words(request).any(|w| w == "unk")
        || (phrase_words(prefix).any(|w| w == "отправь") && unclear_send(body))
    {
        return None;
    }
    Some(format!("{prefix} «{body}»"))
}

pub(crate) fn is_memo(text: &str) -> bool {
    let mut voice = false;
    let mut action = false;
    let mut app = false;
    for word in phrase_words(text) {
        match word.as_str() {
            "голосовое" | "голосовую" | "голосовым" | "голосовуху" => {
                voice = true
            }
            "запиши"
            | "записать"
            | "отправь"
            | "отправить"
            | "отправляй"
            | "записывай"
            | "пошли"
            | "записывать" => action = true,
            "телеграм" | "телеграме" | "телеграмм" | "телеграмме" | "telegram" | "чаты" => {
                app = true
            }
            _ => {}
        }
    }
    voice && action && app
}

/// A request can omit the messenger and surname. Ask locally for the missing
/// details rather than letting a text-only tool act on a voice request.
/// This recognizer can only produce a hint. It cannot create a send intent.
pub(crate) fn needs_voice_details(text: &str, names: &[&str]) -> bool {
    let prefix = text.split(['«', '"', '“', '„']).next().unwrap_or_default();
    let words = crate::quick::trimmed(prefix, names);
    let words = words.iter().map(String::as_str).collect::<Vec<_>>();
    let Some((first, rest)) = words.split_first() else {
        return false;
    };
    let voice = |s: &&str| {
        matches!(
            *s,
            "голосовое" | "голосовым" | "голосовуху" | "аудиосообщение"
        )
    };
    if matches!(
        *first,
        "как"
            | "зачем"
            | "почему"
            | "объясни"
            | "расскажи"
            | "научи"
            | "покажи"
            | "можно"
            | "что"
    ) || matches!(*first, "запиши" | "отправь")
        && rest
            .iter()
            .take(4)
            .any(|w| matches!(*w, "заметку" | "цитату" | "текст" | "файл"))
    {
        return false;
    }
    if is_memo(prefix) {
        return true;
    }
    match *first {
        "отправь" | "пошли" | "пришли" | "отошли" | "запиши" => rest
            .iter()
            .take(8)
            .take_while(|s| !matches!(**s, "заметку" | "текст" | "файл" | "цитату" | "как"))
            .any(voice),
        "разрешаю" | "подтверждаю" | "да" => {
            rest.len() <= 5 && rest.iter().any(voice)
        }
        "голосовое" | "голосовуху" => {
            matches!(rest, ["нужно"] | ["отправь"] | ["запиши"])
        }
        _ => false,
    }
}
