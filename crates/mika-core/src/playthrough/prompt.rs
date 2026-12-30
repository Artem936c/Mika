//! Local speech/text shortcuts for the explicitly selected save.
//! There is no voice grant for a screen read or a deeper hint.
#[derive(Debug, Clone, Copy, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Prompt {
    Open,
    Recap,
    Hint,
    Next,
}
pub fn interpret(text: &str, names: &[&str], active: bool) -> Option<Prompt> {
    if text.len() > 200 {
        return None;
    }
    match crate::quick::trimmed(text, names).join(" ").as_str() {
        "игровой напарник"
        | "открой игрового напарника"
        | "open game companion"
        | "open my game notes" => Some(Prompt::Open),
        _ if !active => None,
        "где остановились"
        | "где мы остановились"
        | "на чем мы остановились"
        | "на чем остановились"
        | "where did we leave off"
        | "where were we" => Some(Prompt::Recap),
        "один намек"
        | "дай один намек"
        | "дай намек"
        | "дай одну подсказку"
        | "one hint"
        | "give me one hint"
        | "give me a hint" => Some(Prompt::Hint),
        "следующий шаг" | "покажи следующий шаг" | "next step" | "show the next step" => {
            Some(Prompt::Next)
        }
        _ => None,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_shortcut_never_starts_observation_or_approves_a_spoiler() {
        let parse = |s: &str, active| interpret(s, &["Мика"], active);
        assert_eq!(
            parse("Мика, на чём мы остановились?", true),
            Some(Prompt::Recap)
        );
        assert_eq!(parse("Дай один намёк", true), Some(Prompt::Hint));
        assert_eq!(parse("Мика, следующий шаг", true), Some(Prompt::Next));
        assert_eq!(parse("open game companion", false), Some(Prompt::Open));
        assert_eq!(parse("Где остановились", false), None);
        for s in [
            "дай один намёк и жми",
            "покажи экран",
            "да, одобряю",
            "да",
            "скажи следующий шаг",
            "confirm",
            "what happened after chapter two",
            "",
        ] {
            assert_eq!(parse(s, true), None)
        }
    }
}
