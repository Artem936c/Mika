//! Validate the entire visual command, including paths that will not be taken.
//! A valid draft may have unbound inputs. Starting it also needs live, typed
//! bindings, expansion of version-pinned children and a task-specific gate.
use crate::{
    confirm::clean,
    demo::{typed_step, Action, Target},
    flow::{FlowV1, Job, Kind, Node, Op, Signal, Test},
    skills::{MAX_PARAM_NAME, MAX_SKILL_NAME, MAX_SKILL_PARAMS, MAX_SKILL_STEPS},
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
mod input;
mod operation;
pub use input::Binding;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Port {
    Flow,
    First,
    Next,
    Fallback,
    Input,
    Op,
    Parameter,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    Name,
    Limit,
    Budget,
    Duplicate,
    Unreachable,
    Exit,
    Cycle,
    Missing,
    Preset,
    Type,
    Search,
    Version,
    Target,
    Format,
    Resource,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, thiserror::Error)]
#[error("{step} {port:?} {reason:?}")]
pub struct FlowError {
    pub step: String,
    pub port: Port,
    pub reason: Reason,
}
impl FlowError {
    pub(crate) fn new(step: &str, port: Port, reason: Reason) -> Self {
        Self {
            step: step.chars().take(24).collect(),
            port,
            reason,
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub actions: u16,
    pub seconds: u16,
    pub no_search: bool,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            actions: 120,
            seconds: 600,
            no_search: false,
        }
    }
}
#[derive(Clone, Debug)]
pub struct CheckedFlow {
    flow: FlowV1,
    inputs: BTreeMap<String, Binding>,
    cost: u16,
}
impl CheckedFlow {
    pub fn flow(&self) -> &FlowV1 {
        &self.flow
    }
    pub fn inputs(&self) -> &BTreeMap<String, Binding> {
        &self.inputs
    }
    pub fn cost(&self) -> u16 {
        self.cost
    }
}
fn label(s: &str, limit: usize) -> bool {
    s.chars().count() <= limit
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}
fn key(s: &str, prefix: char) -> bool {
    s.len() <= 8
        && s.strip_prefix(prefix).is_some_and(|v| {
            !v.is_empty() && !v.starts_with('0') && v.bytes().all(|b| b.is_ascii_digit())
        })
}
pub fn validate_flow(flow: &FlowV1) -> Result<CheckedFlow, FlowError> {
    check(flow, &BTreeMap::new(), Limits::default(), false)
}
pub fn compile_flow(
    flow: &FlowV1,
    bindings: &BTreeMap<String, Binding>,
    limits: Limits,
) -> Result<CheckedFlow, FlowError> {
    check(flow, bindings, limits, true)
}
fn check(
    f: &FlowV1,
    given: &BTreeMap<String, Binding>,
    mut limits: Limits,
    require: bool,
) -> Result<CheckedFlow, FlowError> {
    use Port::*;
    let fail = FlowError::new;
    if f.v != 1 {
        return Err(fail("", Flow, Reason::Format));
    }
    if f.nodes.is_empty()
        || f.nodes.len() > MAX_SKILL_STEPS
        || f.params.len() > MAX_SKILL_PARAMS
        || serde_json::to_vec(f).map_or(true, |b| b.len() > 65_536)
    {
        return Err(fail("", Flow, Reason::Limit));
    }
    if clean(&f.name).is_empty() || !label(&f.name, MAX_SKILL_NAME) || !label(&f.phrase, 160) {
        return Err(fail("", Flow, Reason::Name));
    }
    limits.actions = limits.actions.min(120);
    limits.seconds = limits.seconds.min(600);
    limits.no_search |= f.no_search;
    let mut inputs = BTreeMap::new();
    let mut ids = BTreeSet::new();
    let mut names = BTreeSet::new();
    for p in &f.params {
        if !key(&p.id, 'p') || clean(&p.name).is_empty() || !label(&p.name, MAX_PARAM_NAME) {
            return Err(fail(&p.id, Parameter, Reason::Name));
        }
        if !ids.insert(&p.id) || !names.insert(clean(&p.name)) {
            return Err(fail(&p.id, Parameter, Reason::Duplicate));
        }
        if let Some(s) = &p.preset {
            let value =
                Binding::preset(p.kind, s).ok_or_else(|| fail(&p.id, Parameter, Reason::Preset))?;
            inputs.insert(p.id.clone(), value);
        }
    }
    ids.clear();
    for n in &f.nodes {
        if !key(&n.id, 's') || !label(&n.label, 80) {
            return Err(fail(&n.id, Op, Reason::Name));
        }
        if !ids.insert(&n.id) {
            return Err(fail(&n.id, Op, Reason::Duplicate));
        }
        operation::validate(f, n, limits)?;
    }
    if let Some(documents) = &f.documents {
        if crate::flow::MonthlyPath::shape(f).is_none_or(|path| path.documents != *documents) {
            return Err(fail("", Flow, Reason::Format));
        }
    }
    let first = f
        .node(&f.first)
        .ok_or_else(|| fail("", First, Reason::Exit))?;
    let mut visited = BTreeMap::new();
    let cost = path(f, first, &mut BTreeSet::new(), &mut visited, limits)?;
    for n in &f.nodes {
        if !visited.contains_key(n.id.as_str()) {
            return Err(fail(&n.id, Op, Reason::Unreachable));
        }
    }
    for (name, value) in given {
        let p = f
            .param(name)
            .ok_or_else(|| fail(name, Input, Reason::Missing))?;
        if !value.valid(p.kind) {
            return Err(fail(name, Input, Reason::Type));
        }
        inputs.insert(name.to_owned(), value.clone());
    }
    if require {
        for p in &f.params {
            if !inputs.contains_key(&p.id) {
                return Err(fail(&p.id, Input, Reason::Missing));
            }
        }
    }
    Ok(CheckedFlow {
        flow: f.clone(),
        inputs,
        cost,
    })
}
fn path<'a>(
    f: &'a FlowV1,
    n: &'a Node,
    stack: &mut BTreeSet<&'a str>,
    done: &mut BTreeMap<&'a str, u16>,
    limits: Limits,
) -> Result<u16, FlowError> {
    if let Some(&cost) = done.get(n.id.as_str()) {
        return Ok(cost);
    }
    stack.insert(&n.id);
    let mut longest = 0;
    for (port, to) in [(Port::Next, &n.next), (Port::Fallback, &n.fallback)] {
        if matches!(to.as_str(), "end" | "stop") {
            continue;
        }
        if stack.contains(to.as_str()) {
            return Err(FlowError::new(&n.id, port, Reason::Cycle));
        }
        let child = f
            .node(to)
            .ok_or_else(|| FlowError::new(&n.id, port, Reason::Exit))?;
        longest = longest.max(path(f, child, stack, done, limits)?);
    }
    let extra = match n.op {
        Op::Repeat { limit, .. } => limit,
        _ => 1,
    };
    let cost = extra + longest;
    if cost > limits.actions {
        return Err(FlowError::new(&n.id, Port::Op, Reason::Budget));
    }
    stack.remove(n.id.as_str());
    done.insert(&n.id, cost);
    Ok(cost)
}
