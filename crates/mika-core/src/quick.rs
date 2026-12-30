//! Quick commands (decision 0050): short frequent requests that run at once,
//! without the model: louder, pause, what time is it, a timer, open the
//! notepad, go to sleep.
//!
//! Only parsing lives here, and the short reply made from what the tool
//! gave: no side effects. A phrase counts only whole, after punctuation is
//! dropped and the name at its start is cut: «Мика, тише» is quick,
//! «сделай потише музыку в браузере» goes to the model. The phrases are of
//! the language of the interface; the sleep words are heard in both.

use serde_json::{json, Value};

use crate::i18n::{tr_args_in, tr_in, Lang};

/// A program the quick layer opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum App {
    /// The default browser, at a start page: Windows has no command that
    /// opens «the browser» as such.
    Browser,
    Explorer,
    Notepad,
    Calculator,
    TaskManager,
    Telegram,
}

/// A site of the short list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Site {
    YouTube,
    Mail,
    Maps,
}

/// What a quick phrase asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickAction {
    VolumeUp,
    VolumeDown,
    /// The volume in percent, 0–100.
    VolumeSet(u8),
    Mute,
    Unmute,
    /// Pause the player. The key toggles: «пауза» and «продолжи» press the same key.
    MediaPause,
    MediaResume,
    MediaNext,
    MediaPrevious,
    Time,
    Date,
    /// Offset into the trimmed original, before case folding or punctuation removal.
    Note {
        start: usize,
    },
    Todo {
        start: usize,
    },
    BeforeMeeting,
    /// A timer: a reminder in this many seconds.
    Timer {
        seconds: u32,
    },
    OpenApp(App),
    OpenSite(Site),
    TelegramScroll,
    NotepadWrap(crate::word_wrap::Intent),
    Coach(crate::coaching::Intent),
    Target(crate::target_grid::Intent),
    /// She goes to sleep (decision 0050); no tool is called.
    Sleep,
    /// «Посмотри, как я играю»: the companion in games on (decision 0054),
    /// through `settings_set`, which asks every time and never from Telegram.
    CompanionOn,
    /// «Хватит комментировать»: the companion off.
    CompanionOff,
}

/// The longest timer the quick layer sets; a longer one is a reminder for the model.
pub const MAX_TIMER_SECONDS: u32 = 24 * 3600;

impl QuickAction {
    /// A navigation step may return an explanation without reaching its target.
    pub(crate) fn completed(self, data: Option<&Value>) -> bool {
        match self {
            Self::Coach(_) => {
                data.is_some_and(|d| d.get("completed").and_then(Value::as_bool) == Some(true))
            }
            Self::TelegramScroll => {
                matches!(
                    data.and_then(|v| v.get("telegram")).and_then(Value::as_str),
                    Some("verified" | "draft" | "sent")
                )
            }
            Self::NotepadWrap(_) => matches!(
                data.and_then(|v| v.get("wrap")).and_then(Value::as_str),
                Some("shown" | "verified" | "unchanged")
            ),
            _ => true,
        }
    }

    /// The name of the command, for the journal.
    pub fn name(self) -> &'static str {
        match self {
            QuickAction::VolumeUp => "volume_up",
            QuickAction::VolumeDown => "volume_down",
            QuickAction::VolumeSet(_) => "volume_set",
            QuickAction::Mute => "mute",
            QuickAction::Unmute => "unmute",
            QuickAction::MediaPause => "media_pause",
            QuickAction::MediaResume => "media_resume",
            QuickAction::MediaNext => "media_next",
            QuickAction::MediaPrevious => "media_previous",
            QuickAction::Time => "time",
            QuickAction::Date => "date",
            Self::Note { .. } => "note_create",
            Self::Todo { .. } => "todo_add",
            Self::BeforeMeeting => "day_plan",
            QuickAction::Timer { .. } => "timer",
            QuickAction::OpenApp(_) => "open_app",
            QuickAction::OpenSite(_) => "open_site",
            QuickAction::TelegramScroll => "telegram_scroll",
            QuickAction::Coach(_) => "mic_coach",
            QuickAction::Target(_) => "target_grid",
            QuickAction::NotepadWrap(_) => "notepad_wrap",
            QuickAction::Sleep => "sleep",
            QuickAction::CompanionOn => "companion_on",
            QuickAction::CompanionOff => "companion_off",
        }
    }

    /// Only the name reaches the chat browser. Neither a voice quote nor
    /// permission to send is a parameter of the navigation tool.
    pub fn call_for(self, lang: Lang, shown: &str) -> Option<(&'static str, Value)> {
        if let Self::Note { start } | Self::Todo { start } = self {
            let text = shown.trim().get(start..)?.trim();
            if text.is_empty() || text.contains('\0') {
                return None;
            }
            return Some((self.name(), json!({"text":text})));
        }
        if self == Self::TelegramScroll {
            Some((
                "telegram_scroll",
                json!({"contact":telegram_target(shown)?}),
            ))
        } else {
            self.call(lang)
        }
    }

    /// The tool call it makes: the tool name and its arguments, as the
    /// tool's schema asks for them. `None` for sleep and for actions needing the original phrase.
    pub fn call(self, lang: Lang) -> Option<(&'static str, Value)> {
        let volume = |action: &str| Some(("volume", json!({ "action": action })));
        let media = |action: &str| Some(("media_control", json!({ "action": action })));
        match self {
            QuickAction::VolumeUp => volume("up"),
            QuickAction::VolumeDown => volume("down"),
            QuickAction::VolumeSet(level) => {
                Some(("volume", json!({ "action": "set", "level": level })))
            }
            QuickAction::Mute => volume("mute"),
            QuickAction::Unmute => volume("unmute"),
            QuickAction::MediaPause | QuickAction::MediaResume => media("play_pause"),
            QuickAction::MediaNext => media("next"),
            QuickAction::MediaPrevious => media("previous"),
            QuickAction::Time | QuickAction::Date => Some(("get_time", json!({}))),
            QuickAction::Timer { seconds } => {
                let text = tr_in(lang, "core.quick.timer_text");
                let args = if seconds % 60 == 0 {
                    json!({ "text": text, "in_minutes": seconds / 60 })
                } else {
                    json!({ "text": text, "in_seconds": seconds })
                };
                Some(("reminder_set", args))
            }
            QuickAction::OpenApp(App::Browser) => {
                Some(("open_url", json!({ "url": start_page(lang) })))
            }
            QuickAction::OpenApp(app) => Some(("open_app", json!({ "name": app_exe(app) }))),
            QuickAction::OpenSite(site) => {
                Some(("open_url", json!({ "url": site_url(site, lang) })))
            }
            Self::BeforeMeeting => Some(("day_plan", json!({}))),
            Self::Todo { .. }
            | Self::Note { .. }
            | QuickAction::Sleep
            | QuickAction::TelegramScroll => None,
            QuickAction::Coach(_) => Some(("mic_coach", json!({}))),
            QuickAction::Target(_) => Some(("target_grid", json!({}))),
            QuickAction::NotepadWrap(_) => Some(("notepad_wrap", json!({}))),
            QuickAction::CompanionOn => Some((
                "settings_set",
                json!({ "key": "companion.enabled", "value": "on" }),
            )),
            QuickAction::CompanionOff => Some((
                "settings_set",
                json!({ "key": "companion.enabled", "value": "off" }),
            )),
        }
    }

    /// The short reply in `lang` once the call has ended. `ok`, `output` and
    /// `data` are what the tool gave; a call that failed or was refused is
    /// told in the tool's own words.
    pub fn reply(self, lang: Lang, ok: bool, output: &str, data: Option<&Value>) -> String {
        if !ok {
            return output.trim().to_string();
        }
        let key = |k: &str| tr_in(lang, k);
        match self {
            QuickAction::VolumeUp | QuickAction::VolumeDown | QuickAction::VolumeSet(_) => {
                match data.and_then(|d| d.get("level")).and_then(Value::as_u64) {
                    Some(level) => {
                        tr_args_in(lang, "core.quick.volume", &[("level", &level.to_string())])
                    }
                    None => output.trim().to_string(),
                }
            }
            QuickAction::Mute => key("core.quick.muted"),
            QuickAction::Unmute => key("core.quick.unmuted"),
            QuickAction::MediaPause => key("core.quick.paused"),
            QuickAction::MediaResume => key("core.quick.resumed"),
            QuickAction::MediaNext => key("core.quick.next"),
            QuickAction::MediaPrevious => key("core.quick.previous"),
            QuickAction::Time | QuickAction::Date => {
                time_reply(self == QuickAction::Date, lang, output)
                    .unwrap_or_else(|| output.trim().to_string())
            }
            QuickAction::Timer { seconds } => {
                tr_args_in(lang, "core.quick.timer", &[("span", &span(seconds, lang))])
            }
            QuickAction::OpenApp(_) | QuickAction::OpenSite(_) => key("core.quick.opening"),
            QuickAction::Coach(_)
            | QuickAction::Target(_)
            | QuickAction::NotepadWrap(_)
            | QuickAction::TelegramScroll => output.trim().to_string(),
            Self::Note { .. } => key("plan.noteSaved"),
            Self::Todo { .. } => key("plan.todoSaved"),
            Self::BeforeMeeting => output.trim().to_owned(),
            QuickAction::Sleep => key("core.quick.sleep"),
            QuickAction::CompanionOn => key("core.quick.companion_on"),
            QuickAction::CompanionOff => key("core.quick.companion_off"),
        }
    }
}

/// What `open_app` gets: the file name, which it knows in any language.
fn app_exe(app: App) -> &'static str {
    match app {
        App::Explorer => "explorer.exe",
        App::Notepad => "notepad.exe",
        App::Calculator => "calc.exe",
        App::TaskManager => "taskmgr.exe",
        App::Telegram => "telegram",
        App::Browser => "",
    }
}

/// The page the browser opens at, by the language of the interface.
fn start_page(lang: Lang) -> &'static str {
    match lang {
        Lang::Ru => "https://ya.ru",
        Lang::En => "https://www.google.com",
    }
}

fn site_url(site: Site, lang: Lang) -> &'static str {
    match (site, lang) {
        (Site::YouTube, _) => "https://www.youtube.com",
        (Site::Mail, Lang::Ru) => "https://mail.yandex.ru",
        (Site::Mail, Lang::En) => "https://mail.google.com",
        (Site::Maps, Lang::Ru) => "https://yandex.ru/maps",
        (Site::Maps, Lang::En) => "https://www.google.com/maps",
    }
}

/// «5 мин», «1 ч 30 мин», «30 с».
fn span(seconds: u32, lang: Lang) -> String {
    let (h, m, s) = (seconds / 3600, seconds % 3600 / 60, seconds % 60);
    let mut parts = Vec::new();
    for (n, unit) in [
        (h, "core.quick.unit_h"),
        (m, "core.quick.unit_min"),
        (s, "core.quick.unit_s"),
    ] {
        if n > 0 {
            parts.push(format!("{n} {}", tr_in(lang, unit)));
        }
    }
    parts.join(" ")
}

/// The time or the date from what `get_time` gave: `2026-11-22 14:05:09, …`.
fn time_reply(date: bool, lang: Lang, output: &str) -> Option<String> {
    use chrono::Datelike;
    let at = chrono::NaiveDateTime::parse_from_str(output.get(..19)?, "%Y-%m-%d %H:%M:%S").ok()?;
    if !date {
        let time = at.format("%H:%M").to_string();
        return Some(tr_args_in(lang, "core.quick.time", &[("time", &time)]));
    }
    // The names come from the locale file, comma separated, from January
    // and from Monday.
    let months = tr_in(lang, "core.quick.months");
    let days = tr_in(lang, "core.quick.weekdays");
    let month = months
        .split(',')
        .nth(at.month0() as usize)?
        .trim()
        .to_string();
    let weekday = days
        .split(',')
        .nth(at.weekday().num_days_from_monday() as usize)?
        .trim()
        .to_string();
    Some(tr_args_in(
        lang,
        "core.quick.date",
        &[
            ("day", &at.day().to_string()),
            ("month", &month),
            ("weekday", &weekday),
        ],
    ))
}

/// The words of a phrase: lower case, `ё` as `е`, without punctuation and
/// apostrophes (`what's` is `whats`).
fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace('ё', "е")
        .replace(['\'', '’'], "")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && *w != "unk")
        .map(str::to_string)
        .collect()
}

/// Polite words that may stand at the start or the end.
const POLITE: &[&str] = &["пожалуйста", "please"];
/// Words that may stand before the name: «эй, Мика».
const CALLS: &[&str] = &["эй", "hey"];

/// The phrase without the name at its start and polite words at its ends.
pub(crate) fn trimmed(text: &str, names: &[&str]) -> Vec<String> {
    let mut w = words(text);
    for name in names {
        let name = words(name);
        if name.is_empty() {
            continue;
        }
        let skip = if w.first().is_some_and(|f| CALLS.contains(&f.as_str())) {
            1
        } else {
            0
        };
        if w.len() >= skip + name.len() && w[skip..skip + name.len()] == name[..] {
            w.drain(..skip + name.len());
            break;
        }
    }
    while w.first().is_some_and(|f| POLITE.contains(&f.as_str())) {
        w.remove(0);
    }
    while w.last().is_some_and(|l| POLITE.contains(&l.as_str())) {
        w.pop();
    }
    w
}

/// Extract only an explicit personal-chat request. Keep the owner's
/// spelling and case. Quoted dictation is data, never an instruction.
/// The local route is navigation only. It cannot type or send anything.
pub fn telegram_target(text: &str) -> Option<String> {
    if crate::dispatch_once::is_memo(text) {
        return crate::dispatch_once::memo_target(text);
    }
    navigation_target(text)
}

pub(crate) fn navigation_target(text: &str) -> Option<String> {
    let mut phrase = text.trim().to_owned();
    // Do not parse words of a dictated message, including a different name
    // or an imperative. Unbalanced quotation marks require clarification.
    for (open, close) in [('«', '»'), ('"', '"'), ('“', '”')] {
        if let Some(start) = phrase.find(open) {
            let end = phrase[start + open.len_utf8()..].find(close)? + start + open.len_utf8();
            let previous = phrase[..start].trim_end().to_lowercase().replace('ё', "е");
            if [
                "голосовое",
                "голосовое от моего лица ее голосом",
                "голосовое своим голосом",
                "голосовое твоим голосом",
                "голосовое от моего лица",
            ]
            .iter()
            .any(|end| previous.ends_with(end))
            {
                phrase.replace_range(start..end + close.len_utf8(), " ");
            }
        }
    }
    let raw = phrase
        .split(|ch: char| !(ch.is_alphabetic() || ch == '-'))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    let normalized: Vec<String> = raw
        .iter()
        .map(|t| t.to_lowercase().replace('ё', "е"))
        .collect();
    let w: Vec<&str> = normalized.iter().map(String::as_str).collect();
    let app = |t: &str| {
        matches!(
            t,
            "телеграм" | "телеграме" | "телеграмм" | "телеграмме" | "telegram"
        )
    };
    if w.len() > 36 || !w.iter().any(|s| app(s)) && !w.contains(&"чаты") {
        return None;
    }
    if !crate::work_order::Goal::forbids_search(&w.join(" ")) {
        return None;
    }
    if w.windows(2)
        .any(|p| p[0] == "не" && !matches!(p[1], "используя" | "используй" | "пользуйся"))
    {
        return None;
    }
    let mut contact = None;
    let mut i = 0;
    while i < w.len() {
        let token = w[i];
        let voice = matches!(token, "запиши" | "записать" | "отправь" | "отправить");
        if contact.is_some()
            && voice
            && (w[i + 1..].starts_with(&["ему", "голосовое"])
                || w[i + 1..].starts_with(&["ей", "голосовое"]))
        {
            i += 3;
            if w[i..].starts_with(&["от", "моего", "лица"]) {
                i += 3;
            }
            if w.get(i)
                .is_some_and(|s| matches!(*s, "ее" | "своим" | "твоим"))
                && w.get(i + 1) == Some(&"голосом")
            {
                i += 2;
            }
            continue;
        }
        if matches!(token, "найди" | "найти")
            && w.get(i + 1) == Some(&"или")
            && w.get(i + 2)
                .is_some_and(|s| matches!(*s, "открой" | "открыть"))
            && w.get(i + 3).is_some_and(|s| app(s))
        {
            i += 4;
            continue;
        }
        if voice || matches!(token, "найди" | "найти" | "отыщи" | "открой" | "открыть")
        {
            i += 1;
            if i < w.len() && app(w[i]) {
                i += 1;
                continue;
            }
            if w.get(i) == Some(&"в") && w.get(i + 1).is_some_and(|s| app(s)) {
                i += 2;
            }
            if w.get(i) == Some(&"чат") {
                i += 1;
            }
            let pair = w.get(i..i + 2)?;
            if contact.is_some()
                || pair.iter().any(|s| {
                    s.chars().count() < 2
                        || s.chars().count() > 40
                        || !s.chars().all(|ch| ch.is_alphabetic() || ch == '-')
                        || matches!(
                            *s,
                            "сообщения"
                                | "сообщениях"
                                | "поиск"
                                | "голосовое"
                                | "или"
                                | "без"
                                | "найди"
                                | "чаты"
                                | "чат"
                                | "отправь"
                                | "запиши"
                                | "группу"
                                | "открой"
                        )
                })
            {
                return None;
            }
            contact = Some(raw[i..i + 2].join(" "));
            i += 2;
            if voice {
                if w.get(i) != Some(&"голосовое") {
                    return None;
                }
                i += 1;
            }
            continue;
        }
        if !app(token)
            && !matches!(
                token,
                "пожалуйста"
                    | "в"
                    | "и"
                    | "а"
                    | "затем"
                    | "только"
                    | "чаты"
                    | "листай"
                    | "листаем"
                    | "полистать"
                    | "пролистать"
                    | "полистай"
                    | "пролистай"
                    | "прокрути"
                    | "прокруткой"
                    | "список"
                    | "чатов"
                    | "без"
                    | "поиска"
                    | "поиск"
                    | "не"
                    | "используя"
                    | "используй"
                    | "пользуйся"
                    | "поиском"
                    | "использования"
            )
            && !(i == 0
                && (matches!(token, "мика" | "mika")
                    || phrase.starts_with(&format!("{},", raw[0]))))
        {
            return None;
        }
        i += 1;
    }
    contact
}

/// A small literal prefix followed by owner-supplied text. Avoid routing
/// notes via the word tokenizer which loses punctuation and capitalization.
fn jot(text: &str, lang: Lang, names: &[&str]) -> Option<QuickAction> {
    let original = text.trim();
    let after = |s: &str, n: &str| {
        if n.is_empty() || s.get(..n.len())?.to_lowercase() != n.to_lowercase() {
            return None;
        }
        let rest = s.get(n.len()..)?;
        // TinyASR may finish the imperative as its own sentence. Keep
        // leading punctuation of the actual content, e.g. ".NET".
        let rest = rest
            .strip_prefix('.')
            .filter(|s| s.starts_with(char::is_whitespace))
            .unwrap_or(rest);
        let body = rest.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, ':' | ','));
        (body.len() < rest.len() && !body.is_empty()).then_some(body.len())
    };
    let n = names
        .iter()
        .find_map(|name| after(original, name.trim()))
        .unwrap_or(original.len());
    let text = &original[original.len() - n..];
    let choices = match lang {
        Lang::Ru => [
            ("запиши заметку", true),
            ("сохрани заметку", true),
            ("добавь дело", false),
            ("создай дело", false),
        ],
        Lang::En => [
            ("save a note", true),
            ("take a note", true),
            ("add a task", false),
            ("create a task", false),
        ],
    };
    choices.into_iter().find_map(|(prefix, note)| {
        let body = after(text, prefix)?;
        let start = original.len() - body;
        let content = &original[start..];
        if !content.chars().any(char::is_alphanumeric) {
            return None;
        }
        Some(if note {
            QuickAction::Note { start }
        } else {
            QuickAction::Todo { start }
        })
    })
}

/// What the phrase asks for, if it is a quick command of `lang` and nothing
/// else. `names` are her names: one at the start is cut. The sleep words of
/// both languages count whatever the language.
pub fn match_quick(text: &str, lang: Lang, names: &[&str]) -> Option<QuickAction> {
    if let Some(note) = jot(text, lang, names) {
        return Some(note);
    }
    let w = trimmed(text, names);
    if w.is_empty() {
        return None;
    }
    let phrase = w.join(" ");
    if matches!(
        (lang, phrase.as_str()),
        (
            Lang::Ru,
            "что я успею до встречи" | "что успею до встречи" | "что успею до следующей встречи"
        ) | (
            Lang::En,
            "what can i do before my next meeting" | "what can i fit in before my meeting"
        )
    ) {
        return Some(QuickAction::BeforeMeeting);
    }
    if crate::pause::only_sleep_words(&phrase) || EN_SLEEP.contains(&phrase.as_str()) {
        return Some(QuickAction::Sleep);
    }
    if let Some(intent) = crate::word_wrap::parse(&phrase, lang, false) {
        return Some(QuickAction::NotepadWrap(intent));
    }
    if let Some(intent) = crate::coaching::parse(text, names, false) {
        return Some(QuickAction::Coach(intent));
    }
    if let Some(intent) = crate::target_grid::parse(text, names) {
        if intent != crate::target_grid::Intent::Click(0) {
            return Some(QuickAction::Target(intent));
        }
    }
    if lang == Lang::Ru
        && w.iter()
            .find(|s| !s.chars().all(|c| c.is_ascii_digit()))
            .is_some_and(|s| {
                matches!(
                    s.as_str(),
                    "открой"
                        | "открыть"
                        | "найти"
                        | "записать"
                        | "отправить"
                        | "полистать"
                        | "найди"
                        | "отыщи"
                        | "в"
                        | "запиши"
                        | "отправь"
                        | "листай"
                        | "полистай"
                        | "пролистай"
                        | "прокрути"
                )
            })
        && telegram_target(text).is_some()
    {
        return Some(QuickAction::TelegramScroll);
    }
    let table = match lang {
        Lang::Ru => &RU,
        Lang::En => &EN,
    };
    for (phrases, action) in table.fixed {
        if phrases.contains(&phrase.as_str()) {
            return Some(*action);
        }
    }
    let words: Vec<&str> = w.iter().map(String::as_str).collect();
    if let Some(level) =
        after_any(&words, table.volume_set).and_then(|rest| percent(rest, lang, table.percent))
    {
        return Some(QuickAction::VolumeSet(level));
    }
    if let Some(seconds) = after_any(&words, table.timer).and_then(|rest| duration(rest, lang)) {
        return Some(QuickAction::Timer { seconds });
    }
    if let Some(rest) = after_any(&words, table.open) {
        let target = rest.join(" ");
        for (names, app) in table.apps {
            if names.contains(&target.as_str()) {
                return Some(QuickAction::OpenApp(*app));
            }
        }
        for (names, site) in table.sites {
            if names.contains(&target.as_str()) {
                return Some(QuickAction::OpenSite(*site));
            }
        }
    }
    None
}

/// The phrases of one language.
struct Table {
    fixed: &'static [(&'static [&'static str], QuickAction)],
    /// Words before the level: «громкость на» 30.
    volume_set: &'static [&'static str],
    /// Words that may follow the level.
    percent: &'static [&'static str],
    /// Words before the time of a timer: «таймер на» 5 минут.
    timer: &'static [&'static str],
    /// Words before what to open.
    open: &'static [&'static str],
    apps: &'static [(&'static [&'static str], App)],
    sites: &'static [(&'static [&'static str], Site)],
}

/// The words after one of `prefixes` (each a few words), the longest that fits.
fn after_any<'a>(words: &'a [&'a str], prefixes: &[&str]) -> Option<&'a [&'a str]> {
    prefixes
        .iter()
        .filter_map(|p| {
            let p: Vec<&str> = p.split(' ').collect();
            (words.len() > p.len() && words[..p.len()] == p[..]).then(|| &words[p.len()..])
        })
        .min_by_key(|rest| rest.len())
}

/// Speech recognizers sometimes turn a duration into a clock reading. Never
/// infer hours or minutes from that punctuation. Leave questions, dictation,
/// reminders and explicit durations to their normal handlers.
pub(crate) fn spoken_timer_needs_units(text: &str, names: &[&str]) -> bool {
    let Some((before, after)) = text.rsplit_once(':') else {
        return false;
    };
    if !before.trim_end().ends_with(|c: char| c.is_ascii_digit())
        || !after.trim_start().starts_with(|c: char| c.is_ascii_digit())
    {
        return false;
    }
    let words = trimmed(text, names);
    let parts: Vec<_> = words.iter().map(String::as_str).collect();
    after_any(&parts, RU.timer)
        .or_else(|| after_any(&parts, EN.timer))
        .is_some_and(|tail| {
            matches!(tail.len(), 2 | 3)
                && tail
                    .iter()
                    .all(|word| word.bytes().all(|c| c.is_ascii_digit()))
        })
}

/// A level 0–100, maybe followed by a word of percent, and nothing else.
fn percent(rest: &[&str], lang: Lang, percent: &[&str]) -> Option<u8> {
    let (n, used) = number(rest, lang)?;
    let tail = &rest[used..];
    let fits = tail.is_empty() || (tail.len() == 1 && percent.contains(&tail[0]));
    (fits && n <= 100).then_some(n as u8)
}

const RU_UNITS: &[(&str, u32)] = &[
    ("ноль", 0),
    ("один", 1),
    ("одна", 1),
    ("одну", 1),
    ("два", 2),
    ("две", 2),
    ("три", 3),
    ("четыре", 4),
    ("пять", 5),
    ("шесть", 6),
    ("семь", 7),
    ("восемь", 8),
    ("девять", 9),
    ("десять", 10),
    ("одиннадцать", 11),
    ("двенадцать", 12),
    ("тринадцать", 13),
    ("четырнадцать", 14),
    ("пятнадцать", 15),
    ("шестнадцать", 16),
    ("семнадцать", 17),
    ("восемнадцать", 18),
    ("девятнадцать", 19),
];
const RU_TENS: &[(&str, u32)] = &[
    ("двадцать", 20),
    ("тридцать", 30),
    ("сорок", 40),
    ("пятьдесят", 50),
    ("шестьдесят", 60),
    ("семьдесят", 70),
    ("восемьдесят", 80),
    ("девяносто", 90),
];
const EN_UNITS: &[(&str, u32)] = &[
    ("zero", 0),
    ("one", 1),
    ("two", 2),
    ("three", 3),
    ("four", 4),
    ("five", 5),
    ("six", 6),
    ("seven", 7),
    ("eight", 8),
    ("nine", 9),
    ("ten", 10),
    ("eleven", 11),
    ("twelve", 12),
    ("thirteen", 13),
    ("fourteen", 14),
    ("fifteen", 15),
    ("sixteen", 16),
    ("seventeen", 17),
    ("eighteen", 18),
    ("nineteen", 19),
];
const EN_TENS: &[(&str, u32)] = &[
    ("twenty", 20),
    ("thirty", 30),
    ("forty", 40),
    ("fifty", 50),
    ("sixty", 60),
    ("seventy", 70),
    ("eighty", 80),
    ("ninety", 90),
];

/// A number at the start of `words`: digits, or words up to 999 («сто
/// двадцать пять», «twenty five»). The value and how many words it took.
fn number(words: &[&str], lang: Lang) -> Option<(u32, usize)> {
    let first = words.first()?;
    if first.chars().all(|c| c.is_ascii_digit()) {
        return first.parse().ok().map(|n| (n, 1));
    }
    let (units, tens, hundred) = match lang {
        Lang::Ru => (RU_UNITS, RU_TENS, "сто"),
        Lang::En => (EN_UNITS, EN_TENS, "hundred"),
    };
    let find = |list: &[(&str, u32)], w: Option<&&str>| {
        w.and_then(|w| list.iter().find(|(name, _)| name == w).map(|(_, v)| *v))
    };
    let mut at = 0;
    let mut value = 0;
    // «сто», «one hundred», «a hundred».
    match lang {
        Lang::Ru if words.first() == Some(&hundred) => {
            value = 100;
            at = 1;
        }
        Lang::En
            if words.get(1) == Some(&hundred)
                && (find(units, words.first()) == Some(1) || words.first() == Some(&"a")) =>
        {
            value = 100;
            at = 2;
        }
        _ => {}
    }
    if let Some(t) = find(tens, words.get(at)) {
        value += t;
        at += 1;
        if let Some(u) = find(units, words.get(at)).filter(|u| (1..10).contains(u)) {
            value += u;
            at += 1;
        }
    } else if let Some(u) = find(units, words.get(at)) {
        value += u;
        at += 1;
    }
    (at > 0).then_some((value, at))
}

/// A duration filling all of `words`: «5 минут», «полчаса», «1 час 30
/// минут», «a minute», «two minutes and 30 seconds». Seconds, 1 to
/// `MAX_TIMER_SECONDS`.
fn duration(words: &[&str], lang: Lang) -> Option<u32> {
    let unit = |w: &str| -> Option<u32> {
        let ru = [
            (&["час", "часа", "часов", "ч"][..], 3600),
            (
                &["минута", "минуту", "минуты", "минут", "мин", "минутку"][..],
                60,
            ),
            (
                &["секунда", "секунду", "секунды", "секунд", "сек", "с"][..],
                1,
            ),
        ];
        let en = [
            (&["hour", "hours", "hr", "hrs", "h"][..], 3600),
            (&["minute", "minutes", "min", "mins", "m"][..], 60),
            (&["second", "seconds", "sec", "secs", "s"][..], 1),
        ];
        let list = match lang {
            Lang::Ru => ru,
            Lang::En => en,
        };
        list.iter()
            .find(|(names, _)| names.contains(&w))
            .map(|(_, v)| *v)
    };
    let mut total: u32 = 0;
    let mut at = 0;
    let mut groups = 0;
    while at < words.len() {
        let w = words[at];
        if (w == "и" || w == "and") && groups > 0 {
            at += 1;
            continue;
        }
        // Halves: «полчаса», «полминуты», «half an hour».
        let half = match (lang, w) {
            (Lang::Ru, "полчаса") => Some(1800),
            (Lang::Ru, "полминуты") => Some(30),
            (Lang::En, "half") => match words.get(at + 1..at + 3) {
                Some(["an", "hour"]) => Some(1800),
                Some(["a", "minute"]) => Some(30),
                _ => None,
            },
            _ => None,
        };
        if let Some(h) = half {
            total = total.checked_add(h)?;
            at += if lang == Lang::En { 3 } else { 1 };
            groups += 1;
            continue;
        }
        // «полтора часа»: one and a half.
        if lang == Lang::Ru && w == "полтора" {
            let u = unit(words.get(at + 1)?)?;
            total = total.checked_add(u + u / 2)?;
            at += 2;
            groups += 1;
            continue;
        }
        let (n, used) = match number(&words[at..], lang) {
            Some(found) => found,
            // «a minute», «an hour», «минуту», «час»: one.
            None if lang == Lang::En && (w == "a" || w == "an") => (1, 1),
            None => (1, 0),
        };
        let u = unit(words.get(at + used)?)?;
        total = total.checked_add(n.checked_mul(u)?)?;
        at += used + 1;
        groups += 1;
    }
    (groups > 0 && (1..=MAX_TIMER_SECONDS).contains(&total)).then_some(total)
}

/// English sleep phrases; the Russian ones are `pause::SLEEP_WORDS`.
const EN_SLEEP: &[&str] = &[
    "sleep",
    "go to sleep",
    "go sleep",
    "time to sleep",
    "take a nap",
    "take a rest",
];

static RU: Table = Table {
    fixed: &[
        (
            &[
                "громче",
                "погромче",
                "еще громче",
                "сделай громче",
                "сделай погромче",
                "сделай звук громче",
                "сделай звук погромче",
                "звук громче",
                "прибавь звук",
                "прибавь громкость",
                "добавь звук",
                "добавь громкость",
            ],
            QuickAction::VolumeUp,
        ),
        (
            &[
                "тише",
                "потише",
                "еще тише",
                "сделай тише",
                "сделай потише",
                "сделай звук тише",
                "сделай звук потише",
                "звук тише",
                "убавь звук",
                "убавь громкость",
            ],
            QuickAction::VolumeDown,
        ),
        (
            &["выключи звук", "отключи звук", "убери звук", "без звука"],
            QuickAction::Mute,
        ),
        (&["включи звук", "верни звук"], QuickAction::Unmute),
        (
            &["пауза", "на паузу", "поставь на паузу", "поставь паузу"],
            QuickAction::MediaPause,
        ),
        (
            // A bare «продолжи» goes to the model: after a story it means
            // «go on telling», not the play key.
            &[
                "продолжи музыку",
                "продолжи воспроизведение",
                "сними с паузы",
                "играй дальше",
            ],
            QuickAction::MediaResume,
        ),
        (
            &[
                "следующий трек",
                "следующая песня",
                "следующую песню",
                "следующий трек включи",
                "включи следующий трек",
                "включи следующую песню",
                "переключи трек",
            ],
            QuickAction::MediaNext,
        ),
        (
            &[
                "предыдущий трек",
                "предыдущая песня",
                "предыдущую песню",
                "прошлый трек",
                "прошлая песня",
                "включи предыдущий трек",
                "включи предыдущую песню",
            ],
            QuickAction::MediaPrevious,
        ),
        (
            &[
                "который час",
                "который сейчас час",
                "сколько времени",
                "сколько сейчас времени",
                "сколько время",
                "сколько щас времени",
            ],
            QuickAction::Time,
        ),
        (
            &[
                "какое число",
                "какое сегодня число",
                "какое число сегодня",
                "какая дата",
                "какая сегодня дата",
                "какой сегодня день",
                "какой день недели",
                "какой сегодня день недели",
            ],
            QuickAction::Date,
        ),
        (
            &[
                "посмотри как я играю",
                "смотри как я играю",
                "посмотри как я играю в игру",
                "комментируй игру",
                "комментируй мою игру",
                "включи напарника",
                "будь моим напарником",
            ],
            QuickAction::CompanionOn,
        ),
        (
            &[
                "хватит комментировать",
                "не комментируй",
                "не комментируй игру",
                "перестань комментировать",
                "хватит комментировать игру",
                "выключи напарника",
            ],
            QuickAction::CompanionOff,
        ),
    ],
    volume_set: &[
        "звук на",
        "звук",
        "громкость на",
        "громкость",
        "поставь громкость на",
        "поставь громкость",
        "поставь звук на",
        "сделай громкость на",
        "сделай громкость",
        "сделай звук на",
        "установи громкость на",
        "установи громкость",
    ],
    percent: &["процентов", "процента", "процент"],
    timer: &[
        "таймер на",
        "поставь таймер на",
        "установи таймер на",
        "заведи таймер на",
        "засеки",
        "засеки на",
    ],
    open: &["открой", "запусти"],
    apps: &[
        (&["браузер"], App::Browser),
        (&["проводник"], App::Explorer),
        (&["блокнот"], App::Notepad),
        (&["калькулятор"], App::Calculator),
        (&["диспетчер задач"], App::TaskManager),
        (&["телеграм", "телеграмм", "telegram"], App::Telegram),
    ],
    sites: &[
        (&["ютуб", "ютюб", "youtube"], Site::YouTube),
        (&["почту", "почта"], Site::Mail),
        (&["карты", "карту"], Site::Maps),
    ],
};

static EN: Table = Table {
    fixed: &[
        (
            &[
                "louder",
                "volume up",
                "turn it up",
                "turn up the volume",
                "turn the volume up",
                "sound up",
                "make it louder",
            ],
            QuickAction::VolumeUp,
        ),
        (
            &[
                "quieter",
                "softer",
                "volume down",
                "turn it down",
                "turn down the volume",
                "turn the volume down",
                "sound down",
                "make it quieter",
            ],
            QuickAction::VolumeDown,
        ),
        (
            &["mute", "mute the sound", "mute sound", "sound off"],
            QuickAction::Mute,
        ),
        (
            &["unmute", "unmute the sound", "sound on"],
            QuickAction::Unmute,
        ),
        (
            &["pause", "pause the music", "pause music"],
            QuickAction::MediaPause,
        ),
        (
            &["resume", "resume the music", "resume music", "unpause"],
            QuickAction::MediaResume,
        ),
        (
            &[
                "next track",
                "next song",
                "skip track",
                "skip song",
                "skip this song",
            ],
            QuickAction::MediaNext,
        ),
        (
            &["previous track", "previous song", "last track", "last song"],
            QuickAction::MediaPrevious,
        ),
        (
            &[
                "what time is it",
                "whats the time",
                "what is the time",
                "tell me the time",
            ],
            QuickAction::Time,
        ),
        (
            &[
                "whats the date",
                "what is the date",
                "what date is it",
                "whats the date today",
                "what is todays date",
                "whats todays date",
                "what day is it",
                "what day is it today",
                "what day is today",
            ],
            QuickAction::Date,
        ),
        (
            &[
                "watch me play",
                "watch me playing",
                "watch my game",
                "comment on my game",
                "turn on the companion",
                "be my gaming buddy",
            ],
            QuickAction::CompanionOn,
        ),
        (
            &[
                "stop commenting",
                "stop commenting on my game",
                "dont comment",
                "no comments",
                "turn off the companion",
            ],
            QuickAction::CompanionOff,
        ),
    ],
    volume_set: &[
        "volume",
        "volume to",
        "volume at",
        "set volume to",
        "set the volume to",
        "set volume",
        "sound to",
    ],
    percent: &["percent"],
    timer: &[
        "timer for",
        "a timer for",
        "set a timer for",
        "set timer for",
        "start a timer for",
    ],
    open: &["open", "launch", "start"],
    apps: &[
        (&["browser", "the browser"], App::Browser),
        (
            &["explorer", "file explorer", "the file explorer"],
            App::Explorer,
        ),
        (&["notepad"], App::Notepad),
        (&["calculator", "the calculator"], App::Calculator),
        (&["task manager", "the task manager"], App::TaskManager),
        (&["telegram"], App::Telegram),
    ],
    sites: &[
        (&["youtube"], Site::YouTube),
        (&["mail", "email", "my mail"], Site::Mail),
        (&["maps", "the map"], Site::Maps),
    ],
};

#[cfg(test)]
mod tests {
    use super::*;
    use QuickAction::*;

    const NAMES: &[&str] = &["Мика", "Mika"];

    #[test]
    fn notepad_wrap_never_turns_a_question_into_a_toggle() {
        use crate::word_wrap::Action::*;
        for (phrase, expected) in [
            ("Мика, покажи, где в Блокноте включить перенос строк", Show),
            ("Покажи настройку переноса строк в Блокноте", Show),
            ("Где включить перенос по словам в блокноте?", Show),
            ("Включи перенос строк в Блокноте", Enable),
            ("Мика, в блокноте отключи перенос по словам", Disable),
        ] {
            let Some(NotepadWrap(intent)) = ru(phrase) else {
                panic!("{phrase}")
            };
            assert_eq!(intent.action, expected);
            assert!(!intent.continuation);
            assert_eq!(
                NotepadWrap(intent).call(Lang::Ru),
                Some(("notepad_wrap", json!({})))
            );
        }
        assert!(matches!(
            en("Show me word wrap in Notepad"),
            Some(NotepadWrap(_))
        ));
        for phrase in [
            "включи",
            "не включай перенос строк в Блокноте",
            "покажи перенос строк в Word",
            "покажи перенос строк в Блокноте и удали файл",
            "напиши: включи перенос строк в Блокноте",
        ] {
            assert!(!matches!(ru(phrase), Some(NotepadWrap(_))), "{phrase}");
        }
    }

    fn ru(text: &str) -> Option<QuickAction> {
        match_quick(text, Lang::Ru, NAMES)
    }

    fn en(text: &str) -> Option<QuickAction> {
        match_quick(text, Lang::En, NAMES)
    }

    #[test]
    fn clock_like_speech_is_not_a_duration() {
        for text in [
            "Поставь таймер на 2:50.",
            "Эй, Мика, засеки на 02 : 50, пожалуйста.",
            "Set a timer for 02:50, please.",
            "Timer for 1:02:30",
        ] {
            assert!(spoken_timer_needs_units(text, NAMES), "{text}");
        }
        for text in [
            "Таймер на 25 минут",
            "Мика, поставь таймер на два часа пятьдесят минут",
            "Сколько осталось на таймере в 2:50?",
            "Напомни позвонить в 2:50",
            "Диктовка, поставь таймер на 2:50.",
            "How do I set a timer for 2:50?",
            "Set a timer for 2 minutes and 50 seconds",
        ] {
            assert!(!spoken_timer_needs_units(text, NAMES), "{text}");
        }
        assert_eq!(
            ru("Поставь таймер на двадцать пять минут."),
            Some(Timer { seconds: 1500 })
        );
        assert_eq!(
            en("Set a timer for 2 minutes and 50 seconds."),
            Some(Timer { seconds: 170 })
        );
    }

    #[test]
    fn russian_phrases_map_to_their_action() {
        let table: &[(&str, Option<QuickAction>)] = &[
            ("громче", Some(VolumeUp)),
            ("Погромче!", Some(VolumeUp)),
            ("сделай погромче", Some(VolumeUp)),
            ("Сделай звук громче.", Some(VolumeUp)),
            ("прибавь звук", Some(VolumeUp)),
            ("ещё громче", Some(VolumeUp)),
            ("тише", Some(VolumeDown)),
            ("Мика, тише", Some(VolumeDown)),
            ("эй Мика потише", Some(VolumeDown)),
            ("потише, пожалуйста", Some(VolumeDown)),
            ("сделай потише", Some(VolumeDown)),
            ("убавь громкость", Some(VolumeDown)),
            ("звук на 30", Some(VolumeSet(30))),
            ("громкость 45", Some(VolumeSet(45))),
            ("Громкость на 100 процентов", Some(VolumeSet(100))),
            ("звук на 0", Some(VolumeSet(0))),
            ("поставь громкость на двадцать пять", Some(VolumeSet(25))),
            ("громкость сорок процентов", Some(VolumeSet(40))),
            ("звук на сто", Some(VolumeSet(100))),
            ("сделай громкость 70%", Some(VolumeSet(70))),
            ("установи громкость на 15", Some(VolumeSet(15))),
            ("выключи звук", Some(Mute)),
            ("Отключи звук!", Some(Mute)),
            ("без звука", Some(Mute)),
            ("включи звук", Some(Unmute)),
            ("верни звук", Some(Unmute)),
            ("пауза", Some(MediaPause)),
            ("Пауза.", Some(MediaPause)),
            ("поставь на паузу", Some(MediaPause)),
            ("продолжи", None),
            ("продолжай", None),
            ("продолжи музыку", Some(MediaResume)),
            ("сними с паузы", Some(MediaResume)),
            ("следующий трек", Some(MediaNext)),
            ("Следующая песня", Some(MediaNext)),
            ("переключи трек", Some(MediaNext)),
            ("предыдущий трек", Some(MediaPrevious)),
            ("прошлая песня", Some(MediaPrevious)),
            ("который час", Some(Time)),
            ("Который час?", Some(Time)),
            ("Мика, сколько времени?", Some(Time)),
            ("сколько сейчас времени", Some(Time)),
            ("какое сегодня число", Some(Date)),
            ("Какое число?", Some(Date)),
            ("какой сегодня день недели", Some(Date)),
            ("какая сегодня дата", Some(Date)),
            ("таймер на 5 минут", Some(Timer { seconds: 300 })),
            ("Таймер на пять минут", Some(Timer { seconds: 300 })),
            ("засеки 30 секунд", Some(Timer { seconds: 30 })),
            ("засеки минуту", Some(Timer { seconds: 60 })),
            ("поставь таймер на полчаса", Some(Timer { seconds: 1800 })),
            ("таймер на час", Some(Timer { seconds: 3600 })),
            ("таймер на полтора часа", Some(Timer { seconds: 5400 })),
            ("таймер на 1 час 30 минут", Some(Timer { seconds: 5400 })),
            ("засеки 2 минуты и 30 секунд", Some(Timer { seconds: 150 })),
            ("засеки на двадцать минут", Some(Timer { seconds: 1200 })),
            ("засеки полминуты", Some(Timer { seconds: 30 })),
            ("открой браузер", Some(OpenApp(App::Browser))),
            ("Открой проводник", Some(OpenApp(App::Explorer))),
            ("открой блокнот", Some(OpenApp(App::Notepad))),
            ("запусти калькулятор", Some(OpenApp(App::Calculator))),
            ("открой диспетчер задач", Some(OpenApp(App::TaskManager))),
            ("открой ютуб", Some(OpenSite(Site::YouTube))),
            ("Открой YouTube", Some(OpenSite(Site::YouTube))),
            ("открой почту", Some(OpenSite(Site::Mail))),
            ("открой карты", Some(OpenSite(Site::Maps))),
            ("усни", Some(Sleep)),
            ("Спи", Some(Sleep)),
            ("засыпай", Some(Sleep)),
            ("отдохни", Some(Sleep)),
            ("Мика, иди спать", Some(Sleep)),
            ("усни, пожалуйста", Some(Sleep)),
            ("Мика, посмотри, как я играю", Some(CompanionOn)),
            ("смотри как я играю", Some(CompanionOn)),
            ("комментируй игру", Some(CompanionOn)),
            ("Хватит комментировать!", Some(CompanionOff)),
            ("не комментируй", Some(CompanionOff)),
            ("перестань комментировать", Some(CompanionOff)),
        ];
        for (text, want) in table {
            assert_eq!(ru(text), *want, "{text}");
        }
    }

    #[test]
    fn a_longer_or_other_phrase_goes_to_the_model() {
        for text in [
            "",
            "Мика",
            "пожалуйста",
            "сколько стоит пауза в игре",
            "тише едешь — дальше будешь",
            "сделай потише музыку в браузере",
            "сделай громче телеграм",
            "громче чем вчера",
            "звук на 300",
            "громкость",
            "громкость на максимум",
            "открой браузер и найди котиков",
            "открой файл отчёт",
            "открой",
            "который час в Токио",
            "таймер",
            "таймер на 5",
            "таймер на 5 яблок",
            "таймер на 30 часов",
            "засеки 0 секунд",
            "пауза между словами",
            "продолжи рассказ",
            "спи спокойно",
            "список дел",
            "хочу спать",
            "следующий",
            "включи музыку",
            "стоп",
            "тихо",
            "Михаил, тише",
            "what time is it",
            "посмотри как я играю в шахматы",
            "хватит комментировать мои ошибки",
        ] {
            assert_eq!(ru(text), None, "{text}");
        }
    }

    #[test]
    fn english_phrases_map_to_their_action() {
        let table: &[(&str, Option<QuickAction>)] = &[
            ("louder", Some(VolumeUp)),
            ("Mika, volume up", Some(VolumeUp)),
            ("turn it up please", Some(VolumeUp)),
            ("quieter", Some(VolumeDown)),
            ("hey Mika, turn it down", Some(VolumeDown)),
            ("volume 30", Some(VolumeSet(30))),
            ("set the volume to 80 percent", Some(VolumeSet(80))),
            ("volume to twenty five", Some(VolumeSet(25))),
            ("volume at one hundred", Some(VolumeSet(100))),
            ("mute", Some(Mute)),
            ("Sound off.", Some(Mute)),
            ("unmute", Some(Unmute)),
            ("pause", Some(MediaPause)),
            ("resume", Some(MediaResume)),
            ("next track", Some(MediaNext)),
            ("skip this song", Some(MediaNext)),
            ("previous song", Some(MediaPrevious)),
            ("What time is it?", Some(Time)),
            ("what's the time", Some(Time)),
            ("What’s the date today?", Some(Date)),
            ("what day is it", Some(Date)),
            ("set a timer for 5 minutes", Some(Timer { seconds: 300 })),
            ("timer for thirty seconds", Some(Timer { seconds: 30 })),
            ("set a timer for a minute", Some(Timer { seconds: 60 })),
            ("timer for half an hour", Some(Timer { seconds: 1800 })),
            (
                "set a timer for 1 hour and 15 minutes",
                Some(Timer { seconds: 4500 }),
            ),
            ("open the browser", Some(OpenApp(App::Browser))),
            ("open file explorer", Some(OpenApp(App::Explorer))),
            ("launch notepad", Some(OpenApp(App::Notepad))),
            ("open calculator", Some(OpenApp(App::Calculator))),
            ("start task manager", Some(OpenApp(App::TaskManager))),
            ("open youtube", Some(OpenSite(Site::YouTube))),
            ("open my mail", Some(OpenSite(Site::Mail))),
            ("open maps", Some(OpenSite(Site::Maps))),
            ("go to sleep", Some(Sleep)),
            ("sleep", Some(Sleep)),
            // The sleep words are heard in both languages.
            ("усни", Some(Sleep)),
            ("Mika, watch me play", Some(CompanionOn)),
            ("stop commenting", Some(CompanionOff)),
            ("don't comment", Some(CompanionOff)),
        ];
        for (text, want) in table {
            assert_eq!(en(text), *want, "{text}");
        }
        for text in [
            "how much does the pause cost in the game",
            "make the music in the browser quieter",
            "volume 200",
            "what time is it in Tokyo",
            "open the report file",
            "set a timer",
            "sleep well",
            "который час",
        ] {
            assert_eq!(en(text), None, "{text}");
        }
    }

    #[test]
    fn numbers_in_words_and_digits() {
        let n = |s: &str, lang| {
            let w: Vec<&str> = s.split(' ').collect();
            number(&w, lang)
        };
        assert_eq!(n("42", Lang::Ru), Some((42, 1)));
        assert_eq!(n("сто двадцать пять", Lang::Ru), Some((125, 3)));
        assert_eq!(n("двадцать минут", Lang::Ru), Some((20, 1)));
        assert_eq!(n("одиннадцать", Lang::Ru), Some((11, 1)));
        assert_eq!(n("минут", Lang::Ru), None);
        assert_eq!(n("a hundred", Lang::En), Some((100, 2)));
        assert_eq!(n("ninety nine", Lang::En), Some((99, 2)));
        assert_eq!(n("seventeen", Lang::En), Some((17, 1)));
    }

    #[test]
    fn each_action_calls_its_tool_with_the_arguments_of_its_schema() {
        let call = |a: QuickAction| a.call(Lang::Ru).unwrap();
        assert_eq!(call(VolumeUp), ("volume", json!({"action": "up"})));
        assert_eq!(
            call(VolumeSet(30)),
            ("volume", json!({"action": "set", "level": 30}))
        );
        assert_eq!(call(Mute), ("volume", json!({"action": "mute"})));
        assert_eq!(
            call(MediaResume),
            ("media_control", json!({"action": "play_pause"}))
        );
        assert_eq!(
            call(MediaPrevious),
            ("media_control", json!({"action": "previous"}))
        );
        assert_eq!(call(Date), ("get_time", json!({})));
        assert_eq!(
            call(Timer { seconds: 300 }),
            ("reminder_set", json!({"text": "Таймер", "in_minutes": 5}))
        );
        assert_eq!(
            call(Timer { seconds: 90 }),
            ("reminder_set", json!({"text": "Таймер", "in_seconds": 90}))
        );
        assert_eq!(
            call(OpenApp(App::Notepad)),
            ("open_app", json!({"name": "notepad.exe"}))
        );
        assert_eq!(
            call(OpenApp(App::Browser)),
            ("open_url", json!({"url": "https://ya.ru"}))
        );
        assert_eq!(
            OpenSite(Site::Mail).call(Lang::En).unwrap(),
            ("open_url", json!({"url": "https://mail.google.com"}))
        );
        assert_eq!(Sleep.call(Lang::Ru), None);
        assert_eq!(
            call(CompanionOn),
            (
                "settings_set",
                json!({"key": "companion.enabled", "value": "on"})
            )
        );
        assert_eq!(
            call(CompanionOff),
            (
                "settings_set",
                json!({"key": "companion.enabled", "value": "off"})
            )
        );
    }

    #[test]
    fn the_reply_is_short_and_from_the_locale_files() {
        let data = json!({"kind": "volume", "level": 40, "was": 30});
        assert_eq!(
            VolumeUp.reply(Lang::Ru, true, "Громкость 40% (была 30%).", Some(&data)),
            "Громкость 40 %."
        );
        assert_eq!(
            VolumeSet(40).reply(Lang::En, true, "", Some(&data)),
            "Volume 40%."
        );
        assert_eq!(Mute.reply(Lang::Ru, true, "", None), "Звук выключен.");
        assert_eq!(MediaPause.reply(Lang::Ru, true, "", None), "Пауза.");
        let now = "2026-11-22 14:05:09, воскресенье, UTC+03:00";
        assert_eq!(Time.reply(Lang::Ru, true, now, None), "Сейчас 14:05.");
        assert_eq!(
            Date.reply(Lang::Ru, true, now, None),
            "Сегодня 22 ноября, воскресенье."
        );
        assert_eq!(
            Date.reply(Lang::En, true, now, None),
            "Today is Sunday, November 22."
        );
        assert_eq!(
            Timer { seconds: 5400 }.reply(Lang::Ru, true, "", None),
            "Таймер на 1 ч 30 мин."
        );
        assert_eq!(
            Timer { seconds: 30 }.reply(Lang::En, true, "", None),
            "Timer for 30 s."
        );
        assert_eq!(
            OpenApp(App::Notepad).reply(Lang::Ru, true, "", None),
            "Открываю."
        );
        assert_eq!(
            Sleep.reply(Lang::Ru, true, "", None),
            "Сплю. Позови по имени."
        );
        assert_eq!(
            CompanionOff.reply(Lang::Ru, true, "Готово: …", None),
            "Молчу, не мешаю."
        );
        assert_eq!(
            CompanionOn.reply(Lang::En, true, "", None),
            "Watching. Play, I'm right here."
        );
        // A refusal is told in the words of the tool: «Экран» is off, or
        // it came from Telegram.
        assert_eq!(
            CompanionOn.reply(
                Lang::Ru,
                false,
                "сначала нужно включить просмотр экрана",
                None
            ),
            "сначала нужно включить просмотр экрана"
        );
        assert_eq!(
            VolumeUp.reply(Lang::Ru, false, "Действие не выполнено: отказ. ", None),
            "Действие не выполнено: отказ."
        );
    }
}

#[cfg(test)]
mod telegram_commands {
    use super::*;

    #[test]
    fn scroll_phrases_keep_the_named_person_local_and_cannot_request_delivery() {
        for (phrase,contact) in [
            ("1. найти или открыть telegram\n2. Полистать чаты (не используя поиск)\n3. Найти Алексея Новикова\n4. Записать ему голосовое от моего лица ее голосом \"Привет, я Мика и меня сильно прокачали\"","Алексея Новикова"),
            ("Открой Telegram и найди Алексея Новикова без поиска. Запиши ему голосовое «Отправь Андрею Иванову сообщение»","Алексея Новикова"),
            ("Мика, открой Telegram и найди Алексея Новикова, листай чаты без поиска","Алексея Новикова"),
            ("Найди в Телеграме Алексея Новикова без поиска","Алексея Новикова"),
            ("В Telegram полистай чаты, не используя поиск. Открой чат «Ольга Попова»","Ольга Попова"),
            ("Мика, в Telegram найди Анну Каренину, не используй поиск","Анну Каренину"),
            ("Запиши Алексею Новикову голосовое «Привет, я Мика и меня сильно прокачали». Листай чаты без поиска.","Алексею Новикову"),
            ("Отправь Алексею Новикову голосовое «Привет, я Мика и меня сильно прокачали». Листай чаты без поиска.","Алексею Новикову"),
        ] {
            let action=match_quick(phrase,Lang::Ru,&["Мика"]).expect(phrase);
            let (tool,args)=action.call_for(Lang::Ru,phrase).unwrap();
            assert_eq!(tool,"telegram_scroll");
            assert_eq!(args["contact"],contact,"{phrase}");
            assert!(args.get("send").is_none() && args.get("text").is_none());
            assert_eq!(action.reply(Lang::Ru,true,"Чат проверен",None),"Чат проверен");
        }
        for ambiguous in [
            "Не открывай Telegram, найди Алексея Новикова без поиска",
            "В Telegram без поиска найди Алексея Новикова или Ивана Иванова",
            "Объясни, как в Telegram найти Алексея Новикова без поиска",
            "Найди Алексея Новикова на компьютере без поиска",
            "Найди в Telegram Алексея Новикова через поиск",
            "Найди Алексея Новикова без поиска в Telegram и удали чат",
            "В Telegram найди в сообщениях «Алексей Новиков» без поиска",
        ] {
            assert!(telegram_target(ambiguous).is_none(), "{ambiguous}");
        }
        assert_eq!(
            match_quick("Открой Телеграм", Lang::Ru, &[])
                .unwrap()
                .call(Lang::Ru),
            Some(("open_app", json!({"name":"telegram"})))
        );
    }

    #[test]
    fn a_request_to_choose_or_recheck_a_telegram_contact_is_not_a_completed_task() {
        let action = QuickAction::TelegramScroll;
        assert!(!action.completed(None));
        for state in [
            "recheck",
            "choose",
            "missing",
            "verified",
            "draft",
            "sent",
            "unknown",
            "denied",
            "unexpected",
        ] {
            assert_eq!(
                action.completed(Some(&json!({"telegram":state}))),
                matches!(state, "verified" | "draft" | "sent")
            );
        }
    }
}

#[cfg(test)]
mod local_planner_tests {
    use super::*;
    #[test]
    fn day_widgets_spoken_entries_keep_verbatim_content_and_use_existing_tools() {
        for (text, lang, tool, body) in [
            (
                "Мика, запиши заметку: Встреча в 19:00 — 25 ₽.",
                Lang::Ru,
                "note_create",
                "Встреча в 19:00 — 25 ₽.",
            ),
            (
                "  Добавь дело   проверить Rust и C++",
                Lang::Ru,
                "todo_add",
                "проверить Rust и C++",
            ),
            (
                "Save a note: Keep THIS case!",
                Lang::En,
                "note_create",
                "Keep THIS case!",
            ),
            (
                "Mika, add a task: Pack #14",
                Lang::En,
                "todo_add",
                "Pack #14",
            ),
        ] {
            let action = match_quick(text, lang, &["мика", "mika"]).unwrap();
            assert_eq!(
                action.call_for(lang, text),
                Some((tool, json!({"text":body})))
            );
        }
        for text in [
            "добавь дело",
            "запиши заметку: ",
            "если попрошу, добавь дело Купить билет",
            "удали заметку: заголовок",
        ] {
            assert!(match_quick(text, Lang::Ru, &["мика"]).is_none(), "{text}");
        }
        let text = "Мика, что я успею до встречи?";
        assert_eq!(
            match_quick(text, Lang::Ru, &["мика"])
                .unwrap()
                .call_for(Lang::Ru, text),
            Some(("day_plan", json!({})))
        );
    }
}

#[cfg(test)]
pub(crate) fn command_from_recording(index: usize, text: &str) {
    let (name, args) = match_quick(text, Lang::Ru, &["Мика"])
        .and_then(|action| action.call_for(Lang::Ru, text))
        .expect(text);
    assert_eq!(
        name,
        [
            "open_app",
            "reminder_set",
            "day_plan",
            "note_create",
            "todo_add",
            "note_create",
            "telegram_scroll"
        ][index - 1]
    );
    let body = args["text"].as_str().unwrap_or_default();
    match index {
        1 => assert_eq!(args["name"], "notepad.exe"),
        2 => assert_eq!(args["in_minutes"], 25),
        3 => assert_eq!(args, json!({})),
        4 => assert!(
            body.to_lowercase().starts_with("встреча") && body.contains("19:00"),
            "{text}"
        ),
        5 => assert_eq!(
            body.to_lowercase().trim_end_matches('.'),
            "проверить код на c++"
        ),
        6 => assert!(
            body.to_lowercase().starts_with("сумма") && body.replace(' ', "").contains("23500"),
            "{text}"
        ),
        7 => assert_eq!(args, json!({"contact":"Алексея Новикова"})),
        _ => unreachable!(),
    }
}
#[test]
fn tinyasr_day_commands_with_transcribed_boundaries() {
    let original = "Добавь дело: .NET 9.0";
    let (_, args) = match_quick(original, Lang::Ru, &[])
        .unwrap()
        .call_for(Lang::Ru, original)
        .unwrap();
    assert_eq!(args["text"], ".NET 9.0");
    for (n, s) in [
        (1, "Мика, открой блокнот."),
        (2, "Поставь таймер на 25 минут."),
        (3, "Что, я успею до встречи!"),
        (4, "Запиши заметку, встреча в пятницу в 19:00."),
        (5, "Добавь дело. Проверить код на C++."),
        (5, "Добавь дело, проверить код на C++."),
        (6, "Сохрани заметку. Сумма по счету 23500 рублей."),
        (6, "Сохрани заметку, сумма по счету 23500 рублей."),
        (7, "В Телеграме без поиска найди Алексея Новикова."),
    ] {
        command_from_recording(n, s);
    }
}
