use super::*;
use crate::{
    flow::{Kind, Library},
    flow_check::Limits,
    flow_group::{resolve_calls, Plan},
};
use serde::Deserialize;
#[derive(Debug, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Answer {
    Value(String),
    Task { id: u64, run: String },
}
#[derive(Debug)]
pub struct Prepared {
    pub plan: Bound,
    pub runs: BTreeMap<u64, String>,
}
pub fn local_step(op: &Op) -> bool {
    matches!(
        op,
        Op::Ask { .. }
            | Op::Wait {
                signal: Signal::Build,
                ..
            }
            | Op::Check {
                test: Test::Enabled | Test::Available | Test::Complete | Test::NotEmpty,
                ..
            }
            | Op::Do {
                job: Job::Sum | Job::Show | Job::CheckBuild | Job::ReadLog | Job::Present,
                ..
            }
    )
}
pub fn available(p: &Plan) -> bool {
    p.flow().params.iter().all(|v| {
        matches!(
            v.kind,
            Kind::Month | Kind::Number | Kind::Text | Kind::List | Kind::Switch | Kind::Build
        )
    }) && p.flow().nodes.iter().all(|n| {
        local_step(&n.op)
            || (!p.children(&n.id).is_empty() && p.children(&n.id).iter().all(available))
    })
}
pub fn prepare(
    lib: &Library<'_>,
    v: Version,
    answers: &BTreeMap<String, Answer>,
) -> Result<Prepared, RunError> {
    if !lib.current(v).unwrap_or(false) {
        return Err(RunError::Stale);
    }
    let f = lib.read(v).map_err(|_| RunError::Stale)?;
    let definition =
        resolve_calls(lib, &f, Some(v), Limits::default()).map_err(|_| RunError::Conflict)?;
    if !available(&definition) {
        return Err(RunError::Unsupported);
    }
    let mut given = BTreeMap::new();
    let mut runs = BTreeMap::new();
    for (id, answer) in answers {
        let kind = f.param(id).ok_or(RunError::Input)?.kind;
        let value = match answer {
            Answer::Value(text) if text.len() <= 4096 => {
                Binding::preset(kind, text).ok_or(RunError::Input)?
            }
            Answer::Task { id, run }
                if kind == Kind::Build && *id > 0 && !run.is_empty() && run.len() <= 120 =>
            {
                if runs
                    .insert(*id, run.clone())
                    .is_some_and(|before| &before != run)
                {
                    return Err(RunError::Source);
                }
                Binding::Build(*id)
            }
            _ => return Err(RunError::Input),
        };
        given.insert(id.clone(), value);
    }
    let plan = definition.bind(&given).map_err(|_| RunError::Input)?;
    Ok(Prepared { plan, runs })
}
