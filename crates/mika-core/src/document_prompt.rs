//! Only local navigation and explaining the current calculation.
//! A phrase never confers access to a file, starts a write or resolves a conflict.
use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "show", content = "period", rename_all = "snake_case")]
pub enum Prompt {
    Open,
    Period(String),
    Status,
    Evidence,
}

pub fn interpret(text: &str, names: &[&str], active: bool) -> Option<Prompt> {
    if text.len() > 256 {
        return None;
    }
    let words = crate::quick::trimmed(text, names);
    let s = words.join(" ");
    match s.as_str() {
        "открой отчет" | "покажи отчет" | "open the report" | "open report" => {
            Some(Prompt::Open)
        }
        "итог отчета"
        | "какой итог отчета"
        | "сколько получилось в отчете"
        | "report total"
        | "show report total"
            if active =>
        {
            Some(Prompt::Status)
        }
        "откуда сумма"
        | "откуда сумма в отчете"
        | "покажи источники отчета"
        | "из чего сложилась сумма"
        | "show report sources"
        | "where is the total from"
            if active =>
        {
            Some(Prompt::Evidence)
        }
        _ if !active => {
            let spec = s
                .strip_prefix("открой отчет за ")
                .or_else(|| s.strip_prefix("собери отчет за "))
                .or_else(|| s.strip_prefix("open report for "))?;
            let (m, y) = spec.strip_suffix(" года").unwrap_or(spec).split_once(' ')?;
            if y.len() != 4
                || !y.bytes().all(|c| c.is_ascii_digit())
                || y.parse::<u16>().ok()? < 1900
            {
                return None;
            }
            let index = [
                "январь",
                "февраль",
                "март",
                "апрель",
                "май",
                "июнь",
                "июль",
                "август",
                "сентябрь",
                "октябрь",
                "ноябрь",
                "декабрь",
            ]
            .iter()
            .position(|s| *s == m)
            .or_else(|| {
                [
                    "january",
                    "february",
                    "march",
                    "april",
                    "may",
                    "june",
                    "july",
                    "august",
                    "september",
                    "october",
                    "november",
                    "december",
                ]
                .iter()
                .position(|s| *s == m)
            })?;
            Some(Prompt::Period(format!("{y}-{:02}", index + 1)))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_explanation_needs_a_current_report_and_never_means_send() {
        let parse = |s: &str, active| interpret(s, &["Мика", "Mika"], active);
        assert_eq!(parse("Мика, откуда сумма?", true), Some(Prompt::Evidence));
        assert_eq!(parse("show report sources", true), Some(Prompt::Evidence));
        assert_eq!(parse("Итог отчёта", true), Some(Prompt::Status));
        assert_eq!(parse("Открой отчёт", false), Some(Prompt::Open));
        assert_eq!(
            parse("Открой отчёт за март 2026 года", false),
            Some(Prompt::Period("2026-03".into()))
        );
        for s in [
            "Откуда сумма?",
            "Не открывай отчёт",
            "Отправь отчёт",
            "отчёт за март",
            "Вставь в письмо открытый отчёт",
            "Откуда сумма счёта",
            "show report sources and send",
            "Открой отчёт за март 2026 и отправь",
            "Открой отчёт за июнь 30310",
        ] {
            assert!(parse(s, false).is_none(), "{s}");
        }
        for s in [
            "Собери отчёт и замени оригиналы",
            "Открой отчёт за март 2027",
            "откуда сумма и покажи фото",
        ] {
            assert!(parse(s, true).is_none(), "{s}");
        }
    }
}
