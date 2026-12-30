//! An element match is only a locator. A fresh task, a live window grant,
//! and a separate operation policy are required before each actual effect.
use crate::{
    control::{ActionKind, Admission},
    demo::{self, Action, DemoStep, Role, Target},
    flow::{FlowV1, Library, Op, Version},
    work_order::{OrderContext, WindowSource},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
#[cfg(test)]
mod tests;

/// Optional, app-specific tie breaker. No HWND, screen position, title or
/// user text may enter a definition. A digest is never permission to act.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub struct Anchor([u8; 32]);
impl Anchor {
    pub fn new(process: &str, accessible_id: &str, role: Role, target: Target) -> Option<Self> {
        if process.trim().is_empty()
            || accessible_id.trim().is_empty()
            || accessible_id.len() > 256
            || accessible_id.chars().any(char::is_control)
            || target == Target::Unknown
        {
            return None;
        }
        let key = serde_json::to_vec(&(
            "mika.uia.1",
            process.to_lowercase(),
            accessible_id,
            role,
            target,
        ))
        .ok()?;
        Some(Self(Sha256::digest(key).into()))
    }
}
#[derive(Clone, PartialEq, Eq)]
pub struct Control {
    /// Session-local key observed by the native UIA worker.
    pub key: u64,
    pub role: Role,
    pub target: Target,
    pub month: Option<u8>,
    pub enabled: bool,
    pub visible: bool,
    pub protected: bool,
    /// Only for explaining a choice on screen, never used for action or equality.
    pub region: [i32; 4],
    pub anchor: Option<Anchor>,
}
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Error {
    Window,
    Stale,
    Input,
    Incomplete,
    Choice,
    Consent,
    Unstable,
    Stopped,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Match {
    Missing,
    Exact(u64),
    Choose(Vec<u64>),
}
#[derive(Clone)]
pub struct Locator {
    id: String,
    op: Op,
    step: DemoStep,
    month: Option<u8>,
    anchor: Option<Anchor>,
}
#[derive(Clone)]
pub struct Selection {
    order: OrderContext,
    expected: WindowSource,
    locator: Locator,
    chosen: Control,
    unique: bool,
    automatic: bool,
}
pub fn check_scope(order: &OrderContext, source: &WindowSource, search: bool) -> Result<(), Error> {
    let stamp = order.stamp;
    let kind = if search {
        ActionKind::Search(source.id)
    } else {
        ActionKind::Window(source.id)
    };
    if order.orders.admit(stamp.task_id, stamp.epoch, kind) != Admission::Allowed
        || !order
            .orders
            .source(stamp, source.id.handle)
            .is_some_and(|s| demo::same_source(&s, source))
    {
        return Err(Error::Window);
    }
    Ok(())
}
impl Locator {
    pub fn from_node(flow: &FlowV1, id: &str, month: Option<u8>) -> Result<Self, Error> {
        let op = &flow.node(id).ok_or(Error::Input)?.op;
        let Op::Element { step, anchor, .. } = op else {
            return Err(Error::Input);
        };
        if demo::typed_step(step.slot, step.role, step.action, step.target) != Some(*step)
            || step.target == Target::Unknown
            || flow.no_search && step.target == Target::Search
            || (step.target == Target::Month) != month.is_some()
            || month.is_some_and(|m| !(1..=12).contains(&m))
        {
            return Err(Error::Input);
        }
        Ok(Self {
            id: id.into(),
            op: op.clone(),
            step: *step,
            month,
            anchor: *anchor,
        })
    }
    fn compatible(&self, c: &Control) -> bool {
        c.key > 0
            && c.enabled
            && c.visible
            && !c.protected
            && c.role == self.step.role
            && c.target == self.step.target
            && (self.month.is_none() || self.step.action == Action::Fill || self.month == c.month)
    }
    fn filtered<'a>(
        &self,
        order: &OrderContext,
        source: &WindowSource,
        controls: &'a [Control],
        cut: bool,
    ) -> Result<Vec<&'a Control>, Error> {
        check_scope(order, source, self.step.target == Target::Search)?;
        if cut || controls.len() > 256 {
            return Err(Error::Incomplete);
        }
        let mut keys = BTreeSet::new();
        let mut out = vec![];
        for c in controls.iter().filter(|c| self.compatible(c)) {
            if !keys.insert(c.key) {
                return Err(Error::Incomplete);
            }
            out.push(c)
        }
        Ok(out)
    }
    pub fn find(
        &self,
        order: &OrderContext,
        source: &WindowSource,
        controls: &[Control],
        cut: bool,
    ) -> Result<Match, Error> {
        let rows = self.filtered(order, source, controls, cut)?;
        if rows.is_empty() {
            return Ok(Match::Missing);
        }
        let mut direct = rows
            .iter()
            .filter(|c| self.anchor.is_none() || c.anchor == self.anchor);
        if let (Some(item), None) = (direct.next(), direct.next()) {
            return Ok(Match::Exact(item.key));
        }
        Ok(Match::Choose(rows.into_iter().map(|c| c.key).collect()))
    }
    pub fn select(
        &self,
        order: &OrderContext,
        source: &WindowSource,
        controls: &[Control],
        cut: bool,
        key: u64,
    ) -> Result<Selection, Error> {
        let rows = self.filtered(order, source, controls, cut)?;
        let chosen = rows
            .iter()
            .copied()
            .find(|v| v.key == key)
            .ok_or(Error::Choice)?;
        let unique = chosen.anchor.is_some()
            && rows.iter().filter(|v| v.anchor == chosen.anchor).count() == 1;
        Ok(Selection {
            order: order.clone(),
            expected: source.clone(),
            locator: self.clone(),
            chosen: chosen.clone(),
            unique,
            automatic: self.find(order, source, controls, cut)? == Match::Exact(key),
        })
    }
}

impl Selection {
    pub fn id(&self) -> u64 {
        self.chosen.key
    }
    pub fn check(
        &self,
        order: &OrderContext,
        source: &WindowSource,
        controls: &[Control],
        cut: bool,
    ) -> Result<(), Error> {
        if !order.same_order(&self.order) || !demo::same_source(&self.expected, source) {
            return Err(Error::Window);
        }
        let fresh = self
            .locator
            .select(order, source, controls, cut, self.chosen.key)?;
        if self.chosen.anchor != fresh.chosen.anchor
            || self.chosen.month != fresh.chosen.month
            || self.automatic && !fresh.automatic
            || self.unique && !fresh.unique
        {
            return Err(Error::Stale);
        }
        Ok(())
    }
    pub fn can_remember(&self) -> bool {
        self.unique && self.chosen.anchor != self.locator.anchor
    }
    /// Only a separate explicit choice may create a new definition. An old
    /// version stays immutable, including all its child version references.
    pub fn remember(
        &self,
        book: &Library<'_>,
        version: Version,
        consent: bool,
    ) -> Result<Version, Error> {
        if !consent {
            return Err(Error::Consent);
        }
        if !self.can_remember() {
            return Err(Error::Unstable);
        }
        check_scope(
            &self.order,
            &self.expected,
            self.locator.step.target == Target::Search,
        )?;
        let mut flow = book.read(version).map_err(|_| Error::Stale)?;
        let node = flow
            .nodes
            .iter_mut()
            .find(|n| n.id == self.locator.id && n.op == self.locator.op)
            .ok_or(Error::Stale)?;
        let Op::Element { anchor, .. } = &mut node.op else {
            return Err(Error::Stale);
        };
        *anchor = self.chosen.anchor;
        if !self.order.is_live() {
            return Err(Error::Stopped);
        }
        book.save(Some(version), &flow).map_err(|_| Error::Stale)
    }
}
