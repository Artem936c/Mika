use crate::{
    backup::{self, Category, ExportInfo, Limits, Stores},
    config::Config,
    secrets::MemorySecretStore,
    storage::Db,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use flate2::read::GzDecoder;
use serde::Deserialize;
use std::{fs, io::Read};

const RELEASE: &[u8] = include_bytes!("../../../../dev/upgrade/mika-0.6.3.fixture.json");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fixture {
    version: String,
    commit: String,
    config_toml: String,
    sqlite_gzip: String,
    backup: String,
}

impl Fixture {
    fn release() -> Self {
        let source: Self = serde_json::from_slice(RELEASE).unwrap();
        assert_eq!(source.version, "0.6.3");
        assert_eq!(source.commit, "47a4b7b9a0c6517aa40d54897452910c4c7f0f2b");
        source
    }

    fn database(&self) -> Vec<u8> {
        let packed = STANDARD.decode(&self.sqlite_gzip).unwrap();
        let mut data = Vec::new();
        GzDecoder::new(packed.as_slice())
            .take(1 << 20)
            .read_to_end(&mut data)
            .unwrap();
        data
    }

    fn archive(&self) -> Vec<u8> {
        STANDARD.decode(&self.backup).unwrap()
    }
}

fn export(from: &Stores<'_>, version: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let report = backup::export(
        from,
        &ExportInfo {
            app_version: version,
            created_at: "2026-12-20T00:00:00Z",
            device: "TEST",
        },
        None,
        &mut out,
    )
    .unwrap();
    assert_eq!(report.secrets, 0);
    out
}

fn preview(mut bytes: &[u8], to: &Stores<'_>) -> backup::Preview {
    let header = backup::read_header(&mut bytes).unwrap();
    let access = backup::unlock(&header, None).unwrap();
    backup::preview(&mut bytes, &header, &access, to, &Limits::default()).unwrap()
}

fn restore(
    mut bytes: &[u8],
    to: &Stores<'_>,
    selected: &[Category],
) -> Result<backup::RestoreReport, backup::BackupError> {
    let header = backup::read_header(&mut bytes)?;
    let access = backup::unlock(&header, None)?;
    backup::restore(
        &mut bytes,
        &header,
        &access,
        to,
        &selected.iter().copied().collect(),
        &Limits::default(),
    )
}

fn rights(db: &Db) -> (u32, u32, u32) {
    db.with(|c| {
        let count = |sql| c.query_row(sql, [], |r| r.get(0));
        Ok((
            count("SELECT count(*) FROM rules WHERE decision='allow'")?,
            count("SELECT count(*) FROM reminders WHERE kind='task' AND done=0 AND suspended=0")?,
            if c.table_exists(None, "triggers")? {
                count("SELECT count(*) FROM triggers WHERE enabled=1")?
            } else {
                0
            },
        ))
    })
    .unwrap()
}

use super::{check_upgrade, UpgradeDiff, UpgradeFixture};
use crate::{
    flow_import::{import_selected, inspect_legacy, ImportState},
    policy::{RuleDecision, RuleStore},
    schedule::{ReminderKind, ReminderStore},
    skills::{SkillBook, SkillStore},
    tools::RiskLevel,
    triggers::TriggerStore,
};
use rusqlite::{Connection, OpenFlags};
use sha2::{Digest, Sha256};
use std::{path::Path, sync::Arc};

mod trial;

fn capture(db: &Db, c: &Config) -> UpgradeFixture {
    db.with(|conn| UpgradeFixture::capture(conn, c)).unwrap()
}

fn release_snapshot(database: &Path, config: &Path) -> UpgradeFixture {
    let c = Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    assert_eq!(
        c.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
    UpgradeFixture::capture(&c, &Config::load(config).unwrap()).unwrap()
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn validate_stores(db: Arc<Db>) {
    let rules = RuleStore::new(db.clone());
    assert_eq!(rules.find("open_app", "notepad").unwrap(), None);
    assert_eq!(
        rules.find("open_app", "example").unwrap(),
        Some(RuleDecision::Deny)
    );
    let visible = ReminderStore::new(db.clone()).list().unwrap();
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].kind, ReminderKind::Remind);
    let triggers = TriggerStore::new(db.clone());
    assert_eq!(triggers.list().unwrap().len(), 1);
    assert!(triggers.enabled().unwrap().is_empty());
    let skills = SkillStore::new(db.clone());
    assert_eq!(skills.list().unwrap().len(), 2);
    let trip = skills.find("План поездки").unwrap();
    assert_eq!(trip.steps[0].tool, "get_time");
    assert_eq!(trip.steps[1].tool, "get_weather");
    assert_eq!(trip.steps[1].args["city"], "{{city}}");
    let tools = ["get_time".to_string(), "get_weather".to_string()].into();
    let book = SkillBook::default();
    let rows = inspect_legacy(&db, &book, &tools).unwrap();
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|row| row.state == ImportState::Ready));
    let ids = rows
        .into_iter()
        .map(|item| item.version_key)
        .collect::<Vec<_>>();
    assert_eq!(import_selected(&db, &book, &tools, &ids).unwrap(), 3);
    assert_eq!(import_selected(&db, &book, &tools, &ids).unwrap(), 0);
    assert_eq!(inspect_legacy(&db, &book, &tools).unwrap().len(), 3);
    assert_eq!(rights(&db), (0, 0, 0));
}

fn interrupted_migration(
    original: &Path,
    scratch: &Path,
    preferences: &Config,
    before: &UpgradeFixture,
) {
    fs::copy(original, scratch).unwrap();
    let db = Connection::open(scratch).unwrap();
    db.execute_batch(
        "CREATE TRIGGER interrupt_upgrade BEFORE UPDATE OF enabled ON triggers
        BEGIN SELECT RAISE(ABORT, 'simulated interruption'); END;",
    )
    .unwrap();
    drop(db);
    assert!(Db::open(scratch).is_err());
    let db = Connection::open(scratch).unwrap();
    let retried = UpgradeFixture::capture(&db, preferences).unwrap();
    assert!(*before == retried, "partial upgrade survived interruption");
    db.execute("DROP TRIGGER interrupt_upgrade", []).unwrap();
}

fn interrupted_action(path: &Path) {
    use crate::recovery::{Evidence, Intent, Receipts, State};
    let plan = Intent {
        version: None,
        source: [9; 32],
        base: [4; 32],
        expected: Evidence {
            folder: [2; 32],
            content: [5; 32],
        },
        extra: false,
    };
    let id;
    {
        let db = Db::open(path).unwrap();
        let receipts = Receipts::new(&db);
        let started = receipts.prepare(plan).unwrap().begin().unwrap();
        id = started.id();
        // Model a process stop before an acknowledgement, without a drop.
        std::mem::forget(started);
    }
    let db = Db::open(path).unwrap();
    let receipts = Receipts::new(&db);
    assert_eq!(receipts.rows().unwrap()[0].state, State::Unknown);
    assert!(receipts.prepare(plan).is_err());
    assert!(receipts.confirm(id, plan.expected).unwrap());
}

fn destination_preferences(archive: &[u8]) {
    use crate::workplace::{Layout, Mode};
    let mut config = Config::default();
    config.places.primary = Mode::Play;
    config.places.play.tips = false;
    config.places.work.volume = Some(27);
    config.places.layouts.push(Layout {
        name: "Учебный стол".into(),
        mode: Mode::Work,
        slots: vec![],
    });
    config.voice.on_call = true;
    config.tools.web_enabled = true;
    config.events.enabled = true;
    config.calendar.enabled = true;
    config.briefing.enabled = true;
    config.briefing.evening_enabled = true;
    let destination = Stores {
        db: &Db::open_in_memory().unwrap(),
        config: &config,
        secrets: &MemorySecretStore::default(),
    };
    let next = restore(archive, &destination, &Category::ALL)
        .unwrap()
        .config
        .unwrap();
    assert_eq!(next.places, config.places);
    assert!(next.voice.on_call);
    assert_eq!(next.assistant.custom_personas.len(), 2);
    assert!(!capture(destination.db, &next).automation);

    let mut incoming = config.clone();
    incoming.voice.continuous = true;
    incoming.voice.follow_up = true;
    incoming.voice.speak_replies = true;
    incoming.voice.tts = crate::config::TtsEngine::Provider;
    let landed = backup::land_for_upgrade(incoming, &config);
    assert!(landed
        .switched_off
        .contains(&backup::SwitchedOff::ProviderSpeech));
    assert!(landed
        .switched_off
        .contains(&backup::SwitchedOff::AutomaticListening));
    assert!(!capture(destination.db, &landed.config).automation);
}

#[tokio::test]
async fn upgrade_preserves_skills_not_grants() {
    let release = Fixture::release();
    let original = release.database();
    let archive = release.archive();
    destination_preferences(&archive);
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let old = root.join("release");
    fs::create_dir(&old).unwrap();
    let database = old.join("mika.db");
    let settings = old.join("config.toml");
    fs::write(&database, &original).unwrap();
    fs::write(&settings, &release.config_toml).unwrap();
    let before = release_snapshot(&database, &settings);
    assert_eq!(before.schema, 9);
    assert_eq!(
        (
            before.conversations.count,
            before.messages.count,
            before.instructions.count,
            before.skills.count,
            before.profiles.count
        ),
        (2, 4, 1, 2, 2)
    );
    assert_eq!((before.grants, before.tasks, before.triggers), (1, 1, 1));
    assert!(before.automation);
    let old_config = Config::load(&settings).unwrap();
    let current = root.join("development");
    let config_file = current.join("config.toml");
    let dev_db = current.join("mika.db");
    let db = Arc::new(Db::open(&dev_db).unwrap());
    let defaults = Config::load(&config_file).unwrap();
    assert!(
        !defaults.assistant.onboarded
            && !defaults.privacy.microphone_enabled
            && !defaults.privacy.screen_enabled
    );
    assert!(db.list_conversations().unwrap().is_empty());
    trial::local_clock(db.clone(), &defaults).await;
    let private = root.join("schema-copy.db");
    interrupted_migration(&database, &private, &old_config, &before);
    let migrated = Arc::new(Db::open(&private).unwrap());
    let safe = backup::land_for_upgrade(old_config.clone(), &defaults);
    let from_copy = capture(&migrated, &safe.config);
    check_upgrade(&before, &from_copy).unwrap();
    validate_stores(migrated.clone());
    drop(migrated);
    assert!(capture(&Db::open(&private).unwrap(), &safe.config) == from_copy);
    let store = MemorySecretStore::default();
    let here = Stores {
        db: &db,
        config: &defaults,
        secrets: &store,
    };
    let initial = capture(&db, &defaults);
    let seen = preview(&archive, &here);
    assert!(seen.version_change);
    assert_eq!((seen.dropped_rows, seen.skipped_unknown), (0, 0));
    assert_eq!(seen.switched_off, safe.switched_off);
    assert_eq!(
        (
            seen.allow_rules_total,
            seen.tasks_total,
            seen.scenarios_total
        ),
        (1, 1, 1)
    );
    assert!(seen
        .categories
        .iter()
        .filter(|r| matches!(r.id, Category::RulesAllow | Category::Tasks))
        .all(|r| !r.available && !r.selected && r.in_file == 1));
    assert!(seen.secrets.is_empty() && capture(&db, &defaults) == initial);
    // A torn archive must not commit even a valid earlier row.
    assert!(restore(&archive[..archive.len() - 5], &here, &Category::ALL).is_err());
    assert!(capture(&db, &defaults) == initial);
    let selected = seen
        .categories
        .iter()
        .filter(|r| r.selected)
        .map(|r| r.id)
        .collect::<Vec<_>>();
    let mut report = restore(&archive, &here, &selected).unwrap();
    assert!(report.version_change && report.restart_needed && report.keys_written == 0);
    assert!(!report
        .restored
        .iter()
        .any(|(id, _)| matches!(id, Category::RulesAllow | Category::Tasks)));
    let landed = report.config.take().unwrap();
    assert_eq!(landed, safe.config);
    landed.save(&config_file).unwrap();
    let persisted = Config::load(&config_file).unwrap();
    assert_eq!(persisted.history.keep_days, 0);
    let imported = capture(&db, &persisted);
    check_upgrade(&before, &imported).unwrap();
    assert!(imported == from_copy);
    // Even a caller submitting the disabled options cannot restore authority.
    let again = restore(&archive, &here, &Category::ALL).unwrap();
    assert_eq!(again.restored, report.restored);
    assert!(capture(&db, &persisted) == imported);
    validate_stores(db.clone());
    trial::local_clock(db.clone(), &persisted).await;
    let current_backup = export(
        &Stores {
            db: &db,
            config: &persisted,
            secrets: &store,
        },
        env!("CARGO_PKG_VERSION"),
    );
    drop(db);
    interrupted_action(&dev_db);
    let after = Db::open(&dev_db).unwrap();
    assert!(capture(&after, &persisted) == imported);
    let new = Stores {
        db: &Db::open_in_memory().unwrap(),
        config: &defaults,
        secrets: &store,
    };
    let next = restore(&current_backup, &new, &Category::ALL).unwrap();
    assert!(!next.version_change && next.keys_written == 0);
    let roundtrip = capture(new.db, &next.config.unwrap());
    check_upgrade(&before, &roundtrip).unwrap();
    // Rollback selects the original schema-9 file. Never backport changed
    // tables or manually relabel a migrated database.
    let rolled_back = release_snapshot(&database, &settings);
    assert!(before == rolled_back);
    assert_eq!(fs::read(&database).unwrap(), original);
    assert!(fs::read_to_string(&settings).unwrap() == release.config_toml);
    let proof = serde_json::json!({
        "release":release.version,"commit":release.commit,"current":env!("CARGO_PKG_VERSION"),
        "schema":[before.schema,imported.schema,rolled_back.schema],
        "sqlite_sha256":digest(&original),"rollback_sha256":digest(&fs::read(&database).unwrap()),
        "backup_sha256":digest(&archive),"config_sha256":digest(release.config_toml.as_bytes()),
        "conversations":imported.conversations.count,"messages":imported.messages.count,
        "skills":imported.skills.count,"instructions":imported.instructions.count,
        "profiles":imported.profiles.count,"reminders":imported.reminders.count,
        "denies":imported.denies.count,"scenarios":imported.scenarios.count,
        "allows":imported.grants,"active_tasks":imported.tasks,"active_triggers":imported.triggers,
        "automation":imported.automation, "keys":report.keys_written,
        "checks":["fresh_local_clock","schema_retry","content","torn_backup","no_grants","repeat","restored_local_clock","unknown_blocked","roundtrip","rollback"]
    });
    println!("MIKA_UPGRADE_REPORT={proof}");
}

#[test]
fn upgrade_unknown_versions_cannot_unlock_an_automatic_category() {
    let db = Db::open_in_memory().unwrap();
    db.with(|c| c.execute_batch("INSERT INTO rules (tool,pattern,decision,created_at) VALUES ('open_app','notepad','allow','d');
        INSERT INTO reminders(created_at,due_at,text,kind,repeat) VALUES ('d',1900000000,'demo','task','none');")).unwrap();
    let src = Stores {
        db: &db,
        config: &Config::default(),
        secrets: &MemorySecretStore::default(),
    };
    for version in [
        "",
        " ",
        "0.6.3",
        "invalid",
        "0.6.3\0",
        &format!("{}\0", env!("CARGO_PKG_VERSION")),
        &format!("v{}", env!("CARGO_PKG_VERSION")),
        "2.0.0",
        &format!("{} ", env!("CARGO_PKG_VERSION")),
        env!("CARGO_PKG_VERSION"),
    ] {
        let same = version == env!("CARGO_PKG_VERSION");
        let archive = export(&src, version);
        let here = Stores {
            db: &Db::open_in_memory().unwrap(),
            ..src
        };
        let seen = preview(&archive, &here);
        for row in seen
            .categories
            .iter()
            .filter(|r| matches!(r.id, Category::RulesAllow | Category::Tasks))
        {
            assert_eq!(row.in_file, 1);
            assert_eq!(row.available, same, "{version:?}");
            assert!(!row.selected);
        }
        let accepted = restore(&archive, &here, &[Category::RulesAllow, Category::Tasks]);
        if same {
            assert!(accepted.is_ok());
            assert_eq!(rights(here.db), (1, 1, 0));
        } else {
            assert!(matches!(
                accepted,
                Err(backup::BackupError::NothingSelected)
            ));
            restore(&archive, &here, &Category::ALL).unwrap();
            assert_eq!(rights(here.db), (0, 0, 0));
        }
    }
}

#[test]
fn upgrade_reopening_keeps_new_owner_choices() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("copy.db");
    fs::write(&path, Fixture::release().database()).unwrap();
    let db = Arc::new(Db::open(&path).unwrap());
    assert_eq!(rights(&db), (0, 0, 0));
    assert_eq!(
        db.with(|c| c.query_row(
            "SELECT count(*) FROM reminders WHERE kind='task' AND suspended=1",
            [],
            |r| r.get::<_, usize>(0)
        ))
        .unwrap(),
        1
    );
    RuleStore::new(db.clone())
        .add("open_app", "chosen", RuleDecision::Allow, RiskLevel::Low)
        .unwrap();
    let triggers = TriggerStore::new(db.clone());
    let id = triggers.list().unwrap()[0].id;
    assert!(triggers.set_enabled(id, true).unwrap());
    drop(triggers);
    ReminderStore::new(db.clone())
        .add(
            1_900_000_020,
            "Chosen",
            ReminderKind::Task,
            crate::schedule::Repeat::None,
        )
        .unwrap();
    drop(db);
    let reopened = Arc::new(Db::open(&path).unwrap());
    assert_eq!(rights(&reopened), (1, 1, 1));
    let rules = RuleStore::new(reopened.clone());
    assert_eq!(rules.find("open_app", "notepad").unwrap(), None);
    assert_eq!(
        rules.find("open_app", "chosen").unwrap(),
        Some(RuleDecision::Allow)
    );
    let open = ReminderStore::new(reopened.clone()).list().unwrap();
    assert_eq!(open.len(), 2);
    assert!(open
        .iter()
        .any(|item| item.kind == ReminderKind::Task && item.text == "Chosen"));
    assert_eq!(SkillStore::new(reopened).list().unwrap().len(), 2);
}

#[test]
fn upgrade_equal_counts_do_not_hide_a_content_change() {
    let source = Fixture::release();
    let original = source.archive();
    for (query, diff) in [
        (
            "UPDATE conversations SET title='edit' WHERE id='main'",
            UpgradeDiff::Conversations,
        ),
        (
            "UPDATE messages SET body='{}' WHERE id=1",
            UpgradeDiff::Messages,
        ),
        (
            "UPDATE skills SET steps='[]' WHERE id=2",
            UpgradeDiff::Skills,
        ),
        (
            "UPDATE commands SET prompt='edit' WHERE id=1",
            UpgradeDiff::Instructions,
        ),
        ("UPDATE reminders SET text='edit'", UpgradeDiff::Reminders),
        (
            "UPDATE triggers SET action_text='edit'",
            UpgradeDiff::Scenarios,
        ),
        ("UPDATE rules SET pattern='edit'", UpgradeDiff::Denies),
    ] {
        let here = Stores {
            db: &Db::open_in_memory().unwrap(),
            config: &Config::default(),
            secrets: &MemorySecretStore::default(),
        };
        let mut c = restore(&original, &here, &Category::ALL)
            .unwrap()
            .config
            .unwrap();
        let before = capture(here.db, &c);
        check_upgrade(&before, &before).unwrap();
        c.assistant.custom_personas[0].prompt.push('!');
        assert_eq!(
            check_upgrade(&before, &capture(here.db, &c)),
            Err(UpgradeDiff::Profiles)
        );
        c.assistant.custom_personas[0].prompt.pop();
        c.voice.rate = 1.5;
        assert_eq!(
            check_upgrade(&before, &capture(here.db, &c)),
            Err(UpgradeDiff::Preferences)
        );
        c.voice.rate = 1.25;
        c.voice.wake_enabled = true;
        assert_eq!(
            check_upgrade(&before, &capture(here.db, &c)),
            Err(UpgradeDiff::Automation)
        );
        c.voice.wake_enabled = false;
        assert_eq!(here.db.with(|conn| conn.execute(query, [])).unwrap(), 1);
        assert_eq!(check_upgrade(&before, &capture(here.db, &c)), Err(diff));
    }
}

#[test]
fn upgrade_rejects_corrupt_or_future_schema_before_touching_content() {
    let tmp = tempfile::tempdir().unwrap();
    for version in [-1, crate::storage::SCHEMA as i64 + 1] {
        let path = tmp.path().join(format!("{version}.db"));
        fs::write(&path, Fixture::release().database()).unwrap();
        let old = Connection::open(&path).unwrap();
        old.pragma_update(None, "user_version", version).unwrap();
        drop(old);
        let before = fs::read(&path).unwrap();
        assert!(matches!(
            Db::open(&path),
            Err(crate::storage::DbError::UnsupportedSchema)
        ));
        assert!(fs::read(&path).unwrap() == before);
    }
}

#[test]
fn upgrade_startup_refuses_the_release_without_creating_files() {
    use super::{check_development_profile as check, ProfileBlock};
    let root = tempfile::tempdir().unwrap();
    let profile = root.path().join("example");
    let database = profile.join("mika.db");
    let config = profile.join("config.toml");
    assert_eq!(check(&database), Ok(()));
    assert!(!profile.exists());
    fs::create_dir(&profile).unwrap();
    let release = Fixture::release();
    let old = release.database();
    fs::write(&database, &old).unwrap();
    fs::write(&config, &release.config_toml).unwrap();
    assert_eq!(check(&database), Err(ProfileBlock::PreviousRelease));
    assert_eq!(check(&database), Err(ProfileBlock::PreviousRelease));
    assert!(fs::read(&database).unwrap() == old);
    assert!(fs::read_to_string(&config).unwrap() == release.config_toml);
    assert_eq!(fs::read_dir(&profile).unwrap().count(), 2);
    for version in [0_u32, u32::MAX, crate::storage::SCHEMA as u32 + 1] {
        let mut invalid = old.clone();
        invalid[60..64].copy_from_slice(&version.to_be_bytes());
        fs::write(&database, &invalid).unwrap();
        assert_eq!(check(&database), Err(ProfileBlock::Unverified));
        assert!(fs::read(&database).unwrap() == invalid);
    }
    for bad in [&b""[..], &old[..64], &[0; 100][..]] {
        fs::write(&database, bad).unwrap();
        assert_eq!(check(&database), Err(ProfileBlock::Unverified));
        assert_eq!(fs::read(&database).unwrap(), bad);
    }
    assert_eq!(fs::read_dir(&profile).unwrap().count(), 2);
    // Before the new connection has closed, its WAL may be live.
    let fresh = root.path().join("first").join("mika.db");
    let open = Db::open(&fresh).unwrap();
    assert_eq!(check(&fresh), Ok(()));
    drop(open);
    assert_eq!(check(&fresh), Ok(()));
}
