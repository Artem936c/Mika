//! Compare two isolated snapshots across an upgrade. The check only reads the
//! caller's connection. It never searches for a profile or a credential.
use crate::{config::Config, storage};
use rusqlite::Connection;
use sha2::{Digest, Sha256};

mod profile;
pub use profile::{check_development_profile, ProfileBlock};

#[cfg(test)]
mod tests;

#[derive(PartialEq, Eq)]
struct Inventory {
    count: usize,
    digest: [u8; 32],
}

// The statements below order records by their persistent key. Frame each
// JSON row separately so neither field nor record boundaries can disappear.
fn inventory(c: &Connection, query: &str) -> rusqlite::Result<Inventory> {
    let mut hash = Sha256::new();
    let mut count = 0;
    let mut statement = c.prepare(query)?;
    let mut cursor = statement.query([])?;
    while let Some(row) = cursor.next()? {
        let value: String = row.get(0)?;
        let bytes = value.as_bytes();
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update(bytes);
        count += 1;
    }
    Ok(Inventory {
        count,
        digest: hash.finalize().into(),
    })
}

/// No serialization or Debug implementation. Only category names are
/// returned on mismatch, never prompts, titles, arguments or message bodies.
#[derive(PartialEq, Eq)]
pub struct UpgradeFixture {
    schema: usize,
    conversations: Inventory,
    messages: Inventory,
    skills: Inventory,
    instructions: Inventory,
    profiles: Inventory,
    preferences: [u8; 32],
    reminders: Inventory,
    scenarios: Inventory,
    denies: Inventory,
    grants: u64,
    tasks: u64,
    triggers: u64,
    automation: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpgradeDiff {
    Schema,
    Conversations,
    Messages,
    Skills,
    Instructions,
    Profiles,
    Preferences,
    Reminders,
    Scenarios,
    Denies,
    Grants,
    Tasks,
    Triggers,
    Automation,
}

fn settings_digest(value: &impl serde::Serialize) -> rusqlite::Result<[u8; 32]> {
    let bytes = serde_json::to_vec(value)
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;
    Ok(Sha256::digest(bytes).into())
}

impl UpgradeFixture {
    /// Capture the original release, a migrated copy or the restored profile.
    /// Call on a stable configuration outside any other SQLite transaction.
    pub fn capture(c: &Connection, config: &Config) -> rusqlite::Result<Self> {
        let tx = c.unchecked_transaction()?;
        let schema: usize = tx.pragma_query_value(None, "user_version", |row| row.get(0))?;
        let count = |sql| tx.query_row(sql, [], |row| row.get(0));
        let triggers = tx.table_exists(None, "triggers")?;
        let suspension: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('reminders') WHERE name='suspended')",
            [],
            |row| row.get(0),
        )?;
        let assistant = &config.assistant;
        let voice = &config.voice;
        let result = Self {
            schema,
            conversations: inventory(&tx, "SELECT json_array(id,title,created_at,updated_at,pinned,opened_at)
                FROM conversations ORDER BY id")?,
            messages: inventory(&tx, "SELECT json_array(id,conversation,created_at,body) FROM messages ORDER BY id")?,
            skills: inventory(&tx, "SELECT json_array(id,name,key,description,params,steps) FROM skills ORDER BY id")?,
            instructions: inventory(&tx, "SELECT json_array(id,name,key,prompt) FROM commands ORDER BY id")?,
            // 0.6.3 has named character profiles. Work/play tuning and saved
            // desktop arrangements are local to the destination computer.
            profiles: Inventory {
                count: assistant.custom_personas.len(),
                digest: settings_digest(&(&assistant.custom_personas, assistant.persona, &assistant.active_custom))?,
            },
            preferences: settings_digest(&(
                &assistant.name, &assistant.wake_phrase, &config.i18n, &config.ui,
                &config.quick, &config.skills, &config.avatar, &voice.voice, voice.rate,
                &voice.stt_language, &voice.tts_voice, &voice.tts_style,
            ))?,
            reminders: inventory(&tx, "SELECT json_array(created_at,due_at,text,kind,repeat)
                FROM reminders WHERE kind='remind' AND done=0 ORDER BY 1")?,
            scenarios: inventory(&tx, if triggers {
                "SELECT json_array(name,event,filter,idle_min,action_kind,action_text,cooldown_s,max_per_day)
                    FROM triggers ORDER BY name"
            } else { "SELECT '' WHERE 0" })?,
            denies: inventory(&tx, "SELECT json_array(tool,pattern) FROM rules WHERE decision='deny' ORDER BY tool,pattern")?,
            grants: count("SELECT count(*) FROM rules WHERE decision='allow'")?,
            tasks: count(if !suspension {
                "SELECT count(*) FROM reminders WHERE kind='task' AND done=0"
            } else {
                "SELECT count(*) FROM reminders WHERE kind='task' AND done=0 AND suspended=0"
            })?,
            triggers: if triggers {
                count("SELECT count(*) FROM triggers WHERE enabled<>0")?
            } else { 0 },
            automation: config.privacy.microphone_enabled
                || config.privacy.screen_enabled
                || voice.wake_enabled || voice.follow_up || voice.continuous
                || (voice.speak_replies && voice.tts == crate::config::TtsEngine::Provider)
                || config.dictation.enabled || config.screen_ask.enabled
                || config.history.keep_days != 0 || config.events.enabled
                || config.tools.web_enabled || config.notifications.enabled
                || config.tracking.app_time || config.tracking.clipboard
                || config.calendar.enabled || config.briefing.enabled || config.briefing.evening_enabled
                || config.telegram.enabled || config.telegram.voice_in || config.telegram.voice_reply
                || config.mcp.servers.iter().any(|server|server.enabled)
                || !config.docs.folders.is_empty() || config.companion.enabled || config.log.content,
        };
        tx.commit()?;
        Ok(result)
    }
}

/// Check migration into a clean, isolated destination. This differs from an
/// owner choosing individual categories on an existing device.
pub fn check_upgrade(
    previous: &UpgradeFixture,
    restored: &UpgradeFixture,
) -> Result<(), UpgradeDiff> {
    use UpgradeDiff::*;
    let checks = [
        (
            previous.schema > restored.schema || restored.schema != storage::SCHEMA,
            Schema,
        ),
        (
            previous.conversations != restored.conversations,
            Conversations,
        ),
        (previous.messages != restored.messages, Messages),
        (previous.skills != restored.skills, Skills),
        (previous.instructions != restored.instructions, Instructions),
        (previous.profiles != restored.profiles, Profiles),
        (previous.preferences != restored.preferences, Preferences),
        (previous.reminders != restored.reminders, Reminders),
        (previous.scenarios != restored.scenarios, Scenarios),
        (previous.denies != restored.denies, Denies),
        (restored.grants != 0, Grants),
        (restored.tasks != 0, Tasks),
        (restored.triggers != 0, Triggers),
        (restored.automation, Automation),
    ];
    match checks.into_iter().find(|(changed, _)| *changed) {
        Some((_, diff)) => Err(diff),
        None => Ok(()),
    }
}
