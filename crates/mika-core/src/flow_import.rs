//! A local, non-executable index of sources for visual commands.
//!
//! The existing instruction or skill remains authoritative. A match requires
//! its complete revision, never a display name. We do not copy its text,
//! argument values, previous permissions, contact details or window handles.
//! A history entry contains verified tool names only. Drafting is a later step.
use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    confirm::clean,
    skills::{self, SkillBook},
    storage::Db,
};

mod read;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    Instruction,
    Skill,
    History,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportState {
    Ready,
    Changed,
    Linked,
    Previous,
    Detached,
    Unavailable,
    Conflict,
    Invalid,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StepOutline {
    pub tool: Option<String>,
    /// One-based references to the parameter list. No values or user text.
    pub parameters: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportPreview {
    /// An opaque precondition, never a capability to execute the source.
    pub version_key: String,
    pub kind: SourceKind,
    pub name: String,
    pub revision: u32,
    pub source_no: i64,
    /// Milliseconds for distinguishing two otherwise identical recordings.
    pub captured_at: Option<i64>,
    pub parameter_count: usize,
    pub steps: Vec<StepOutline>,
    pub state: ImportState,
    /// Independent of usability: a disabled source can still be detached.
    #[serde(default)]
    pub linked: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("Список источников изменился. Обнови просмотр и проверь выбор.")]
    Stale,
    #[error("Не удалось прочитать сохранённые версии. Исходники сохранены.")]
    Invalid,
    #[error("Не удалось завершить перенос. Исходные команды и навыки сохранены.")]
    Database(#[from] rusqlite::Error),
}

impl ImportPreview {
    fn origin(&self) -> String {
        match self.kind {
            SourceKind::Instruction => format!("command:{}", self.source_no),
            SourceKind::Skill => format!("skill:{}", self.source_no),
            SourceKind::History => format!("run:{}", self.version_key),
        }
    }

    fn key(row: impl Serialize) -> Result<String, ImportError> {
        let bytes = serde_json::to_vec(&row).map_err(|_| ImportError::Invalid)?;
        Ok(format!("{:x}", Sha256::digest(&bytes)))
    }
}

fn outline(tool: &str, parameters: Vec<usize>, available: &BTreeSet<String>) -> StepOutline {
    let safe = available.contains(tool) && !skills::is_service(tool) && !tool.starts_with("mcp_");
    StepOutline {
        tool: safe.then(|| tool.to_owned()),
        parameters,
    }
}

/// Optional local table, deliberately created only inside the explicit import
/// transaction. Old versions ignore it. Backups include the original sources.
pub(crate) fn make_tables(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS flow_imports (
        version_key TEXT PRIMARY KEY, origin TEXT NOT NULL,
        revision INTEGER NOT NULL, snapshot TEXT NOT NULL,
        UNIQUE (origin, revision))",
    )
}

pub(crate) fn snapshot(
    c: &Connection,
    book: &SkillBook,
    available: &BTreeSet<String>,
) -> Result<Vec<ImportPreview>, ImportError> {
    let mut current = read::legacy(c, book, available)?;
    let mut counts = BTreeMap::<String, usize>::new();
    for item in current.iter().filter(|x| x.kind != SourceKind::History) {
        *counts.entry(clean(&item.name)).or_default() += 1;
    }
    let mut previous = read::stored(c)?;
    let mut latest = BTreeMap::<String, u32>::new();
    for item in previous.values() {
        let version = latest.entry(item.origin()).or_default();
        *version = (*version).max(item.revision);
    }

    let mut present = BTreeSet::new();
    for item in &mut current {
        let origin = item.origin();
        present.insert(origin.clone());
        let seen = previous.remove(&item.version_key);
        item.linked = seen.is_some();
        let last = latest.get(&origin).copied().unwrap_or(0);
        item.revision = seen
            .as_ref()
            .map(|i| i.revision)
            .unwrap_or_else(|| last.saturating_add(1));
        if item.state == ImportState::Invalid {
            continue;
        }
        item.state = if item.kind != SourceKind::History
            && counts.get(&clean(&item.name)).is_some_and(|n| *n > 1)
        {
            ImportState::Conflict
        } else if item.steps.iter().any(|s| s.tool.is_none()) {
            ImportState::Unavailable
        } else if seen.is_some() {
            ImportState::Linked
        } else if last > 0 {
            ImportState::Changed
        } else {
            ImportState::Ready
        };
    }
    for mut item in previous.into_values() {
        item.linked = true;
        item.state = if item.kind == SourceKind::History {
            ImportState::Linked
        } else if present.contains(&item.origin()) {
            ImportState::Previous
        } else {
            ImportState::Detached
        };
        current.push(item);
    }
    Ok(current)
}

/// Read one SQLite snapshot, including name conflicts. No schema or content
/// changes, and no parsing of conversation history or application logs.
pub fn inspect_legacy(
    db: &Db,
    book: &SkillBook,
    available: &BTreeSet<String>,
) -> Result<Vec<ImportPreview>, ImportError> {
    db.with_conn(|c| {
        let tx = c.unchecked_transaction()?;
        let rows = snapshot(&tx, book, available)?;
        tx.commit()?;
        Ok(rows)
    })
}

/// Only exact keys come back from the UI. Rebuild from the local sources and
/// validate the whole selection before writing. Any error rolls back all rows.
pub fn import_selected(
    db: &Db,
    book: &SkillBook,
    available: &BTreeSet<String>,
    selected: &[String],
) -> Result<usize, ImportError> {
    if selected.is_empty() {
        return Ok(0);
    }
    let mut requested: BTreeSet<&str> = selected.iter().map(String::as_str).collect();
    db.with_conn(|c| {
        let tx=c.unchecked_transaction()?;
        let mut add=Vec::new();
        for mut item in snapshot(&tx,book,available)? {
            if !requested.remove(item.version_key.as_str()) { continue; }
            match item.state {
                ImportState::Linked=>continue,
                ImportState::Ready | ImportState::Changed=> {
                    item.state=ImportState::Linked;
                    item.linked=true;
                    add.push(item);
                }
                _ =>return Err(ImportError::Stale),
            }
        }
        if !requested.is_empty() {return Err(ImportError::Stale);}
        if !add.is_empty() {make_tables(&tx)?;}
        for item in &add {
            let saved=serde_json::to_string(item).map_err(|_|ImportError::Invalid)?;
            tx.execute("INSERT INTO flow_imports(version_key,origin,revision,snapshot) VALUES(?1,?2,?3,?4)",
                params![item.version_key,item.origin(),item.revision,saved])?;
        }
        tx.commit()?;
        Ok(add.len())
    })
}

/// Forget only one local reference. Never run or change the command, edit a
/// source skill, or cancel the user's original work.
pub fn unlink_source(db: &Db, key: &str) -> Result<bool, ImportError> {
    db.with_conn(|c| {
        if !c.table_exists(None, "flow_imports")? {
            return Ok(false);
        }
        Ok(c.execute("DELETE FROM flow_imports WHERE version_key=?1", [key])? == 1)
    })
}
