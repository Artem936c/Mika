//! Resolve a short follow-up locally. A target is just a correlation key.
//! This module cannot read files, game state, console output or a chat.
use crate::work_order::LocalRequest;
use serde::Serialize;
use std::time::{Duration, Instant};
#[cfg(test)]
mod tests;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TaskRef {
    Project {
        job: u64,
        run: String,
        task: u64,
        epoch: u64,
    },
    Batch {
        job: u64,
        run: String,
    },
    Game {
        task: u64,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Intent {
    Errors,
    All,
    Open,
    End,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Topic {
    Report,
    Project,
    Game,
    Batch,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TurnRef {
    pub topic: Topic,
    pub intent: Intent,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TargetDecision {
    Missing,
    One(TaskRef),
    Ask(Vec<TaskRef>),
}

pub fn resolve_turn(turn: &TurnRef, active: &[TaskRef]) -> TargetDecision {
    let mut found = Vec::new();
    for item in active {
        let relevant = match item {
            TaskRef::Game { .. } => {
                turn.topic == Topic::Game && matches!(turn.intent, Intent::Open | Intent::End)
            }
            TaskRef::Project { .. } => matches!(turn.topic, Topic::Project | Topic::Report),
            TaskRef::Batch { .. } => {
                matches!(turn.topic, Topic::Batch | Topic::Report) && turn.intent != Intent::End
            }
        };
        if relevant && !found.contains(item) {
            found.push(item.clone())
        }
    }
    match found.as_slice() {
        [] => TargetDecision::Missing,
        [one] => TargetDecision::One(one.clone()),
        _ => TargetDecision::Ask(found),
    }
}

/// Only a whole local command from the owner. Do not match quoted phrases,
/// a substring of a dictation or text coming from an attachment or a tool.
pub fn interpret(text: &str, names: &[&str]) -> Option<TurnRef> {
    if text.len() > 420 || text.chars().any(char::is_control) {
        return None;
    }
    let folded = text.trim().to_lowercase().replace('ё', "е");
    let mut phrase = folded.trim_end_matches(['.', '!', '?']).trim();
    for alias in names {
        let name = alias.trim().to_lowercase().replace('ё', "е");
        if name.is_empty() {
            continue;
        }
        if let Some(rest) = phrase
            .strip_prefix(&name)
            .filter(|s| s.starts_with([',', ' ']))
        {
            phrase = rest.trim_start_matches([',', ' ']);
            break;
        }
    }
    let plain = phrase
        .replace(['—', '–', ','], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    use Intent::*;
    use Topic::*;
    let (topic, intent) = match plain.as_str() {
        "в отчет только ошибки"
        | "в отчете только ошибки"
        | "только ошибки в отчете"
        | "в отчет включи только ошибки"
        | "включи в отчет только ошибки"
        | "в отчет добавь только ошибки"
        | "оставь в отчете только ошибки"
        | "покажи в отчете только ошибки"
        | "только ошибки в отчет"
        | "only errors in the report"
        | "show only errors in the report"
        | "include only errors in the report" => (Report, Errors),
        "в отчет все результаты"
        | "в отчет включи все результаты"
        | "в отчете все результаты"
        | "покажи весь отчет"
        | "покажи полный отчет"
        | "show all results in the report"
        | "show the full report" => (Report, All),
        "в отчет проекта только ошибки"
        | "в отчет по проекту только ошибки"
        | "только ошибки в отчете проекта"
        | "в отчете проекта только ошибки"
        | "покажи только упавшие тесты"
        | "покажи только упавшие проверки"
        | "в отчет только упавшие проверки"
        | "в отчет добавь только упавшие проверки и что ты изменила"
        | "only failed tests in the report"
        | "show only failed tests"
        | "only errors in the project report" => (Project, Errors),
        "в отчет проекта все результаты"
        | "покажи все результаты проверки"
        | "покажи все тесты"
        | "show all test results"
        | "show all tests" => (Project, All),
        "вернись к проверке проекта"
        | "покажи проверку проекта"
        | "открой отчет проекта"
        | "open project checks"
        | "back to project checks" => (Project, Open),
        "останови проверку проекта"
        | "отмени проверку проекта"
        | "stop the project check"
        | "stop project checks" => (Project, End),
        "вернись к игре"
        | "к игровому напарнику"
        | "открой игрового напарника"
        | "back to the game"
        | "open the game companion" => (Game, Open),
        "заверши игровое поручение"
        | "останови игрового напарника"
        | "выключи игрового напарника"
        | "stop the game companion" => (Game, End),
        "в отчете по папке только ошибки"
        | "в отчет по папке только ошибки"
        | "only errors in the folder report" => (Batch, Errors),
        "покажи весь отчет по папке" | "show the full folder report" => {
            (Batch, All)
        }
        _ => return None,
    };
    Some(TurnRef { topic, intent })
}

/// Capture *before* listening or waiting in the chat queue. A later job
/// started during transcription must not silently inherit this instruction.
pub struct Capture {
    guard: LocalRequest,
    tasks: Vec<TaskRef>,
}
impl Capture {
    pub fn new(guard: LocalRequest, tasks: Vec<TaskRef>) -> Self {
        Self { guard, tasks }
    }
}
#[derive(Serialize, Clone)]
pub struct Offer {
    pub ticket: u64,
    pub intent: Intent,
    pub choices: Vec<TaskRef>,
}
#[derive(Serialize)]
pub struct Delivery {
    pub target: TaskRef,
    pub intent: Intent,
}
struct Pending {
    guard: LocalRequest,
    offer: Offer,
    created: Instant,
}
#[derive(Default)]
pub struct Router {
    next: u64,
    pending: Option<Pending>,
}
impl Router {
    pub fn clear(&mut self) {
        self.pending = None
    }
    pub fn offer(&mut self, turn: TurnRef, capture: Capture) -> Offer {
        self.clear();
        self.next = self.next.saturating_add(1);
        let Capture { guard, tasks } = capture;
        let choices = if !guard.is_current() || self.next > 9_007_199_254_740_990 {
            vec![]
        } else {
            match resolve_turn(&turn, &tasks) {
                TargetDecision::Missing => vec![],
                TargetDecision::One(one) => vec![one],
                TargetDecision::Ask(items) => items,
            }
        };
        let offer = Offer {
            ticket: self.next,
            intent: turn.intent,
            choices,
        };
        if !offer.choices.is_empty() {
            self.pending = Some(Pending {
                guard,
                offer: offer.clone(),
                created: Instant::now(),
            });
        }
        offer
    }
    /// Old responses cannot consume a newer choice. Once accepted, a
    /// response cannot be replayed, even if its recipient just disappeared.
    pub fn take(&mut self, ticket: u64, index: usize, active: &[TaskRef]) -> Option<Delivery> {
        let p = self.pending.take_if(|v| v.offer.ticket == ticket)?;
        let target = p.offer.choices.into_iter().nth(index)?;
        if p.created.elapsed() > Duration::from_secs(90)
            || !active.contains(&target)
            || !p.guard.is_current()
        {
            return None;
        }
        Some(Delivery {
            target,
            intent: p.offer.intent,
        })
    }
}
