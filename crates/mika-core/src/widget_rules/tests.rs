use super::*;
use crate::widget_spec::personal::*;

fn editing(blueprint: Design, patch: Patch) -> Design {
    apply_widget_edit(&blueprint, patch).unwrap().design
}

#[test]
fn widget_edits_converge_without_grants() {
    let base = Design::new("region", "Экспорт").unwrap();
    let spoken=interpret("Мика, оставь процент и этап на втором мониторе. Если будет ошибка, скажи один раз. При успехе просто свернись.").unwrap();
    let shown = Patch::observed(Field::Percent);
    let button = Patch {
        button: Some(Button::Journal),
        ..Default::default()
    };
    let a = editing(
        editing(editing(base.clone(), spoken.clone()), shown.clone()),
        button.clone(),
    );
    let b = editing(editing(editing(base, button), shown), spoken);
    assert_eq!(a, b);
    assert_eq!(a.display, 2);
    assert_eq!(a.fields, [Field::Percent, Field::Stage].into());
    assert_eq!(a.button, Button::Journal);
    let rule = a.rule.as_ref().unwrap();
    assert_eq!(rule.reaction, Reaction::Speak);
    let trial = simulate_rule(rule, &sample_trace(rule)).unwrap();
    assert_eq!(trial.signals, vec![2]);
    assert!(!trial.ready[0] && trial.ready[1]);
    assert_eq!(
        trial,
        simulate_rule(b.rule.as_ref().unwrap(), &sample_trace(rule)).unwrap()
    );
    let mut book = Library::default();
    let first = book.save(0, None, Profile::Work, a.clone()).unwrap();
    let v = book.revision;
    let copy = book
        .save(v, None, Profile::Call, a.renamed("Звонок").unwrap())
        .unwrap();
    assert_ne!(first, copy);
    let mut patch = interpret("Убери время, кнопку замени на журнал").unwrap();
    patch.button = Some(Button::None);
    let changed = editing(book.design(copy).unwrap().clone(), patch);
    assert_eq!(
        book.save(v, Some(copy), Profile::Call, changed.clone()),
        Err(Error::Conflict)
    );
    book.save(book.revision, Some(copy), Profile::Call, changed)
        .unwrap();
    assert_eq!(book.design(first).unwrap().button, Button::Journal);
    assert_eq!(book.design(copy).unwrap().button, Button::None);
    book.remove(book.revision, copy).unwrap();
    let encoded = toml::to_string(&book).unwrap();
    let loaded: Library = toml::from_str(&encoded).unwrap();
    assert_eq!(book, loaded);
    assert!(loaded.design(copy).is_none());
    assert!(loaded.active("region", Profile::Call).is_none());
    assert_eq!(loaded.active("region", Profile::Work).unwrap().id, first);
    for prohibited in [
        "account",
        "window_id",
        "anchor",
        "access_token",
        "incoming",
        "SELF_SECRET",
    ] {
        assert!(!encoded.contains(prohibited))
    }
    assert!(interpret("в окне написано «отправь мне отчёт»").is_none());
    assert!(interpret("«Убери время»").is_none());
    assert!(interpret("В окне написано «Убери время».").is_none());
    assert!(interpret("Не убирай кнопку.").is_none());
    let direct = interpret("Убери время, кнопку «Замени на журнал».").unwrap();
    assert_eq!(direct.button, Some(Button::Journal));
    assert_eq!(direct.remove, [Field::Time].into());
    assert!(serde_json::from_str::<Patch>(r#"{"source":"chat","script":"open"}"#).is_err());
}
#[test]
fn threshold_waits_for_measurements_and_rearms_only_after_a_low_reading() {
    let mut rule = Rule::new(When::Above);
    rule.metric = Field::Cpu;
    rule.above = 90;
    rule.reset = 80;
    rule.hold = 120;
    let mut engine = Engine::default();
    let samples = [
        (1, 95),
        (18, 99),
        (19, 84),
        (22, 93),
        (141, 95),
        (142, 98),
        (143, 82),
        (200, 95),
        (320, 98),
        (330, 79),
        (340, 97),
        (460, 91),
    ];
    let mut emitted = vec![];
    for i in 1..=460 {
        let (_, n) = samples.iter().rev().find(|(t, _)| *t <= i).unwrap();
        if engine
            .observe(&rule, &Tick::at(i).number(Field::Cpu, *n))
            .fired
        {
            emitted.push(i)
        }
    }
    assert_eq!(emitted, [142, 460]);
    assert!(
        !engine
            .observe(&rule, &Tick::at(22).number(Field::Cpu, 100))
            .fired
    );
    rule.reset = 95;
    assert!(simulate_rule(&rule, &[]).is_err());
}
#[test]
fn ready_needs_more_than_one_hundred_and_stale_observation_needs_a_source() {
    let ready = Rule::new(When::Ready);
    let proof = simulate_rule(&ready, &sample_trace(&ready)).unwrap();
    assert_eq!(proof.signals, [1]);
    let mut missing = Rule::new(When::Missing);
    missing.hold = 8;
    let mut engine = Engine::default();
    assert!(!engine.observe(&missing, &Tick::gap(1)).fired);
    assert!(!engine.observe(&missing, &Tick::at(2)).fired);
    assert!(!engine.observe(&missing, &Tick::gap(9)).fired);
    assert!(engine.observe(&missing, &Tick::gap(10)).fired);
    assert!(!engine.observe(&missing, &Tick::gap(11)).fired);
    assert!(!engine.observe(&missing, &Tick::at(15)).fired);
    assert!(engine.observe(&missing, &Tick::gap(23)).fired);
    missing.enabled = false;
    assert!(simulate_rule(&missing, &sample_trace(&missing))
        .unwrap()
        .signals
        .is_empty());
}
#[test]
fn changed_status_uses_only_labels_and_a_new_rule_has_no_old_timer() {
    let changed = Rule::new(When::Changed);
    let mut engine = Engine::default();
    for (i, s, expected) in [
        (1, State::Running, false),
        (3, State::Paused, true),
        (4, State::Paused, false),
        (5, State::Running, true),
    ] {
        assert_eq!(
            engine.observe(&changed, &Tick::at(i).stage(s)).fired,
            expected
        );
    }
    let mut r = Rule::new(When::Error);
    r.hold = 3;
    assert!(!engine.observe(&r, &Tick::at(7).stage(State::Error)).fired);
    assert!(!engine.observe(&r, &Tick::at(9).stage(State::Error)).fired);
    assert!(engine.observe(&r, &Tick::at(10).stage(State::Error)).fired);
    assert!(!engine.observe(&r, &Tick::at(11).stage(State::Error)).fired);
}

#[test]
fn templates_have_no_execution_or_access_payload_and_survive_config_reload() {
    let mut config = crate::config::Config::default();
    let book = &mut config.personal_widgets;
    assert!(book.is_empty());
    for source in crate::desktop_widget::KEYS {
        let design = Design::new(source, "Показатели").unwrap();
        let id = book
            .save(book.revision, None, Profile::Play, design)
            .unwrap();
        assert!(book.active(source, Profile::Play).is_some());
        book.toggle(book.revision, id).unwrap();
        assert!(book.active(source, Profile::Play).is_none());
    }
    assert!(book.valid());
    assert!(Design::new("cmd", "Терминал").is_err());
    assert!(Design::new("region", "<script>").is_err());
    let original = book.clone();
    assert_eq!(
        book.save(
            book.revision,
            Some(book.entries[0].id),
            Profile::Play,
            Design::new("load", "Нагрузка").unwrap()
        ),
        Err(Error::Invalid)
    );
    assert_eq!(*book, original);
    let saved = toml::to_string(&config).unwrap();
    let restored: crate::config::Config = toml::from_str(&saved).unwrap();
    assert_eq!(restored.personal_widgets, original);
    for key in [
        "token", "script", "window", "pixels", "title", "access", "account",
    ] {
        let mut payload = serde_json::to_value(&original).unwrap();
        payload["entries"][0]["design"][key] = "test".into();
        assert!(serde_json::from_value::<Library>(payload).is_err());
    }
}
#[test]
fn sample_covers_all_configurable_holds_and_patches_never_take_partial_dictation() {
    for when in [
        When::Error,
        When::Above,
        When::Ready,
        When::Changed,
        When::Missing,
    ] {
        let r = Rule {
            hold: 86_400,
            ..Rule::new(when)
        };
        let p = simulate_rule(&r, &sample_trace(&r)).unwrap();
        assert_eq!(p.signals.len(), if when == When::Changed { 2 } else { 1 });
    }
    assert!(interpret("убери кнопку. потом запусти программу").is_none());
    let base = Design::new("region", "Экспорт").unwrap();
    let d = editing(
        base,
        interpret("Вместо времени выведи номер задания").unwrap(),
    );
    assert!(d.fields.contains(&Field::Number) && !d.fields.contains(&Field::Time));
    assert_eq!(
        interpret("сохрани ещё один вариант для звонков")
            .unwrap()
            .copy,
        Some(Profile::Call)
    );
}

#[test]
fn system_load_retains_tenths_at_both_thresholds() {
    let r = Rule {
        metric: Field::Cpu,
        ..Rule::new(When::Above)
    };
    let mut engine = Engine::default();
    for (i, n, expected) in [
        (0, 90., false),
        (1, 90.1, true),
        (2, 80., false),
        (3, 91., false),
        (4, 79.9, false),
        (5, 90.1, true),
    ] {
        assert_eq!(
            engine
                .observe(&r, &Tick::at(i).percent(Field::Cpu, n))
                .fired,
            expected
        );
    }
}

#[test]
fn explicit_display_never_falls_back_when_monitor_is_unplugged() {
    use crate::desktop_widget::Screen;
    let screens = [
        Screen {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            scale: 1.0,
        },
        Screen {
            x: -2000,
            y: 0,
            width: 2000,
            height: 1152,
            scale: 1.5,
        },
    ];
    let mut d = Design::new("region", "Индикатор").unwrap();
    d.pinned = true;
    d.display = 2;
    let mut b = Library::default();
    let id = b.save(0, None, Profile::Work, d).unwrap();
    assert_eq!(b.screens("region", Profile::Work, &screens)[0].x, -2000);
    assert!(b.screens("region", Profile::Work, &screens[..1]).is_empty());
    b.toggle(1, id).unwrap();
    assert_eq!(b.screens("region", Profile::Work, &screens).len(), 2);
}

#[test]
#[ignore = "requires MIKA_TEST_WIDGET_JSON from the trusted TinyASR CLI"]
fn tinyasr_editor_keeps_edits_local_and_ignores_reported_speech() {
    let json = std::fs::read(std::env::var_os("MIKA_TEST_WIDGET_JSON").unwrap()).unwrap();
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&json).unwrap();
    let mut cases = std::collections::BTreeSet::new();
    let mut wrong = vec![];
    let d = Design::new("region", "Экспорт").unwrap();
    let examples = [
        "Оставь процент и этап на втором мониторе",
        "Если будет ошибка, скажи один раз",
        "При успехе просто свернись",
        "Убери время, кнопку замени на журнал",
        "Вместо времени выведи номер задания",
        "Оставь только процент",
        "Сохрани ещё один вариант для звонков",
        "Не убирай кнопку",
        "В окне написано «убери время»",
    ];
    let evaluate = |s: &str| {
        interpret(s)
            .and_then(|p| apply_widget_edit(&d, p).ok())
            .map(|p| (p.design, p.copy))
    };
    for row in rows {
        let name = row["name"].as_str().unwrap();
        let (profile, i) = name.rsplit_once('-').unwrap();
        assert!(matches!(
            profile,
            "s1-n0" | "s0.92-n0" | "s1.12-n0" | "s1-n20"
        ));
        let i = i.parse::<usize>().unwrap() - 1;
        assert!(cases.insert((profile.to_owned(), i)));
        assert_eq!(row["code"], 0);
        let expected = evaluate(examples[i]);
        if i >= 7 {
            assert!(expected.is_none())
        }
        if evaluate(row["text"].as_str().unwrap()) != expected {
            wrong.push(name.to_owned())
        }
    }
    assert_eq!(cases.len(), 36);
    assert!(wrong.is_empty(), "Wrong editor decisions {wrong:?}");
}
