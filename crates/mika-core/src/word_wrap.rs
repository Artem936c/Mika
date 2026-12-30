//! A local, single-setting command. Only a completed check may supply
//! a referent for "включи". A referent never authorizes a window or an action.
use crate::i18n::Lang;
use crate::work_order::{WindowSource, WorkOrders};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Show,
    Enable,
    Disable,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Intent {
    pub action: Action,
    pub continuation: bool,
}

#[derive(Clone, Debug)]
pub struct Request {
    pub intent: Intent,
    pub previous: Option<WindowSource>,
}

pub(crate) struct Hint {
    pub(crate) task: crate::work_order::TaskId,
    pub(crate) shown: bool,
    pub(crate) source: WindowSource,
    pub(crate) when: Instant,
}

impl Hint {
    pub(crate) fn recent(&self) -> bool {
        self.when.elapsed() < Duration::from_secs(120)
    }
}
impl WorkOrders {
    pub(crate) fn can_continue_wrap(&self) -> bool {
        self.state
            .lock()
            .wrap_hint
            .as_ref()
            .is_some_and(Hint::recent)
    }
}

/// Match whole requests, never an imperative embedded in a question or
/// quotation. Either side of the setting can name the application.
pub(crate) fn parse(phrase: &str, lang: Lang, follow_up: bool) -> Option<Intent> {
    use Action::*;
    let (place, settings, show, on, off): (&str, &[&str], &[&str], &[&str], &[&str]) = match lang {
        Lang::Ru => (
            "в блокноте",
            &[
                "перенос строк",
                "перенос по словам",
                "перенос по словам и строкам",
                "автоперенос строк",
            ],
            &[
                "покажи",
                "покажи мне",
                "покажи где",
                "покажи где включить",
                "покажи как включить",
                "покажи где находится",
                "где находится",
                "где",
                "как включить",
                "где включить",
            ],
            &["включи", "включить", "включи мне"],
            &["выключи", "отключи", "выключить", "отключить"],
        ),
        Lang::En => (
            "in notepad",
            &["word wrap", "word wrapping"],
            &[
                "show",
                "show me",
                "show me where to enable",
                "where is",
                "how do i enable",
            ],
            &["enable", "turn on"],
            &["disable", "turn off"],
        ),
    };
    let at_start = phrase.strip_prefix(place).and_then(|s| s.strip_prefix(' '));
    let at_end = phrase.strip_suffix(place).and_then(|s| s.strip_suffix(' '));
    let body = at_start.or(at_end).unwrap_or(phrase);
    for (action, verbs) in [(Show, show), (Enable, on), (Disable, off)] {
        for verb in verbs {
            if follow_up && phrase == *verb && action != Show {
                return Some(Intent {
                    action,
                    continuation: true,
                });
            }
            let Some(rest) = body.strip_prefix(verb).and_then(|s| s.strip_prefix(' ')) else {
                continue;
            };
            let inside = rest.strip_prefix(place).and_then(|s| s.strip_prefix(' '));
            let mut setting = inside.unwrap_or(rest);
            if action == Show {
                setting = setting.strip_prefix("включить ").unwrap_or(setting);
            }
            let explicit = at_start.is_some() || at_end.is_some() || inside.is_some();
            if !explicit && !follow_up {
                continue;
            }
            if settings.contains(&setting)
                || action == Show
                    && matches!(
                        setting,
                        "настройку переноса строк"
                            | "настройку переноса по словам"
                            | "настройка переноса строк"
                            | "настройка переноса по словам"
                            | "the word wrap setting"
                            | "word wrap setting"
                    )
            {
                return Some(Intent {
                    action,
                    continuation: !explicit,
                });
            }
        }
    }
    None
}
