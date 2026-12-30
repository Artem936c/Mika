//! Real local TinyASR transcripts and an optional end-to-end fixture.
//! We only check the chosen operation. Never start a task or send anything.
use super::says_send;
use mika_core::{
    coaching::Intent,
    i18n::Lang,
    quick::{match_quick, QuickAction},
};

fn check(i: usize, heard: &str) {
    assert_eq!(says_send(heard), matches!(i, 1 | 3), "row {i}");
    let expected = match i {
        1..=4 => {
            assert!(
                match_quick(heard, Lang::Ru, &["мика"]).is_none(),
                "second path in row {i}"
            );
            return;
        }
        5 => Intent::Player,
        6 => Intent::Load,
        7 => Intent::Inbox,
        8 => Intent::EndInbox,
        9 => Intent::Workday,
        _ => panic!("unknown recording"),
    };
    assert_eq!(
        match_quick(heard, Lang::Ru, &["мика"]),
        Some(QuickAction::Coach(expected)),
        "row {i}"
    );
}

#[test]
fn tinyasr_desk_does_not_send_a_negation_or_a_reported_request() {
    for (i, text) in [
        "Отправь этот черновик.",
        "Не отправляй этот черновик.",
        "Мика, отправь этот черновик!",
        "Спроси, отправит ли этот черновик.",
        "Сделай тише на время звонка.",
        "Почему сейчас всё тормозит?",
        "Кому? Я ещё не ответил.",
        "Перестань следить за входящими!",
        "Начни. Рабочий день.",
    ]
    .iter()
    .enumerate()
    {
        check(i + 1, text)
    }
}

#[test]
#[ignore = "optional local nine-command TinyASR bench"]
fn tinyasr_desk_transcripts_from_clips() {
    let bytes =
        std::fs::read(std::env::var_os("MIKA_TEST_DESK_JSON").expect("test transcripts")).unwrap();
    let data: Vec<serde_json::Value> = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(data.len(), 36);
    for style in ["s1-n0", "s0.92-n0", "s1.12-n0", "s1-n20"] {
        for i in 1..=9 {
            let item = data
                .iter()
                .find(|row| row["name"] == format!("{style}-{i}"))
                .expect("missing fixture");
            assert_eq!(item["code"], 0);
            check(i, item["text"].as_str().unwrap());
        }
    }
}
