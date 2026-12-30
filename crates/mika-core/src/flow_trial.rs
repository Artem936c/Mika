//! Evaluate hypothetical results on the exact, fully resolved plan. There
//! is no capability for I/O. In particular this module cannot fall back to
//! the production dispatcher for an unrecognised operation or child.
use crate::{
    flow::{Effect, FlowError, Op, Port, Reason},
    flow_group::Plan,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
#[cfg(test)]
mod tests;

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Fixture {
    pub address: String,
    pub pass: bool,
    pub attempt: u16,
}
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Step,
    Wait,
    Ask,
    Check,
    Repeat,
}
#[derive(Debug, Serialize)]
pub struct Visit {
    pub kind: Kind,
    pub address: String,
    pub pass: bool,
    pub count: u16,
    pub limit: u16,
    pub group: bool,
    pub explicit: bool,
    pub effects: Vec<Effect>,
    pub to: String,
}
#[derive(Debug, Serialize)]
pub struct Alternative {
    pub address: String,
    pub to: String,
}
#[derive(Debug, Default, Serialize)]
pub struct TrialTrace {
    pub visits: Vec<Visit>,
    pub other: Vec<Alternative>,
    pub unseen: Vec<String>,
    pub actions: u16,
    pub complete: bool,
}
fn name(prefix: &str, id: &str) -> String {
    if matches!(id, "end" | "stop") {
        id.into()
    } else {
        format!("{prefix}{id}")
    }
}

fn bounds(plan: &Plan, prefix: &str, all: &mut BTreeMap<String, u16>) {
    for n in &plan.flow().nodes {
        let address = name(prefix, &n.id);
        let children = plan.children(&n.id);
        if children.is_empty() {
            let limit = if let Op::Repeat { limit, .. } = n.op {
                limit
            } else {
                1
            };
            all.insert(address, limit);
        } else {
            for (i, child) in children.iter().enumerate() {
                bounds(child, &format!("{address}/{}/", i + 1), all);
            }
        }
    }
}
fn invalid() -> FlowError {
    FlowError::new("", Port::Input, Reason::Format)
}
pub fn evaluate_trial(checked: &Plan, fixtures: &[Fixture]) -> Result<TrialTrace, FlowError> {
    let mut limits = BTreeMap::new();
    bounds(checked, "", &mut limits);
    if fixtures.len() > limits.len() {
        return Err(invalid());
    }
    let mut given = BTreeMap::new();
    for f in fixtures {
        let limit = limits.get(&f.address).ok_or_else(invalid)?;
        if !(1..=*limit).contains(&f.attempt) || given.insert(f.address.as_str(), f).is_some() {
            return Err(invalid());
        }
    }
    let mut trace = TrialTrace::default();
    trace.complete = trace.branch(checked, "", &given)?;
    if trace.actions > checked.cost() {
        return Err(FlowError::new("", Port::Flow, Reason::Budget));
    }
    let seen = trace
        .visits
        .iter()
        .map(|v| v.address.as_str())
        .collect::<BTreeSet<_>>();
    trace.unseen = checked
        .preview()
        .steps
        .into_iter()
        .filter_map(|step| (!seen.contains(step.address.as_str())).then_some(step.address))
        .collect();
    Ok(trace)
}
impl TrialTrace {
    fn branch(
        &mut self,
        plan: &Plan,
        prefix: &str,
        choices: &BTreeMap<&str, &Fixture>,
    ) -> Result<bool, FlowError> {
        let f = plan.flow();
        let mut id = f.first.as_str();
        // Links and cycles have already been checked. A defensive bound
        // keeps an invalid future representation from looping in the UI.
        for _ in 0..=f.nodes.len() {
            if matches!(id, "end" | "stop") {
                return Ok(id == "end");
            }
            let n = f.node(id).ok_or_else(invalid)?;
            let address = name(prefix, id);
            let pick = choices.get(address.as_str());
            let children = plan.children(id);
            let group = !children.is_empty();
            let limit = if let Op::Repeat { limit, .. } = n.op {
                limit
            } else {
                1
            };
            let mut pass = pick.is_none_or(|f| f.pass);
            // A failed repeat exhausts its limit. No real time elapses.
            let count = if pass {
                pick.map_or(1, |f| f.attempt)
            } else {
                limit
            };
            self.actions = self.actions.checked_add(count).ok_or_else(invalid)?;
            let index = self.visits.len();
            self.visits.push(Visit {
                kind: match &n.op {
                    Op::Wait { .. } => Kind::Wait,
                    Op::Ask { .. } => Kind::Ask,
                    Op::Check { .. } => Kind::Check,
                    Op::Repeat { .. } => Kind::Repeat,
                    _ => Kind::Step,
                },
                address: address.clone(),
                count,
                limit,
                group,
                pass,
                explicit: pick.is_some(),
                to: String::new(),
                effects: if group {
                    vec![]
                } else {
                    n.op.effects().to_vec()
                },
            });
            for (i, child) in children.iter().enumerate() {
                // Include every parallel lane, even after a failed sibling.
                let done = self.branch(child, &format!("{address}/{}/", i + 1), choices)?;
                pass &= done;
            }
            let (chosen, other) = if pass {
                (&n.next, &n.fallback)
            } else {
                (&n.fallback, &n.next)
            };
            self.visits[index].pass = pass;
            self.visits[index].to = name(prefix, chosen);
            if chosen != other {
                self.other.push(Alternative {
                    address,
                    to: name(prefix, other),
                });
            }
            id = chosen;
        }
        Err(invalid())
    }
}
