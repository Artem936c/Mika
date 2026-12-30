//! Resolve pinned definitions before doing anything, including unused exits.
//! A child receives a projection of its parent's data, never additional grants.
use crate::{
    flow::{Effect, FlowV1, Library, Op, Version},
    flow_check::{
        compile_flow, validate_flow, Binding, CheckedFlow, FlowError, Limits, Port, Reason,
    },
};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
mod join;
pub use join::{resolve_calls_and_join, Completed, JoinError};
#[cfg(test)]
mod tests;

const MAX_DEPTH: usize = 4;
const MAX_EXPANDED: usize = 480;
#[derive(Debug, Clone)]
pub struct Plan {
    flow: Arc<FlowV1>,
    version: Option<Version>,
    limits: Limits,
    children: BTreeMap<String, Vec<Plan>>,
    cost: u16,
    parallel_safe: bool,
}
#[derive(Debug, Clone)]
pub struct Bound {
    checked: Arc<CheckedFlow>,
    version: Option<Version>,
    children: BTreeMap<String, Vec<Bound>>,
    parallel_safe: bool,
}
#[derive(Clone, Debug, Serialize)]
pub struct Outline {
    pub address: String,
    pub step: String,
    pub version: Option<Version>,
    pub effects: Vec<Effect>,
}
#[derive(Debug, Serialize)]
pub struct Preview {
    pub steps: Vec<Outline>,
    pub cost: u16,
}

pub fn resolve_calls(
    library: &Library<'_>,
    f: &FlowV1,
    version: Option<Version>,
    limits: Limits,
) -> Result<Plan, FlowError> {
    let mut remaining = MAX_EXPANDED;
    expand(
        library,
        f,
        version,
        &mut BTreeSet::new(),
        0,
        limits,
        &mut remaining,
    )
}
fn expand(
    library: &Library<'_>,
    f: &FlowV1,
    version: Option<Version>,
    stack: &mut BTreeSet<u64>,
    depth: usize,
    mut limits: Limits,
    remaining: &mut usize,
) -> Result<Plan, FlowError> {
    let error = |step: &str, r| FlowError::new(step, Port::Op, r);
    if depth > MAX_DEPTH {
        return Err(error("", Reason::Limit));
    }
    if let Some(v) = version {
        if !v.valid() {
            return Err(error("", Reason::Version));
        }
        if !stack.insert(v.id) {
            return Err(error("", Reason::Cycle));
        }
    }
    *remaining = remaining
        .checked_sub(f.nodes.len())
        .ok_or_else(|| error("", Reason::Budget))?;
    limits.no_search |= f.no_search;
    limits.actions = limits.actions.min(120);
    validate_flow(f)?;
    let mut children = BTreeMap::new();
    let mut parallel_safe = true;
    for n in &f.nodes {
        if limits.no_search
            && matches!(
                n.op,
                Op::Legacy { .. }
                    | Op::Do {
                        job: crate::flow::Job::Search,
                        ..
                    }
            )
        {
            return Err(error(&n.id, Reason::Search));
        }
        if let Op::Element { step, .. } = &n.op {
            if limits.no_search && step.target == crate::demo::Target::Search {
                return Err(error(&n.id, Reason::Search));
            }
        }
        if matches!(&n.op,Op::Wait{seconds,..}|Op::Repeat{seconds,..} if *seconds>limits.seconds) {
            return Err(error(&n.id, Reason::Limit));
        }
        let links = n.op.links();
        if links.is_empty() {
            parallel_safe &= n.op.effects().iter().all(|e| *e == Effect::Read);
            continue;
        }
        let mut lanes = vec![];
        for link in links {
            let source = library
                .read(link.version)
                .map_err(|_| error(&n.id, Reason::Version))?;
            for p in &source.params {
                match link.bindings.get(&p.id) {
                    Some(k) if f.param(k).is_some_and(|parent| parent.kind == p.kind) => {}
                    Some(_) => return Err(error(&n.id, Reason::Type)),
                    None if p.preset.is_some() => {}
                    None => return Err(error(&n.id, Reason::Missing)),
                }
            }
            if link.bindings.keys().any(|k| source.param(k).is_none()) {
                return Err(error(&n.id, Reason::Missing));
            }
            let nested = expand(
                library,
                &source,
                Some(link.version),
                stack,
                depth + 1,
                limits,
                remaining,
            )
            .map_err(|e| error(&n.id, e.reason))?;
            if links.len() > 1 && !nested.parallel_safe {
                return Err(error(&n.id, Reason::Resource));
            }
            parallel_safe &= nested.parallel_safe;
            lanes.push(nested);
        }
        children.insert(n.id.clone(), lanes);
    }
    if let Some(v) = version {
        stack.remove(&v.id);
    }
    let mut plan = Plan {
        flow: Arc::new(f.clone()),
        version,
        limits,
        children,
        cost: 0,
        parallel_safe,
    };
    plan.cost = plan.longest(&f.first, &mut BTreeMap::new())?;
    Ok(plan)
}
impl Plan {
    pub fn flow(&self) -> &FlowV1 {
        &self.flow
    }
    pub fn children(&self, step: &str) -> &[Plan] {
        self.children.get(step).map_or(&[], Vec::as_slice)
    }
    pub fn cost(&self) -> u16 {
        self.cost
    }
    fn longest(&self, id: &str, memo: &mut BTreeMap<String, u16>) -> Result<u16, FlowError> {
        if let Some(n) = memo.get(id) {
            return Ok(*n);
        }
        let Some(n) = self.flow.node(id) else {
            return Ok(0);
        };
        let next = self
            .longest(&n.next, memo)?
            .max(self.longest(&n.fallback, memo)?);
        let here = match n.op {
            Op::Repeat { limit, .. } => limit,
            _ => 1,
        };
        let cost = next + here + self.children(id).iter().map(Plan::cost).sum::<u16>();
        if cost > self.limits.actions {
            return Err(FlowError::new(id, Port::Op, Reason::Budget));
        }
        memo.insert(id.into(), cost);
        Ok(cost)
    }
    fn outline(&self, prefix: &str, out: &mut Vec<Outline>) {
        for n in &self.flow.nodes {
            let address = format!("{}{}", prefix, n.id);
            let nested = self.children(&n.id);
            out.push(Outline {
                address: address.clone(),
                version: self.version,
                step: n.id.clone(),
                effects: if nested.is_empty() {
                    n.op.effects().to_vec()
                } else {
                    vec![]
                },
            });
            for (i, sub) in nested.iter().enumerate() {
                sub.outline(&format!("{address}/{}/", i + 1), out);
            }
        }
    }
    /// No executor, agent, file, network or device is available in preview.
    pub fn preview(&self) -> Preview {
        let mut steps = vec![];
        self.outline("", &mut steps);
        Preview {
            steps,
            cost: self.cost,
        }
    }
    pub fn bind(&self, inputs: &BTreeMap<String, Binding>) -> Result<Bound, FlowError> {
        let checked = Arc::new(compile_flow(&self.flow, inputs, self.limits)?);
        let mut children = BTreeMap::new();
        for (id, lanes) in &self.children {
            let n = self
                .flow
                .node(id)
                .ok_or_else(|| FlowError::new(id, Port::Op, Reason::Version))?;
            let mut result = vec![];
            for (link, lane) in n.op.links().iter().zip(lanes) {
                let mut subset = BTreeMap::new();
                for (key, parent) in &link.bindings {
                    let value = checked
                        .inputs()
                        .get(parent)
                        .ok_or_else(|| FlowError::new(id, Port::Input, Reason::Missing))?;
                    subset.insert(key.clone(), value.clone());
                }
                result.push(lane.bind(&subset)?)
            }
            children.insert(id.clone(), result);
        }
        Ok(Bound {
            checked,
            version: self.version,
            children,
            parallel_safe: self.parallel_safe,
        })
    }
}
impl Bound {
    pub fn version(&self) -> Option<Version> {
        self.version
    }
    pub fn inputs(&self) -> &BTreeMap<String, Binding> {
        self.checked.inputs()
    }
    pub fn flow(&self) -> &FlowV1 {
        self.checked.flow()
    }
    pub fn children(&self, id: &str) -> &[Bound] {
        self.children.get(id).map_or(&[], Vec::as_slice)
    }
}
