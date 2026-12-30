//! Old steps keep their argument objects in the original database. Resolve
//! only the exact ordered snapshot. A verified history has no replay values.
use super::{FlowV1, Kind, Node, Op, Param, StoreError};
use crate::{
    flow_import::{self, ImportPreview, ImportState, SourceKind},
    skills::{SkillBook, SkillStep},
    storage::Db,
};
use std::collections::BTreeSet;
pub fn from_outline(row: &ImportPreview) -> Result<FlowV1, StoreError> {
    if !matches!(
        row.state,
        ImportState::Ready | ImportState::Linked | ImportState::Changed
    ) || row.kind == SourceKind::Instruction
        || row.steps.is_empty()
        || row.steps.len() > 20
        || row.parameter_count > 8
    {
        return Err(StoreError::Stale);
    }
    let params = (1..=row.parameter_count)
        .map(|i| Param {
            id: format!("p{i}"),
            name: format!("P{i}"),
            kind: Kind::Text,
            preset: None,
        })
        .collect();
    let mut nodes = Vec::new();
    for (i, s) in row.steps.iter().enumerate() {
        let tool = s.tool.clone().ok_or(StoreError::Stale)?;
        let args = s.parameters.iter().map(|p| format!("p{p}")).collect();
        let op = Op::Legacy {
            key: row.version_key.clone(),
            index: (i + 1) as u8,
            tool,
            args,
        };
        nodes.push(Node {
            id: format!("s{}", i + 1),
            label: String::new(),
            op,
            next: if i + 1 == row.steps.len() {
                "end".into()
            } else {
                format!("s{}", i + 2)
            },
            fallback: "stop".into(),
        });
    }
    let name = if row.name.trim().is_empty() {
        format!("№ {}", row.source_no)
    } else {
        row.name.clone()
    };
    let f = FlowV1 {
        documents: None,
        v: 1,
        name,
        phrase: String::new(),
        first: "s1".into(),
        no_search: false,
        params,
        nodes,
    };
    super::validate_flow(&f)?;
    Ok(f)
}
/// Called inside the host only. Never serialize the result into the editor.
pub fn checked_legacy_steps(
    db: &Db,
    book: &SkillBook,
    available: &BTreeSet<String>,
    flow: &FlowV1,
) -> Result<Vec<SkillStep>, StoreError> {
    super::validate_flow(flow)?;
    let Some(Op::Legacy { key, .. }) = flow.nodes.first().map(|s| &s.op) else {
        return Err(StoreError::Stale);
    };
    db.with_conn(|c| {
        let tx = c.unchecked_transaction()?;
        let row = flow_import::snapshot(&tx, book, available)
            .map_err(|_| StoreError::Stale)?
            .into_iter()
            .find(|r| r.kind == SourceKind::Skill && r.version_key == *key)
            .ok_or(StoreError::Stale)?;
        let original = from_outline(&row)?;
        if flow.first != original.first
            || flow.nodes.len() != original.nodes.len()
            || flow.params.len() != original.params.len()
            || flow.nodes.iter().zip(&original.nodes).any(|(a, b)| {
                a.id != b.id || a.op != b.op || a.next != b.next || a.fallback != b.fallback
            })
        {
            return Err(StoreError::Stale);
        }
        let raw: String = tx.query_row(
            "SELECT steps FROM skills WHERE id=?1",
            [row.source_no],
            |r| r.get(0),
        )?;
        let result = serde_json::from_str(&raw).map_err(|_| StoreError::Format)?;
        tx.commit()?;
        Ok(result)
    })
}
