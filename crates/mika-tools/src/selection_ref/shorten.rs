use std::sync::LazyLock;
/// A conservative check for a shortening operation. The user still reviews
/// the diff, as retaining these tokens does not verify meaning or attribution.
pub fn keeps_facts(source: &str, answer: &str) -> bool {
    static TERMS: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(concat!(
            r"(?i)(?:https?://|www\.)[^\s<>]+|",
            r"[-−+]?\d+(?:[ \x{a0}\x{202f}]\d{3})*(?:[.,:/-]\d+)*",
            r"(?:[ \x{a0}\x{202f}]*(?:",
            r"°[cfс]|[ксмд]?м|[mck]?m|[мк]?[гл]|[μµmck]?[gl]|",
            r"[мкг]?гц|[mkgt]?hz|[mkgt]?i?b|[кмгт]?б|[кмгт]?бит|",
            r"секунд[аыу]?|сек|мс|с|минут[аыу]?|мин|ч|час(?:а|ов)?|дн(?:я|ей)?|день|",
            r"недел[ьяию]|месяц(?:а|ев)?|лет|год(?:а|ов)?|шт|тыс|млн|млрд|трлн|",
            r"ms|s|sec(?:onds?)?|mins?|minutes?|h|hours?|days?|weeks?|months?|years?|",
            r"hundred|thousand|million|billion|trillion)\b[²³]?)?|",
            r"[%₽$£€¥₸₴₹]|\b(?:руб(?:лей|ль|ля)?|доллар(?:ов|а)?|евро|usd|rub|eur)\b"
        ))
        .expect("selection terms")
    });
    let terms = |text: &str| {
        TERMS
            .find_iter(text)
            .map(|m| {
                m.as_str()
                    .trim_end_matches(['.', ',', ')', ';', '!', '»'])
                    .replace(['\u{a0}', '\u{202f}'], " ")
            })
            .collect::<Vec<_>>()
    };
    terms(source) == terms(answer)
}

/// Explicit, reversible-in-preview edits for everyday correspondence. This
/// doesn't try to summarize an arbitrary document or infer what to delete.
pub fn condense(text: &str) -> Option<String> {
    if text.trim().is_empty()
        || text.chars().count() > 8_000
        || text.contains([
            '\0', '`', '"', '«', '»', '„', '“', '”', '{', '}', '<', '>', '\'',
        ])
        || text.split_whitespace().any(|word| {
            word.contains('=') && !word.starts_with("https://") && !word.starts_with("http://")
        })
        || text
            .lines()
            .any(|line| line.starts_with("    ") || line.starts_with('\t'))
    {
        return None;
    }
    static PHRASES: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(concat!(
            r"\b(?:[Вв] (?:настоящее время|данный момент(?: времени)?)|[Нн]а данный момент|",
            r"[Дд]ля того,? чтобы|[Вв] случае если|[Сс]ообщаем о том, что|",
            r"[Вв] связи с тем, что|[Пп]о причине того, что|",
            r"[Ii]n order to|[Aa]t this point in time|[Dd]ue to the fact that)\b"
        ))
        .expect("selection phrases")
    });
    let result = PHRASES.replace_all(text, |m: &regex::Captures<'_>| {
        let phrase = &m[0];
        let (lower, upper) = match phrase.to_lowercase().as_str() {
            "для того чтобы" | "для того, чтобы" => ("чтобы", "Чтобы"),
            "в случае если" => ("если", "Если"),
            "сообщаем о том, что" => ("сообщаем, что", "Сообщаем, что"),
            "в связи с тем, что" | "по причине того, что" => {
                ("так как", "Так как")
            }
            "in order to" => ("to", "To"),
            "at this point in time" => ("now", "Now"),
            "due to the fact that" => ("because", "Because"),
            _ => ("сейчас", "Сейчас"),
        };
        if phrase.starts_with(char::is_uppercase) {
            upper
        } else {
            lower
        }
    });
    (result.chars().count() < text.chars().count() && keeps_facts(text, &result))
        .then(|| result.into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserve_quantities_durations_and_units_in_order() {
        for (source, changed) in [
            ("Пакет 5 МБ", "Пакет 5 ГБ"),
            ("Вес 120 кг", "Вес 120"),
            ("Время 10 минут", "Время 10 часов"),
            ("Путь 16 км, путь 34 м", "16 м, 34 км"),
            ("Температура 12 °C", "12 °F"),
            ("Доставка до 24 ч", "24 дня"),
            ("Задержка 150ms", "150s"),
            ("Cost 10 million USD", "Cost 10 USD"),
            ("Масса 35 мг", "35 г"),
            ("1 м²", "1 м³"),
            ("код 474, 402", "код 474"),
        ] {
            assert!(!keeps_facts(source, changed), "{source}");
        }
        assert!(keeps_facts("В пути 1\u{a0}005 км и 90 м", "1 005 км, 90 м"));
        assert!(keeps_facts("28.06 в 17:30", "28.06, 17:30"));
    }

    #[test]
    fn focused_local_edits_preserve_lists_links_and_negation() {
        let source = "На данный момент скидка 15 % не действует.\r\n\r\n• Для того чтобы сверить 12 345 ₽, см. https://example.org/p?q=10\r\n";
        let expect = "Сейчас скидка 15 % не действует.\r\n\r\n• Чтобы сверить 12 345 ₽, см. https://example.org/p?q=10\r\n";
        assert_eq!(condense(source).as_deref(), Some(expect));
        assert_eq!(
            condense("Please use the PDF in order to confirm 25 kg.").as_deref(),
            Some("Please use the PDF to confirm 25 kg.")
        );
        assert_eq!(
            condense("Сообщаем о том, что файл не готов.").as_deref(),
            Some("Сообщаем, что файл не готов.")
        );
        assert_eq!(
            condense(
                "В настоящее время сборка весит 4 ГБ.\nВ случае если есть ошибки, не отправляй."
            )
            .as_deref(),
            Some("Сейчас сборка весит 4 ГБ.\nЕсли есть ошибки, не отправляй.")
        );
        assert_eq!(
            condense("В данный момент времени ещё рано.").as_deref(),
            Some("Сейчас ещё рано.")
        );
    }

    #[test]
    fn keep_quotations_source_code_and_ambiguous_text_for_manual_review() {
        for text in [
            "",
            "На данный момент\0",
            "Коротко.",
            "«На данный момент здесь\nв настоящее время»",
            "`На данный момент`",
            "x = \"В настоящее время\";",
            "> На данный момент ничего.",
            "    На данный момент код",
            "IN ORDER TO SAVE",
            "prefix_в настоящее время",
            "отметка `in order to`",
        ] {
            assert_eq!(condense(text), None, "{text}");
        }
        assert_eq!(condense(&"На данный момент. ".repeat(500)), None);
    }
}
