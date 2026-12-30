//! A live desktop run has a deliberately typed, bounded shape. There is
//! no fall-through from unhandled graph edges to arbitrary UI operations.
use super::*;
use mika_core::{
    demo::{typed_step, Role},
    flow::{validate_flow, Job, Kind, Op},
};
use std::collections::BTreeSet;

pub struct Plan {
    flow: FlowV1,
    nodes: Vec<String>,
    values: BTreeSet<String>,
    windows: BTreeSet<String>,
}
impl Plan {
    pub fn new(flow: &FlowV1) -> Result<Self, Error> {
        validate_flow(flow).map_err(|_| Error::Input)?;
        let mut nodes = Vec::new();
        let mut values = BTreeSet::new();
        let mut windows = BTreeSet::new();
        let mut slots = BTreeMap::new();
        let mut at = flow.first.as_str();
        for _ in 0..flow.nodes.len() {
            let node = flow.node(at).ok_or(Error::Input)?;
            if node.fallback != "stop" || nodes.iter().any(|n| n == at) {
                return Err(Error::Input);
            }
            at = &node.next;
            match &node.op {
                Op::Element {
                    step,
                    window,
                    value,
                    ..
                } => {
                    if typed_step(step.slot, step.role, step.action, step.target) != Some(*step)
                        || step.target == Target::Unknown
                        || slots.insert(step.slot, window).is_some_and(|v| v != window)
                    {
                        return Err(Error::Input);
                    }
                    windows.insert(window.clone());
                    if let Some(id) = value {
                        values.insert(id.clone());
                    }
                    if step.action == Action::Toggle {
                        values.insert(node.id.clone());
                    }
                    nodes.push(node.id.clone());
                }
                Op::Do {
                    job: Job::Present,
                    args,
                } if args.is_empty() && at == "end" => {}
                _ => return Err(Error::Input),
            }
        }
        if nodes.is_empty()
            || at != "end"
            || slots.len() != windows.len()
            || flow.params.iter().any(|p| match p.kind {
                Kind::Window => !windows.contains(&p.id),
                Kind::Text | Kind::Month => !values.contains(&p.id),
                _ => true,
            })
        {
            return Err(Error::Input);
        }
        Ok(Self {
            flow: flow.clone(),
            nodes,
            values,
            windows,
        })
    }
    pub fn windows(&self) -> &BTreeSet<String> {
        &self.windows
    }
    pub fn bind(&self, inputs: BTreeMap<String, String>) -> Result<Vec<Step>, Error> {
        if self.values.iter().ne(inputs.keys()) {
            return Err(Error::Input);
        }
        self.nodes
            .iter()
            .map(|id| {
                let Op::Element {
                    step,
                    window,
                    value,
                    ..
                } = &self.flow.node(id).ok_or(Error::Input)?.op
                else {
                    return Err(Error::Input);
                };
                let text = value
                    .as_ref()
                    .and_then(|v| inputs.get(v))
                    .map(String::as_str);
                let m = if step.target == Target::Month {
                    let s = text.ok_or(Error::Input)?;
                    Some(
                        s.parse::<u8>()
                            .ok()
                            .filter(|v| (1..=12).contains(v) && v.to_string() == s)
                            .ok_or(Error::Input)?,
                    )
                } else {
                    None
                };
                let locator = Locator::from_node(&self.flow, id, m)?;
                let intent = match step.action {
                    Action::Fill => {
                        let s = text.ok_or(Error::Input)?;
                        if !valid_text(s) || step.target == Target::FileName && !safe_name(s) {
                            return Err(Error::Input);
                        }
                        if step.role == Role::Edit
                            && matches!(
                                step.target,
                                Target::FileName | Target::Month | Target::Search | Target::Filter
                            )
                        {
                            Intent::Text(s.into())
                        } else {
                            Intent::Handoff
                        }
                    }
                    Action::Toggle => match inputs.get(id).map(String::as_str) {
                        Some("on") => Intent::Set(true),
                        Some("off") => Intent::Set(false),
                        _ => return Err(Error::Input),
                    },
                    Action::Choose => Intent::Select,
                    Action::Press => Intent::Handoff,
                    Action::Move => return Err(Error::Input),
                };
                Ok(Step {
                    id: id.clone(),
                    window: window.clone(),
                    expected: *step,
                    locator,
                    intent,
                })
            })
            .collect()
    }
}

pub(super) fn valid_text(s: &str) -> bool {
    !s.trim().is_empty() && s.encode_utf16().count()<=256 && !s.chars().any(|c|
        c.is_control() || matches!(c,'\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}'))
}
pub(super) fn safe_name(s: &str) -> bool {
    let base = s
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    !s.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        && !s.starts_with([' ', '.'])
        && !s.ends_with([' ', '.'])
        && s.encode_utf16().count() <= 255
        && !matches!(
            base.as_str(),
            "NUL" | "CON" | "PRN" | "AUX" | "CONIN$" | "CONOUT$" | "CLOCK$"
        )
        && !["COM", "LPT"].iter().any(|prefix| {
            base.strip_prefix(prefix).is_some_and(|suffix| {
                suffix.chars().count() == 1
                    && suffix.contains([
                        '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', '¹', '²', '³',
                    ])
            })
        })
}

pub fn month(label: &str) -> Option<u8> {
    let text = label.trim().to_lowercase();
    const MONTHS: [[&str; 2]; 12] = [
        ["январь", "january"],
        ["февраль", "february"],
        ["март", "march"],
        ["апрель", "april"],
        ["май", "may"],
        ["июнь", "june"],
        ["июль", "july"],
        ["август", "august"],
        ["сентябрь", "september"],
        ["октябрь", "october"],
        ["ноябрь", "november"],
        ["декабрь", "december"],
    ];
    MONTHS
        .iter()
        .position(|names| names.contains(&text.as_str()))
        .map(|i| i as u8 + 1)
}
