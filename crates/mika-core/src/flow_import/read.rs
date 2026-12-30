//! Reading 0.6.3 records and the optional local index. Never query messages.
use super::*;
use crate::{
    commands,
    skills::{SkillParam, SkillStep},
};

pub(super) fn legacy(
    c: &Connection,
    book: &SkillBook,
    available: &BTreeSet<String>,
) -> Result<Vec<ImportPreview>, ImportError> {
    let mut rows = Vec::new();
    let mut commands = c.prepare("SELECT id,name,key,prompt FROM commands ORDER BY name,id")?;
    let mut cursor = commands.query([])?;
    while let Some(row) = cursor.next()? {
        let id: i64 = row.get(0)?;
        let name: String = row.get(1)?;
        let key: String = row.get(2)?;
        let prompt: String = row.get(3)?;
        let valid = commands::row_is_valid(&name, &key, &prompt);
        rows.push(ImportPreview {
            linked: false,
            version_key: ImportPreview::key(("command", id, &name, key, prompt))?,
            kind: SourceKind::Instruction,
            name,
            revision: 1,
            source_no: id,
            captured_at: None,
            parameter_count: 0,
            steps: vec![],
            state: if valid {
                ImportState::Ready
            } else {
                ImportState::Invalid
            },
        });
    }
    let mut skills =
        c.prepare("SELECT id,name,key,description,params,steps FROM skills ORDER BY name,id")?;
    let mut cursor = skills.query([])?;
    while let Some(row) = cursor.next()? {
        let id: i64 = row.get(0)?;
        let name: String = row.get(1)?;
        let key: String = row.get(2)?;
        let description: String = row.get(3)?;
        let parameters: String = row.get(4)?;
        let raw_steps: String = row.get(5)?;
        let valid = skills::row_is_valid(&name, &key, &description, &parameters, &raw_steps);
        let mut item = ImportPreview {
            linked: false,
            version_key: ImportPreview::key((
                "skill",
                id,
                &name,
                key,
                description,
                &parameters,
                &raw_steps,
            ))?,
            kind: SourceKind::Skill,
            name,
            revision: 1,
            source_no: id,
            captured_at: None,
            parameter_count: 0,
            steps: vec![],
            state: ImportState::Invalid,
        };
        if valid {
            let declared: Vec<SkillParam> =
                serde_json::from_str(&parameters).map_err(|_| ImportError::Invalid)?;
            let steps: Vec<SkillStep> =
                serde_json::from_str(&raw_steps).map_err(|_| ImportError::Invalid)?;
            item.parameter_count = declared.len();
            item.steps = steps
                .into_iter()
                .map(|s| {
                    let used = skills::placeholders(&s.args);
                    let parameters = declared
                        .iter()
                        .enumerate()
                        .filter(|(_, p)| used.contains(&p.name))
                        .map(|(i, _)| i + 1)
                        .collect();
                    outline(&s.tool, parameters, available)
                })
                .collect();
            item.state = ImportState::Ready;
        }
        rows.push(item);
    }
    for run in book.successful_turns() {
        rows.push(ImportPreview {
            linked: false,
            version_key: ImportPreview::key(("run", run.id, run.at, &run.tools))?,
            kind: SourceKind::History,
            name: String::new(),
            revision: 1,
            source_no: run.id as i64,
            captured_at: Some(run.at / 1_000_000),
            parameter_count: 0,
            steps: run
                .tools
                .into_iter()
                .map(|tool| outline(&tool, vec![], available))
                .collect(),
            state: ImportState::Ready,
        });
    }
    Ok(rows)
}

pub(super) fn stored(c: &Connection) -> Result<BTreeMap<String, ImportPreview>, ImportError> {
    let mut indexed = BTreeMap::new();
    if !c.table_exists(None, "flow_imports")? {
        return Ok(indexed);
    }
    let mut query = c.prepare("SELECT version_key,origin,revision,snapshot FROM flow_imports")?;
    let mut cursor = query.query([])?;
    while let Some(row) = cursor.next()? {
        let key: String = row.get(0)?;
        let origin: String = row.get(1)?;
        let revision: u32 = row.get(2)?;
        let json: String = row.get(3)?;
        let item: ImportPreview = serde_json::from_str(&json).map_err(|_| ImportError::Invalid)?;
        if item.version_key != key
            || item.origin() != origin
            || item.revision != revision
            || revision == 0
            || item.state != ImportState::Linked
            || item.steps.len() > skills::MAX_SKILL_STEPS
        {
            return Err(ImportError::Invalid);
        }
        indexed.insert(key, item);
    }
    Ok(indexed)
}
