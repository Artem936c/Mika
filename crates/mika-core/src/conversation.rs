//! Local voice turn routing. A conversation holds no grants or desktop handles.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Spelling {
    pub heard: String,
    pub written: String,
}

impl Spelling {
    pub fn save_into(self, terms: &mut Vec<Self>) -> Result<(), String> {
        if !valid_word(&self.heard) || !valid_word(&self.written) {
            return Err("Нужны два отдельных слова от 2 до 48 букв.".into());
        }
        if let Some(slot) = terms
            .iter_mut()
            .find(|t| t.heard.to_lowercase() == self.heard.to_lowercase())
        {
            *slot = self;
        } else if terms.len() < 256 {
            terms.push(self);
        } else {
            return Err("В словаре уже 256 записей.".into());
        }
        Ok(())
    }
}

fn valid_word(s: &str) -> bool {
    (2..=48).contains(&s.chars().count())
        && !s.starts_with('-')
        && !s.ends_with('-')
        && s.chars().all(|c| c.is_alphabetic() || c == '-')
        && !matches!(
            s.to_lowercase().as_str(),
            "да" | "нет"
                | "стоп"
                | "отправь"
                | "отправить"
                | "запиши"
                | "записать"
                | "нажми"
                | "удали"
                | "разреши"
                | "подтверди"
                | "ок"
                | "ok"
                | "yes"
                | "no"
                | "send"
        )
}

// Corrections to a command only affect the personal name in local, read-only navigation.
// Changing a verb, a quote or a recipient for an outbound message is never automatic.
fn navigable(text: &str) -> Option<String> {
    if crate::pause::phrase_words(text).any(|w| {
        matches!(
            w.as_str(),
            "отправь" | "отправить" | "запиши" | "записать" | "голосовое"
        )
    }) {
        return None;
    }
    let target = crate::quick::telegram_target(text)?;
    (text.matches(&target).count() == 1).then_some(target)
}

pub fn correct(text: &str, terms: &[Spelling]) -> String {
    let Some(name) = navigable(text) else {
        return text.into();
    };
    let words = name
        .split_whitespace()
        .map(|word| {
            terms
                .iter()
                .find(|t| t.heard.to_lowercase() == word.to_lowercase() && valid_word(&t.written))
                .map_or(word, |t| t.written.as_str())
        })
        .collect::<Vec<_>>()
        .join(" ");
    let next = text.replacen(&name, &words, 1);
    if navigable(&next).as_deref() == Some(&words) {
        next
    } else {
        text.into()
    }
}

// Reconstruct an explicit dictation as text only, with one pass and no cascading replacements.
pub fn dictate(text: &str, terms: &[Spelling]) -> String {
    let mut result = String::new();
    let mut word = String::new();
    for ch in text.chars().chain(std::iter::once('\0')) {
        if ch.is_alphanumeric() || ch == '-' {
            word.push(ch);
            continue;
        }
        if !word.is_empty() {
            result.push_str(
                terms
                    .iter()
                    .find(|t| {
                        t.heard.to_lowercase() == word.to_lowercase() && valid_word(&t.written)
                    })
                    .map_or(word.as_str(), |t| t.written.as_str()),
            );
            word.clear();
        }
        if ch != '\0' {
            result.push(ch);
        }
    }
    result
}

fn argument<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let end = text
        .char_indices()
        .nth(prefix.chars().count())
        .map_or(text.len(), |(n, _)| n);
    if text[..end].to_lowercase() != prefix {
        return None;
    }
    let rest = &text[end..];
    if !rest.is_empty() && !rest.starts_with([' ', ',', ':', '—']) {
        return None;
    }
    Some(
        rest.trim_start_matches([' ', ',', ':', '—'])
            .trim_end_matches(['.', '!', '?'])
            .trim(),
    )
}

pub enum SpeechEvent<'a> {
    Start(bool),
    Heard(&'a str),
    Silence,
    Echo,
    Interrupt,
    End,
}

#[derive(Debug, Eq, PartialEq)]
pub enum TurnEffect {
    Listen,
    Ignore,
    Freeze,
    Finish,
    Submit(String),
    Replace(String),
    AskAgain,
    Remember(Spelling),
    Say(String),
    Dictate(String),
    Preview(String),
}

#[derive(Default)]
pub struct Conversation {
    active: bool,
    continuous: bool,
    generation: u64,
    previous: Option<String>,
    spelling: Option<Spelling>,
}

impl Conversation {
    pub fn continuous(&self) -> bool {
        self.active && self.continuous
    }
    pub fn revision(&self) -> u64 {
        self.generation
    }
    pub fn permits(&self, revision: u64) -> bool {
        self.active && self.generation == revision
    }
    pub fn reduce(&mut self, event: SpeechEvent<'_>) -> TurnEffect {
        use SpeechEvent::*;
        use TurnEffect::*;
        if matches!(event, Echo) {
            return Ignore;
        }
        self.generation = self.generation.wrapping_add(1);
        match event {
            Start(continuous) => {
                self.active = true;
                self.continuous = continuous;
                self.previous = None;
                self.spelling = None;
                Listen
            }
            _ if !self.active => Ignore,
            Interrupt => Freeze,
            Silence if self.continuous => Listen,
            Heard(text) if !is_end(text) => self.utterance(text.trim()),
            _ => {
                self.active = false;
                self.previous = None;
                self.spelling = None;
                Finish
            }
        }
    }

    fn utterance(&mut self, text: &str) -> TurnEffect {
        use TurnEffect::*;
        let flat = crate::pause::phrase_words(text)
            .collect::<Vec<_>>()
            .join(" ");
        if flat == "запомни как пишется" {
            return self.spelling.take().map_or(AskAgain, Remember);
        }
        if matches!(
            flat.as_str(),
            "подожди" | "поправка" | "секунду" | "погоди" | "wait"
        ) {
            return Freeze;
        }
        let next = argument(text, "подожди").unwrap_or(text);
        if let Some(word) = ["я имел в виду", "я имела в виду", "поправка", "фамилия"]
            .into_iter()
            .find_map(|p| argument(next, p))
        {
            self.spelling = None;
            let Some(previous) = self.previous.take() else {
                return AskAgain;
            };
            let Some(name) = navigable(&previous) else {
                return AskAgain;
            };
            let Some((first, heard)) = name.split_once(' ') else {
                return AskAgain;
            };
            if !valid_word(word) || !valid_word(heard) {
                return AskAgain;
            }
            let new_name = format!("{first} {word}");
            let fixed = previous.replacen(&name, &new_name, 1);
            if navigable(&fixed).as_ref() != Some(&new_name) {
                return AskAgain;
            }
            self.spelling = Some(Spelling {
                heard: heard.into(),
                written: word.into(),
            });
            self.previous = Some(fixed.clone());
            return Replace(fixed);
        }
        self.previous = None;
        self.spelling = None;
        for (prefix, create) in [
            ("проба", Preview as fn(String) -> TurnEffect),
            ("пробная команда", Preview),
            ("preview", Preview),
            ("say", Say),
            ("dictation", Dictate),
            ("произнеси", Say),
            ("диктовка", Dictate),
        ] {
            if let Some(body) = argument(text, prefix) {
                let body = body.trim_matches(['«', '»', '"', '“', '”']).trim();
                return if body.is_empty() {
                    AskAgain
                } else {
                    create(body.into())
                };
            }
        }
        if text.is_empty() || next != text {
            return AskAgain;
        }
        if text.len() < 2048 && navigable(text).is_some() {
            self.previous = Some(text.into());
        }
        Submit(text.into())
    }
}

pub fn is_end(text: &str) -> bool {
    crate::pause::only_stop_words(text)
        || matches!(
            crate::pause::phrase_words(text)
                .collect::<Vec<_>>()
                .join(" ")
                .as_str(),
            "закончи разговор" | "заверши разговор" | "конец разговора" | "end conversation"
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use SpeechEvent::*;
    use TurnEffect::*;

    const FIND: &str = "В Telegram без поиска найди Алексея Никитина";
    #[test]
    fn interrupt_replaces_target_before_execution() {
        let mut c = Conversation::default();
        assert_eq!(c.reduce(Heard(FIND)), Ignore);
        c.reduce(Start(true));
        assert_eq!(c.reduce(Heard(FIND)), Submit(FIND.into()));
        let first = c.revision();
        assert_eq!(c.reduce(Interrupt), Freeze);
        assert!(!c.permits(first));
        assert_eq!(c.reduce(Echo), Ignore);
        assert_eq!(
            c.reduce(Heard("Я имел в виду Новикова")),
            Replace("В Telegram без поиска найди Алексея Новикова".into())
        );
        assert_eq!(c.reduce(Silence), Listen);
        assert_eq!(
            c.reduce(Heard("запомни, как пишется")),
            Remember(Spelling {
                heard: "Никитина".into(),
                written: "Новикова".into()
            })
        );
        assert_eq!(c.reduce(Heard("закончи разговор")), Finish);
        assert_eq!(c.reduce(Heard("тише")), Ignore);
        assert!(!c.continuous());
    }

    #[test]
    fn no_ambient_correction_delivery_or_permission() {
        let mut c = Conversation::default();
        c.reduce(Start(false));
        c.reduce(Heard(
            "В Telegram без поиска отправь Алексею Никитину голосовое «Привет»",
        ));
        assert_eq!(
            c.reduce(Heard("Подожди, я имела в виду Новикова")),
            AskAgain
        );
        assert_eq!(c.reduce(Heard("запомни как пишется")), AskAgain);
        assert_eq!(c.reduce(Silence), Finish);
        c.reduce(Start(true));
        c.reduce(Heard(FIND));
        assert_eq!(c.reduce(Heard("поправка, отмени и отправь Саше")), AskAgain);
        assert_eq!(c.reduce(Heard("стоп")), Finish);
    }

    #[test]
    fn preview_and_spoken_content_are_never_submitted() {
        let mut c = Conversation::default();
        c.reduce(Start(true));
        for (text, effect) in [
            ("Проба, открой Блокнот", Preview("открой Блокнот".into())),
            ("Произнеси «Стоп»", Say("Стоп".into())),
            ("Say stop", Say("stop".into())),
            ("Preview open notepad", Preview("open notepad".into())),
            ("Dictation, test", Dictate("test".into())),
            ("Диктовка, отправь Сергею", Dictate("отправь Сергею".into())),
            (
                "Пробная команда: отправь ему голосовое",
                Preview("отправь ему голосовое".into()),
            ),
        ] {
            assert_eq!(c.reduce(Heard(text)), effect);
        }
        assert_eq!(c.reduce(Heard("подожди")), Freeze);
    }

    #[test]
    fn dictionary_is_local_whole_word_and_non_executable() {
        let mut terms = vec![];
        let remember = Spelling {
            heard: "Никитина".into(),
            written: "Новикова".into(),
        };
        remember.save_into(&mut terms).unwrap();
        assert_eq!(
            correct(FIND, &terms),
            "В Telegram без поиска найди Алексея Новикова"
        );
        assert_eq!(
            correct("Никитина123 «Никитина»", &terms),
            "Никитина123 «Никитина»"
        );
        assert_eq!(
            correct("отправь Никитина голосовое", &terms),
            "отправь Никитина голосовое"
        );
        for word in [
            "отправь",
            "да",
            "нет",
            "нажми",
            "удали всё",
            "запиши",
            " ",
            "ok",
            "скажи\n",
        ] {
            assert!(Spelling {
                heard: "новая".into(),
                written: word.into()
            }
            .save_into(&mut terms)
            .is_err());
        }
        assert_eq!(terms.len(), 1);
    }
}
#[cfg(test)]
mod recognition {
    use super::*;
    #[test]
    fn a_live_mic_is_opt_in_and_never_uses_an_unrequested_fallback() {
        let old: crate::config::VoiceConfig = toml::from_str("follow_up=true").unwrap();
        assert!(!old.continuous);
        assert!(old.spellings.is_empty());
        assert_eq!(input(true, true, true), Recognition::Local);
        assert_eq!(input(true, false, true), Recognition::Unavailable);
        assert_eq!(input(false, true, false), Recognition::Local);
        assert_eq!(input(false, false, true), Recognition::Configured);
        assert!(interrupt_word("подожди"));
        assert!(!interrupt_word("скажи подожди"));
        assert!(!interrupt_word("подожди в холле"));
        assert!(is_end("Закончи разговор."));
    }
    #[test]
    fn local_decoder_only_accepts_recorded_mono_pcm() {
        let mut audio = [0u8; 48];
        audio[..4].copy_from_slice(b"RIFF");
        audio[4..8].copy_from_slice(&40u32.to_le_bytes());
        audio[8..16].copy_from_slice(b"WAVEfmt ");
        audio[16..20].copy_from_slice(&16u32.to_le_bytes());
        audio[20] = 1;
        audio[22] = 1;
        audio[24..28].copy_from_slice(&16000u32.to_le_bytes());
        audio[28..32].copy_from_slice(&32000u32.to_le_bytes());
        audio[32] = 2;
        audio[34] = 16;
        audio[36..40].copy_from_slice(b"data");
        audio[40] = 4;
        audio[44..].copy_from_slice(&[255, 255, 5, 0]);
        assert_eq!(local_pcm(&audio), Some(vec![-1, 5]));
        assert!(local_pcm(&audio[..47]).is_none());
        audio[22] = 2;
        assert!(local_pcm(&audio).is_none());
        assert!(local_pcm(&[]).is_none());
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recognition {
    Local,
    Tiny,
    Configured,
    Unavailable,
}

pub fn input(local_only: bool, installed: bool, provider: bool) -> Recognition {
    match (local_only, installed, provider) {
        (false, _, true) => Recognition::Configured,
        (_, true, _) => Recognition::Local,
        _ => Recognition::Unavailable,
    }
}

pub const INTERRUPTS: &[&str] = &["подожди", "поправка", "погоди", "секунду"];
pub fn interrupt_word(text: &str) -> bool {
    INTERRUPTS.contains(&text.trim().to_lowercase().as_str())
}

/// Input is our own Mic::record PCM16, never a supplied file.
pub fn local_pcm(wav: &[u8]) -> Option<Vec<i16>> {
    let data = wav.get(44..)?;
    if data.is_empty()
        || !data.len().is_multiple_of(2)
        || data.len() > 16000 * 2 * 50
        || &wav[..4] != b"RIFF"
        || wav[4..8] != ((wav.len() - 8) as u32).to_le_bytes()
        || &wav[8..16] != b"WAVEfmt "
        || wav[16..20] != 16u32.to_le_bytes()
        || wav[20..24] != [1, 0, 1, 0]
        || wav[24..28] != 16000u32.to_le_bytes()
        || wav[28..32] != 32000u32.to_le_bytes()
        || wav[32..36] != [2, 0, 16, 0]
        || &wav[36..40] != b"data"
        || wav[40..44] != (data.len() as u32).to_le_bytes()
    {
        return None;
    }
    Some(
        data.as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(i16::from_le_bytes)
            .collect(),
    )
}
