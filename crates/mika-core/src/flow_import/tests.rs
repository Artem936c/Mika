use super::*;
use crate::{
    commands::CommandStore,
    skills::{NewSkill, SkillParam, SkillStep, SkillStore},
};
use serde_json::json;
use std::sync::Arc;

fn available() -> BTreeSet<String> {
    ["volume", "open_app", "get_time"]
        .into_iter()
        .map(str::to_owned)
        .collect()
}

fn demo(db: &Arc<Db>) -> SkillBook {
    let command = CommandStore::new(db.clone());
    command
        .save(
            "Подготовь отчёт",
            "Только инструкция. Личное сообщение SECRET_PROMPT",
        )
        .unwrap();
    command.save("Встреча", "Открой запись").unwrap();
    let skills = SkillStore::new(db.clone());
    skills
        .save(NewSkill {
            name: "Рабочее место".into(),
            description: "Личное описание".into(),
            params: vec![SkillParam {
                name: "app".into(),
                about: "выбранная программа".into(),
            }],
            steps: vec![
                SkillStep {
                    tool: "open_app".into(),
                    args: json!({"name":"{{app}}", "token": "SECRET_ARG"}),
                },
                SkillStep {
                    tool: "volume".into(),
                    args: json!({"level": 30}),
                },
            ],
        })
        .unwrap();
    skills
        .save(NewSkill {
            name: "Старый модуль".into(),
            description: String::new(),
            params: vec![],
            steps: vec![SkillStep {
                tool: "missing_tool".into(),
                args: json!({"raw":"SECRET_PLUGIN"}),
            }],
        })
        .unwrap();
    // Simulate a pre-existing collision from a legacy restore.
    db.with(|c| {
        c.execute(
            "INSERT INTO skills(name,key,description,params,steps) VALUES(
        'Встреча!', 'встреча', '', '[]','[{\"tool\":\"get_time\",\"args\":{}}]')",
            [],
        )
    })
    .unwrap();
    let book = SkillBook::default();
    for (ok, failed) in [(true, false), (true, true), (false, false), (true, false)] {
        book.begin_turn();
        book.record(
            "open_app",
            &json!({"text":"SECRET_CHAT","approval":"one-time-permission"}),
            false,
        );
        if failed {
            book.note_failure();
        }
        book.record("volume", &json!({"v":"SECRET_TOKEN"}), false);
        book.end_turn(ok);
    }
    book
}

fn count(db: &Db) -> i64 {
    db.with(|c| c.query_row("SELECT count(*) FROM flow_imports", [], |r| r.get(0)))
        .unwrap()
}

fn clean(db: &Db) -> bool {
    db.with(|c| {
        c.query_row(
            "SELECT NOT EXISTS (SELECT 1 FROM sqlite_master WHERE name='flow_imports')",
            [],
            |r| r.get(0),
        )
    })
    .unwrap()
}

fn assert_private(s: &str) {
    for forbidden in [
        "SECRET_",
        "only-in-chat",
        "one-time-permission",
        "Личное описание",
        "{{app}}",
        "\"level\"",
        "approval",
        "messenger_send",
        "access_token",
    ] {
        assert!(!s.contains(forbidden), "{forbidden}");
    }
}

#[test]
fn flow_import_is_repeatable_and_private() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.sqlite");
    let db = Arc::new(Db::open(&path).unwrap());
    let book = demo(&db);
    let originals = || {
        (
            CommandStore::new(db.clone()).list().unwrap(),
            SkillStore::new(db.clone()).list().unwrap(),
        )
    };
    let before = originals();
    let reads = || db.with(|c| Ok(c.total_changes())).unwrap();
    let old = reads();
    let rows = inspect_legacy(&db, &book, &available()).unwrap();
    assert_eq!(old, reads());
    assert!(clean(&db));
    assert_eq!(
        rows.iter()
            .filter(|r| r.state == ImportState::Conflict)
            .count(),
        2
    );
    assert_eq!(
        rows.iter()
            .filter(|r| r.state == ImportState::Unavailable)
            .count(),
        1
    );
    let histories: Vec<_> = rows
        .iter()
        .filter(|r| r.kind == SourceKind::History)
        .collect();
    assert_eq!(
        histories.len(),
        2,
        "aborted or partially failed attempts must not enter the picker"
    );
    assert_ne!(histories[0].version_key, histories[1].version_key);
    let cmd = rows.iter().find(|r| r.name == "Подготовь отчёт").unwrap();
    assert_eq!(cmd.kind, SourceKind::Instruction);
    assert!(cmd.steps.is_empty());
    let skill = rows.iter().find(|r| r.name == "Рабочее место").unwrap();
    assert_eq!(skill.parameter_count, 1);
    assert_eq!(skill.steps[0].parameters, vec![1]);
    assert_eq!(skill.steps[0].tool.as_deref(), Some("open_app"));
    assert_eq!(skill.steps[1].tool.as_deref(), Some("volume"));
    assert_private(&serde_json::to_string(&rows).unwrap());
    let picks = vec![
        cmd.version_key.clone(),
        skill.version_key.clone(),
        histories[1].version_key.clone(),
    ];
    assert!(import_selected(&db, &book, &available(), &["fake".into()]).is_err());
    assert!(clean(&db));
    assert_eq!(
        import_selected(&db, &book, &available(), &picks).unwrap(),
        3
    );
    assert_eq!(
        import_selected(&db, &book, &available(), &picks).unwrap(),
        0
    );
    assert_eq!(count(&db), 3);
    assert_eq!(before, originals());
    let raw = db
        .with(|c| {
            c.query_row("SELECT group_concat(snapshot) FROM flow_imports", [], |r| {
                r.get::<_, String>(0)
            })
        })
        .unwrap();
    assert_private(&raw);
    assert!(raw.contains("open_app"));
    let linked = inspect_legacy(&db, &book, &available()).unwrap();
    assert_eq!(
        linked
            .iter()
            .filter(|r| r.state == ImportState::Linked)
            .count(),
        3
    );
    assert!(linked
        .iter()
        .any(|r| r.state == ImportState::Ready && r.version_key == histories[0].version_key));
    drop(db);
    let reopened = Db::open(&path).unwrap();
    let after = inspect_legacy(&reopened, &SkillBook::default(), &available()).unwrap();
    assert_eq!(
        after
            .iter()
            .filter(|r| r.state == ImportState::Linked)
            .count(),
        3
    );
    assert_private(&serde_json::to_string(&after).unwrap());
}

#[test]
fn changing_an_instruction_or_a_tool_invalidates_the_whole_selection() {
    let db = Arc::new(Db::open_in_memory().unwrap());
    let book = demo(&db);
    let preview = inspect_legacy(&db, &book, &available()).unwrap();
    let keys: Vec<_> = preview
        .iter()
        .filter(|p| p.state == ImportState::Ready)
        .map(|p| p.version_key.clone())
        .collect();
    assert!(import_selected(&db, &book, &BTreeSet::new(), &keys).is_err());
    assert!(clean(&db));
    let cmd = CommandStore::new(db.clone());
    cmd.save("Подготовь отчёт", "Вторая инструкция").unwrap();
    assert!(import_selected(&db, &book, &available(), &keys).is_err());
    assert!(clean(&db));
    let current = || {
        inspect_legacy(&db, &book, &available())
            .unwrap()
            .into_iter()
            .find(|p| {
                p.kind == SourceKind::Instruction
                    && p.name == "Подготовь отчёт"
                    && p.state != ImportState::Previous
            })
            .unwrap()
    };
    let second = current();
    assert_eq!(
        import_selected(&db, &book, &available(), &[second.version_key]).unwrap(),
        1
    );
    cmd.save("Подготовь отчёт", "Третья инструкция").unwrap();
    let third = current();
    assert_eq!(third.revision, 2);
    assert_eq!(third.state, ImportState::Changed);
    assert_eq!(
        import_selected(&db, &book, &available(), &[third.version_key]).unwrap(),
        1
    );
    assert_eq!(count(&db), 2);
    assert!(cmd.delete("Подготовь отчёт").unwrap());
    assert!(inspect_legacy(&db, &book, &available())
        .unwrap()
        .iter()
        .filter(|p| p.name == "Подготовь отчёт")
        .all(|p| p.state == ImportState::Detached));
}

#[test]
fn failed_second_write_rolls_back_earlier_rows_and_preserves_originals() {
    let db = Arc::new(Db::open_in_memory().unwrap());
    let book = demo(&db);
    let keys: Vec<_> = inspect_legacy(&db, &book, &available())
        .unwrap()
        .into_iter()
        .filter(|p| p.state == ImportState::Ready)
        .map(|p| p.version_key)
        .collect();
    db.with(make_tables).unwrap();
    db.with(|c|c.execute_batch("CREATE TRIGGER interrupt_import BEFORE INSERT ON flow_imports
        WHEN (SELECT count(*) FROM flow_imports) = 1 BEGIN SELECT RAISE(ABORT,'simulated interruption'); END;")).unwrap();
    assert!(import_selected(&db, &book, &available(), &keys).is_err());
    assert_eq!(count(&db), 0);
    assert_eq!(CommandStore::new(db.clone()).list().unwrap().len(), 2);
    assert_eq!(SkillStore::new(db.clone()).list().unwrap().len(), 3);
    db.with(|c| c.execute_batch("DROP TRIGGER interrupt_import"))
        .unwrap();
    assert_eq!(
        import_selected(&db, &book, &available(), &keys).unwrap(),
        keys.len()
    );
}

#[test]
fn unlinking_a_version_never_deletes_the_instruction_or_a_second_source() {
    let db = Arc::new(Db::open_in_memory().unwrap());
    let book = demo(&db);
    let keys: Vec<_> = inspect_legacy(&db, &book, &available())
        .unwrap()
        .into_iter()
        .filter(|p| p.state == ImportState::Ready && p.kind != SourceKind::History)
        .map(|p| p.version_key)
        .collect();
    assert_eq!(keys.len(), 2);
    assert!(!unlink_source(&db, &keys[0]).unwrap());
    assert!(clean(&db));
    assert_eq!(import_selected(&db, &book, &available(), &keys).unwrap(), 2);
    assert!(unlink_source(&db, &keys[0]).unwrap());
    assert!(!unlink_source(&db, &keys[0]).unwrap());
    assert_eq!(count(&db), 1);
    assert!(CommandStore::new(db.clone())
        .find("Подготовь отчёт")
        .is_some());
    assert!(SkillStore::new(db.clone()).find("Рабочее место").is_some());
    let list = inspect_legacy(&db, &book, &available()).unwrap();
    assert!(list
        .iter()
        .any(|p| p.version_key == keys[0] && p.state == ImportState::Ready));
    assert!(list
        .iter()
        .any(|p| p.version_key == keys[1] && p.state == ImportState::Linked));
}

#[test]
fn malformed_rows_stay_untouched_and_do_not_expose_the_input() {
    let db = Arc::new(Db::open_in_memory().unwrap());
    let book = demo(&db);
    db.with(|c| {
        c.execute(
            "UPDATE skills SET steps='SECRET_ARG broken json' WHERE name='Старый модуль'",
            [],
        )
    })
    .unwrap();
    let preview = inspect_legacy(&db, &book, &available()).unwrap();
    let broken = preview.iter().find(|p| p.name == "Старый модуль").unwrap();
    assert_eq!(broken.state, ImportState::Invalid);
    assert!(broken.steps.is_empty());
    assert_private(&serde_json::to_string(&preview).unwrap());
    let good = preview.iter().find(|p| p.name == "Рабочее место").unwrap();
    assert!(import_selected(
        &db,
        &book,
        &available(),
        &[good.version_key.clone(), broken.version_key.clone()]
    )
    .is_err());
    assert!(clean(&db));
    assert_eq!(
        import_selected(
            &db,
            &book,
            &available(),
            std::slice::from_ref(&good.version_key)
        )
        .unwrap(),
        1
    );
    let kept = db
        .with(|c| {
            c.query_row(
                "SELECT steps FROM skills WHERE name='Старый модуль'",
                [],
                |r| r.get::<_, String>(0),
            )
        })
        .unwrap();
    assert_eq!(kept, "SECRET_ARG broken json");
}

#[test]
fn truncated_or_nested_run_cannot_be_offered_as_a_complete_recording() {
    let db = Db::open_in_memory().unwrap();
    let book = SkillBook::default();
    for n in 0..3 {
        book.begin_turn();
        book.record("open_app", &json!({"text":"SECRET_CHAT"}), false);
        if n == 0 {
            book.record("skill_run", &json!({"name":"SECRET_COMMAND"}), false);
        } else if n == 1 {
            for _ in 0..50 {
                book.record("get_time", &json!({}), true);
            }
        } else {
            book.record("mcp_LOCAL_SECRET_TOOL", &json!({}), false);
        }
        book.end_turn(true);
    }
    assert!(inspect_legacy(&db, &book, &available()).unwrap().is_empty());
    book.begin_turn();
    book.record("volume", &json!({}), false);
    book.end_turn(true);
    assert_eq!(inspect_legacy(&db, &book, &available()).unwrap().len(), 1);
    book.clear_recordings();
    assert!(inspect_legacy(&db, &book, &available()).unwrap().is_empty());
}

#[test]
fn a_link_can_still_be_removed_after_a_name_conflict_or_a_disabled_tool() {
    let db = Arc::new(Db::open_in_memory().unwrap());
    let book = demo(&db);
    let items = inspect_legacy(&db, &book, &available()).unwrap();
    let skill = items
        .iter()
        .find(|item| item.name == "Рабочее место")
        .unwrap();
    let key = skill.version_key.clone();
    let inputs = std::slice::from_ref(&key);
    assert_eq!(
        import_selected(&db, &book, &available(), inputs).unwrap(),
        1
    );
    let check = |available: &BTreeSet<String>, expected| {
        let snapshot = inspect_legacy(&db, &book, available).unwrap();
        let current = snapshot.iter().find(|r| r.version_key == key).unwrap();
        assert_eq!(current.state, expected);
        let public = serde_json::to_value(current).unwrap();
        assert_eq!(public["linked"], true);
        assert_private(&public.to_string());
    };
    check(&BTreeSet::new(), ImportState::Unavailable);
    // A restored 0.6 database can contain a collision that the current editor rejects.
    db.with(|c|c.execute("INSERT INTO commands (name,key,prompt) VALUES ('Рабочее место!', 'рабочее место', 'Локальная инструкция')",[])).unwrap();
    check(&available(), ImportState::Conflict);
    assert!(unlink_source(&db, &key).unwrap());
    assert_eq!(count(&db), 0);
    let items = inspect_legacy(&db, &book, &available()).unwrap();
    let original = items.iter().find(|r| r.version_key == key).unwrap();
    assert_ne!(serde_json::to_value(original).unwrap()["linked"], true);
    assert_eq!(original.state, ImportState::Conflict);
}
