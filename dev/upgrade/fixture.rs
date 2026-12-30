//! Compile as an example of the unmodified mika-core at 47a4b7b.
//! No profile lookup, keyring, network, microphone, scheduler or skill runs.
use base64::{engine::general_purpose::STANDARD, Engine};
use flate2::{write::GzEncoder, Compression};
use mika_core::{
    backup::{export, ExportInfo, Stores},
    commands::CommandStore,
    config::{Config, CustomPersona, Persona},
    llm::ChatMessage,
    policy::{RuleDecision, RuleStore},
    schedule::{ReminderKind, ReminderStore, Repeat},
    secrets::MemorySecretStore,
    skills::{NewSkill, SkillParam, SkillStep, SkillStore},
    storage::Db,
    tools::RiskLevel,
    triggers::{NewTrigger, TriggerAction, TriggerEvent, TriggerStore},
};
use serde_json::json;
use std::{fs, io::Write, sync::Arc};

const STAMP: &str = "2026-11-01T10:00:00+03:00";
const VERSION: &str = env!("CARGO_PKG_VERSION");

fn synthetic_settings() -> Config {
    let mut c = Config::default();
    c.assistant.onboarded = true;
    c.assistant.persona = Persona::Custom;
    c.assistant.active_custom = Some("Читатель".into());
    c.assistant.custom_personas = vec![
        CustomPersona {
            name: "Читатель".into(),
            prompt: "Кратко перескажи текст.".into(),
        },
        CustomPersona {
            name: "Математик".into(),
            prompt: "Покажи все вычисления.".into(),
        },
    ];
    c.voice.rate = 1.25;
    c.voice.voice = "Учебный голос".into();
    c.voice.wake_enabled = true;
    c.privacy.microphone_enabled = true;
    c.privacy.screen_enabled = true;
    c.tracking.clipboard = true;
    c.tracking.app_time = true;
    c.history.keep_days = 7;
    c.tools.web_enabled = true;
    c.events.enabled = true;
    c.calendar.enabled = true;
    c.briefing.enabled = true;
    c.briefing.evening_enabled = true;
    c.telegram.enabled = true;
    c.dictation.enabled = true;
    c.ui.accent = "#7865ab".into();
    c
}

fn seed(db: &Arc<Db>) {
    for (id, title, query, answer) in [
        ("main", "Утренний план", "Сколько времени?", "Десять утра."),
        ("archive-1", "Задача", "Сколько будет 6 × 7?", "42"),
    ] {
        db.append_message(id, &ChatMessage::user(query)).unwrap();
        db.append_message(id, &ChatMessage::assistant(answer))
            .unwrap();
        assert!(db.rename_conversation(id, title).unwrap());
    }
    assert!(db.pin_conversation("main", true).unwrap());
    CommandStore::new(db.clone())
        .save(
            "Итоги дня",
            "Покажи только завершённые дела в исходном порядке.",
        )
        .unwrap();
    let skills = SkillStore::new(db.clone());
    let clock = SkillStep {
        tool: "get_time".into(),
        args: json!({}),
    };
    skills
        .save(NewSkill {
            name: "Сверить время".into(),
            description: "Показать дату и время".into(),
            params: vec![],
            steps: vec![clock.clone()],
        })
        .unwrap();
    skills
        .save(NewSkill {
            name: "План поездки".into(),
            description: "Сначала время, затем погода".into(),
            params: vec![SkillParam {
                name: "city".into(),
                about: "Город".into(),
            }],
            steps: vec![
                clock,
                SkillStep {
                    tool: "get_weather".into(),
                    args: json!({"city":"{{city}}"}),
                },
            ],
        })
        .unwrap();
    let rules = RuleStore::new(db.clone());
    rules
        .add(
            "open_app",
            "notepad",
            RuleDecision::Allow,
            RiskLevel::Medium,
        )
        .unwrap();
    rules
        .add("open_app", "example", RuleDecision::Deny, RiskLevel::Medium)
        .unwrap();
    let reminders = ReminderStore::new(db.clone());
    reminders
        .add(
            1_900_000_000,
            "Учебное напоминание",
            ReminderKind::Remind,
            Repeat::None,
        )
        .unwrap();
    reminders
        .add(
            1_900_000_010,
            "Собери учебную сводку",
            ReminderKind::Task,
            Repeat::Daily,
        )
        .unwrap();
    let trigger = TriggerStore::new(db.clone())
        .save(NewTrigger {
            name: "Только учебный пример".into(),
            event: TriggerEvent::SessionLocked,
            filter: String::new(),
            idle_min: 0,
            action: TriggerAction::Instruction("Напомни о перерыве".into()),
            cooldown_s: 300,
            max_per_day: 2,
            pin: String::new(),
        })
        .unwrap();
    assert!(trigger.enabled);
    // The release's public writers stamp the clock. Freeze only timestamps.
    db.with(|c| {
        for table in [
            "conversations",
            "messages",
            "rules",
            "reminders",
            "triggers",
        ] {
            c.execute(&format!("UPDATE {table} SET created_at=?1"), [STAMP])?;
        }
        c.execute(
            "UPDATE conversations SET updated_at=?1, opened_at=?1",
            [STAMP],
        )?;
        let schema: u32 = c.pragma_query_value(None, "user_version", |row| row.get(0))?;
        assert_eq!(schema, 9);
        Ok(())
    })
    .unwrap();
}

/// The same old reader must be able to reopen the exact bytes kept for
/// rollback. Use another copy so the bundled image never includes its WAL.
fn reopen_release(path: &std::path::Path, bytes: &[u8]) {
    fs::write(path, bytes).unwrap();
    let db = Arc::new(Db::open(path).unwrap());
    assert_eq!(db.list_conversations().unwrap().len(), 2);
    for id in ["main", "archive-1"] {
        assert_eq!(db.load_messages(id).unwrap().len(), 2);
    }
    let skills = SkillStore::new(db.clone());
    assert_eq!(skills.list().unwrap().len(), 2);
    assert_eq!(
        skills.find("План поездки").unwrap().steps[1].args["city"],
        "{{city}}"
    );
    assert_eq!(ReminderStore::new(db.clone()).list().unwrap().len(), 2);
    assert_eq!(TriggerStore::new(db.clone()).enabled().unwrap().len(), 1);
    db.with(|c| {
        let schema: u32 = c.pragma_query_value(None, "user_version", |row| row.get(0))?;
        let allows: u32 = c.query_row(
            "SELECT count(*) FROM rules WHERE decision='allow'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!((schema, allows), (9, 1));
        Ok(())
    })
    .unwrap();
}

fn main() {
    assert_eq!(VERSION, "0.6.3");
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("mika.db");
    let db = Arc::new(Db::open(&file).unwrap());
    seed(&db);
    let path = tmp.path().join("config.toml");
    synthetic_settings().save(&path).unwrap();
    let config = Config::load(&path).unwrap();
    let mut backup = Vec::new();
    let report = export(
        &Stores {
            config: &config,
            db: &db,
            secrets: &MemorySecretStore::default(),
        },
        &ExportInfo {
            app_version: VERSION,
            created_at: STAMP,
            device: "SYNTHETIC",
        },
        None,
        &mut backup,
    )
    .unwrap();
    assert_eq!(report.secrets, 0);
    drop(db);
    assert!(!tmp.path().join("mika.db-wal").exists());
    let bytes = fs::read(&file).unwrap();
    reopen_release(&tmp.path().join("rollback.db"), &bytes);
    let mut encoder = GzEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(&bytes).unwrap();
    let data = json!({
        "commit": "47a4b7b9a0c6517aa40d54897452910c4c7f0f2b",
        "version": VERSION,
        "config_toml": fs::read_to_string(path).unwrap(),
        "sqlite_gzip": STANDARD.encode(encoder.finish().unwrap()),
        "backup": STANDARD.encode(backup)
    });
    let mut output = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open("mika-0.6.3.fixture.json")
        .unwrap();
    writeln!(output, "{}", serde_json::to_string_pretty(&data).unwrap()).unwrap();
}
