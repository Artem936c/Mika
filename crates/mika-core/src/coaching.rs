//! One local lesson. A hint stores no grant. Re-read the input device at
//! handover, and verify a changing meter on that same device before success.
use serde::{Deserialize, Serialize};

mod service;
pub use service::*;

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intent {
    Explain,
    TakeOver,
    Check,
    Remember,
    Forget,
    Home,
    Quiet(bool),
    Profile(crate::workplace::Mode),
    Workday,
    Player,
    Load,
    Inbox,
    EndInbox,
}

pub fn parse(text: &str, names: &[&str], lesson: bool) -> Option<Intent> {
    use Intent::*;
    let words = crate::quick::trimmed(text, names).join(" ");
    // These are read-only questions. Keep the question mark guard for
    // mutating intents such as “Я играю?”.
    if matches!(
        words.as_str(),
        "кому я еще не ответил"
            | "кому я еще не ответила"
            | "покажи входящие"
            | "проверь входящие"
            | "входящие без ответа"
            | "show inbox"
            | "who needs a reply"
    ) {
        return Some(Inbox);
    }
    if matches!(
        words.as_str(),
        "почему сейчас все тормозит"
            | "почему все тормозит"
            | "покажи нагрузку пк"
            | "покажи нагрузку компьютера"
            | "why is my pc slow"
            | "show system load"
    ) {
        return Some(Load);
    }
    // TinyASR can insert a sentence boundary into this exact phrase.
    // It only opens a workspace preview. Keep send and mutations strict.
    if words == "начни рабочий день"
        && text
            .chars()
            .all(|c| c.is_alphabetic() || c.is_whitespace() || matches!(c, '.' | ',' | '!'))
    {
        return Some(Workday);
    }
    if text
        .trim()
        .trim_end_matches(['!', '.'])
        .chars()
        .any(|c| !c.is_alphanumeric() && !c.is_whitespace() && c != ',')
    {
        return None;
    }
    Some(match words.as_str() {
        "перестань следить"
        | "перестань следить за входящими"
        | "заверши обзор входящих"
        | "stop watching inbox"
        | "end inbox review" => EndInbox,
        "объясни как настроить микрофон"
        | "научи настраивать микрофон"
        | "покажи как настроить микрофон"
        | "покажи где usb audio"
        | "покажи где юсб аудио"
        | "покажи микрофон usb audio"
        | "show me how to set up the microphone"
        | "show usb audio" => Explain,
        "дальше сама" | "продолжи сама" | "take over" if lesson => TakeOver,
        "проверь микрофон"
        | "проверь уровень микрофона"
        | "test microphone"
        | "check microphone" => Check,
        "запомни этот микрофон для дома"
        | "запомни микрофон для дома"
        | "remember this microphone for home" => Remember,
        "забудь домашний микрофон" | "забудь микрофон для дома" | "forget my home microphone" => {
            Forget
        }
        "выбери домашний микрофон" | "используй домашний микрофон" | "use my home microphone" => {
            Home
        }
        "я работаю" | "включи профиль работа" | "work mode" => {
            Profile(crate::workplace::Mode::Work)
        }
        "я играю" | "включи профиль игра" | "game mode" => {
            Profile(crate::workplace::Mode::Play)
        }
        "начни рабочий день" | "верни рабочее место" | "start my workday" => {
            Workday
        }
        "сделай тише на время звонка"
        | "приглуши музыку на время звонка"
        | "сделай музыку тише на время звонка"
        | "turn music down for the call" => Player,
        "я на звонке" | "включи тихий режим" | "i am on a call" | "quiet mode" => {
            Quiet(true)
        }
        "звонок окончен"
        | "звонок закончен"
        | "я закончил звонок"
        | "выключи тихий режим"
        | "end quiet mode"
        | "call finished" => Quiet(false),
        _ => return None,
    })
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum CoachMode {
    Explain,
    TakeOver,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Missing,
    Choose,
    Permission,
    Point,
    Select,
    Changed,
    Ready,
    Measure,
    NoSignal,
    Verified,
}

#[derive(Debug, Clone, Default)]
pub struct CoachStep {
    /// An exact label after manual selection. None means to find USB Audio.
    pub target: Option<String>,
    pub last: Option<Action>,
    pub attempted: bool,
}

#[derive(Debug, Copy, Clone, Default, PartialEq, Eq)]
pub enum Meter {
    #[default]
    Unknown,
    Flat,
    Responding,
}

/// Consecutive 50 ms RMS readings. Reject missing samples, clicks, static
/// levels, invalid readings and mic noise near zero. This measures activity,
/// not whether speech is intelligible.
pub fn meter(levels: &[f32]) -> Meter {
    if levels.len() < 6 || levels.iter().any(|v| !(0.0..=1.0).contains(v)) {
        return Meter::Flat;
    }
    let peak = levels.iter().copied().fold(0.0, f32::max);
    let floor = levels.iter().copied().fold(1.0, f32::min);
    if peak - floor >= 0.006
        && levels.iter().filter(|v| **v >= 0.008).count() >= 3
        && levels
            .windows(2)
            .filter(|w| (w[0] - w[1]).abs() > 0.002)
            .count()
            >= 2
    {
        Meter::Responding
    } else {
        Meter::Flat
    }
}

#[derive(Clone, Default)]
pub struct Evidence {
    pub devices: Vec<String>,
    pub selected: String,
    pub allowed: bool,
    pub meter: Meter,
    pub quiet: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cue {
    pub action: Action,
    pub target: Option<String>,
    pub verified: bool,
    pub speak: bool,
}

pub fn coach_next(step: &CoachStep, observed: &Evidence, mode: CoachMode) -> Cue {
    use Action::*;
    let mut choices = observed.devices.iter().filter(|name| {
        if let Some(target) = &step.target {
            *name == target
        } else {
            name.to_lowercase().contains("usb audio")
        }
    });
    let target = choices.next();
    let multiple = choices.next().is_some();
    let action = match target {
        None => Missing,
        _ if multiple => Choose,
        _ if !observed.allowed => Permission,
        Some(name) if *name != observed.selected => {
            if step.attempted {
                Changed
            } else if mode == CoachMode::Explain {
                Point
            } else {
                Select
            }
        }
        Some(_) => match observed.meter {
            Meter::Flat => NoSignal,
            Meter::Responding => Verified,
            Meter::Unknown if mode == CoachMode::Explain => Ready,
            Meter::Unknown => Measure,
        },
    };
    Cue {
        action,
        target: target.filter(|_| !multiple).cloned(),
        verified: action == Verified,
        speak: !observed.quiet && step.last != Some(action) && !matches!(action, Select | Measure),
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Preference {
    pub name: String,
    pub source: PreferenceSource,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PreferenceSource {
    Voice,
    Chat,
    Settings,
}
