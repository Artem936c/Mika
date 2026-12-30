use super::*;

#[test]
fn call_preserves_the_previous_profile_and_never_grants_microphone_permissions() {
    let mut config = crate::config::Config::default();
    config.privacy.microphone_enabled = false;
    config.voice.wake_enabled = true;
    config.voice.speak_replies = true;
    config.places.primary = Mode::Play;
    config.places.play = Tuning {
        volume: Some(35),
        tips: true,
        initiative: Initiative::Important,
    };
    let normal = config.places.active(false);
    assert_eq!(normal.volume, Some(35));
    config.voice.on_call = true;
    assert_eq!(config.places.active(config.voice.on_call), Tuning::silent());
    assert!(!config.auto_listen());
    assert!(!config.privacy.microphone_enabled);
    config.privacy.microphone_enabled = true;
    assert!(!config.auto_listen());
    let saved = toml::to_string(&config).unwrap();
    let mut restored: crate::config::Config = toml::from_str(&saved).unwrap();
    assert!(!restored.auto_listen());
    restored.voice.on_call = false;
    assert!(restored.auto_listen());
    assert_eq!(restored.places.active(false), normal);
    assert_eq!(restored.places.primary, Mode::Play);
    assert!(restored.voice.speak_replies);
}

#[test]
fn profiles_parse_only_a_local_direct_request() {
    use crate::coaching::{parse, Intent};
    for (phrase, intent) in [
        ("Мика, я работаю", Intent::Profile(Mode::Work)),
        ("Я играю", Intent::Profile(Mode::Play)),
        ("Начни рабочий день", Intent::Workday),
        ("Начни. Рабочий день.", Intent::Workday),
        ("Сделай тише на время звонка", Intent::Player),
        ("Почему сейчас всё тормозит?", Intent::Load),
        ("Приглуши музыку на время звонка", Intent::Player),
        ("Я на звонке", Intent::Quiet(true)),
        ("Звонок окончен", Intent::Quiet(false)),
    ] {
        assert_eq!(parse(phrase, &["Мика"], false), Some(intent));
    }
    for other in [
        "он говорит я играю",
        "я играю?",
        "начни рабочий день и удали файлы",
        "объясни рабочее место",
    ] {
        assert_eq!(parse(other, &[], false), None);
    }
}

#[test]
fn taking_a_call_allows_only_explicit_single_local_capture() {
    let mut c = crate::config::Config::default();
    c.voice.on_call = true;
    for permission in [true, false] {
        c.privacy.microphone_enabled = permission;
        for manual in [true, false] {
            for local in [true, false] {
                assert_eq!(
                    c.can_listen_to_command(manual, local),
                    permission && manual && local
                );
            }
        }
    }
    c.voice.on_call = false;
    assert!(!c.can_listen_to_command(true, true));
    c.privacy.microphone_enabled = true;
    assert!(c.can_listen_to_command(false, false));
}
