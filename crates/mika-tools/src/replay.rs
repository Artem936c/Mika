//! Bounded playback of a local, explicitly selected visual command. An
//! observation is not a grant. The UIA worker validates the task, process,
//! provider object, meaning and value before and after a single effect.
use mika_core::{
    demo::{Action, DemoStep, Target},
    flow::FlowV1,
    flow_repair::{check_scope, Control, Error, Locator, Match, Selection},
    work_order::{OrderContext, WindowSource},
};
use std::collections::BTreeMap;
mod plan;
pub mod session;
pub use plan::{month, Plan};
pub mod copy;
pub mod driver;
pub mod host;
#[cfg(test)]
mod tests;

#[derive(Clone)]
pub enum Intent {
    Text(String),
    Select,
    Set(bool),
    Handoff,
}
#[derive(Clone)]
pub struct Step {
    id: String,
    window: String,
    expected: DemoStep,
    locator: Locator,
    intent: Intent,
}
impl Step {
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn window(&self) -> &str {
        &self.window
    }
    pub fn expected(&self) -> DemoStep {
        self.expected
    }
    pub fn manual(&self) -> bool {
        matches!(self.intent, Intent::Handoff)
    }
    pub fn inspect(&self, order: &OrderContext, source: &WindowSource) -> Result<Operation, Error> {
        check_scope(order, source, self.expected.target == Target::Search)?;
        Ok(Operation {
            step: self.clone(),
            order: order.clone(),
            source: source.clone(),
            chosen: None,
            readonly: true,
        })
    }
}
/// Never deserialized from the renderer or a model.
#[derive(Clone)]
pub struct Operation {
    step: Step,
    order: OrderContext,
    source: WindowSource,
    chosen: Option<(Selection, Option<[u8; 32]>)>,
    readonly: bool,
}
impl Operation {
    #[cfg(windows)]
    pub(crate) fn stamp(&self) -> mika_core::work_order::Stamp {
        self.order.stamp
    }
    #[cfg(windows)]
    pub(crate) fn expected(&self) -> DemoStep {
        self.step.expected
    }
    pub fn window(&self) -> u64 {
        self.source.id.handle
    }
    pub fn live(&self) -> bool {
        check_scope(
            &self.order,
            &self.source,
            self.step.expected.target == Target::Search,
        )
        .is_ok()
    }
    pub fn writes(&self) -> bool {
        !self.readonly && self.chosen.is_some() && !self.step.manual()
    }
}
pub struct Scan {
    op: Operation,
    controls: Vec<Control>,
    found: Match,
}
impl Scan {
    pub fn found(&self) -> &Match {
        &self.found
    }
    pub fn region(&self, key: u64) -> Option<[i32; 4]> {
        self.controls
            .iter()
            .find(|c| c.key == key)
            .map(|c| c.region)
    }
    pub fn choose(&self, key: u64) -> Result<Picked, Error> {
        let offered = match &self.found {
            Match::Missing => false,
            Match::Exact(k) => *k == key,
            Match::Choose(keys) => keys.contains(&key),
        };
        if !offered {
            return Err(Error::Choice);
        }
        let selection = self.op.step.locator.select(
            &self.op.order,
            &self.op.source,
            &self.controls,
            false,
            key,
        )?;
        Ok(Picked {
            step: self.op.step.clone(),
            order: self.op.order.clone(),
            source: self.op.source.clone(),
            selection,
            replace: None,
        })
    }
}
#[derive(Clone)]
pub struct Picked {
    step: Step,
    order: OrderContext,
    source: WindowSource,
    selection: Selection,
    replace: Option<[u8; 32]>,
}
impl Picked {
    pub fn selection(&self) -> &Selection {
        &self.selection
    }
    pub fn apply(&self) -> Operation {
        Operation {
            step: self.step.clone(),
            order: self.order.clone(),
            source: self.source.clone(),
            chosen: Some((self.selection.clone(), self.replace)),
            readonly: false,
        }
    }
    pub fn verify(&self) -> Operation {
        Operation {
            readonly: true,
            ..self.apply()
        }
    }
}
pub enum Reply {
    Found(Box<Scan>),
    /// Keep this capability only until the owner answers for the same field.
    Occupied(Box<Picked>),
    Manual,
    /// The worker rejected an obsolete selection before invoking a provider.
    Rescan,
    Already,
    Applied,
    /// No automatic retry. Verify with a separate, read-only operation.
    Uncertain,
}
