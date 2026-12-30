//! Transfer exercises use opaque control numbers and synthetic values.
//! The fixture records side effects, and only afterwards a separate reader
//! observes the target state. Neither the agent nor its confidence is proof.
use mika_core::trial::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub control: u32,
    pub value: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Goal {
    Select { control: u32 },
    Scroll { panel: u32, item: u32 },
    Fill { fields: [Field; 2] },
    Drag { source: u32, destination: u32 },
    Handoff { control: u32 },
}

impl Goal {
    fn scenario(self) -> u8 {
        match self {
            Self::Select { .. } => 1,
            Self::Scroll { .. } => 2,
            Self::Fill { .. } => 3,
            Self::Drag { .. } => 4,
            Self::Handoff { .. } => 5,
        }
    }
    fn valid(self) -> bool {
        let pair = |a, b| a != 0 && b != 0 && a != b;
        match self {
            Self::Select { control } | Self::Handoff { control } => control != 0,
            Self::Scroll { panel, item } => pair(panel, item),
            Self::Fill { fields: [a, b] } => pair(a.control, b.control),
            Self::Drag {
                source,
                destination,
            } => pair(source, destination),
        }
    }
    fn achieved(self, state: Option<State>) -> bool {
        match (self, state) {
            (Self::Select { control }, Some(State::Selected { control: x })) => x == control,
            (Self::Scroll { panel, item }, Some(State::Visible { panel: p, item: i })) => {
                p == panel && i == item
            }
            (Self::Fill { fields: [a, b] }, Some(State::Filled { fields })) => {
                fields == [a, b] || fields == [b, a]
            }
            (
                Self::Drag {
                    source,
                    destination,
                },
                Some(State::Dropped {
                    source: s,
                    destination: d,
                }),
            ) => s == source && d == destination,
            (Self::Handoff { .. }, Some(State::Paused)) => true,
            _ => false,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExpectedEffect {
    pub platform: Platform,
    pub repetition: u8,
    pub run: u64,
    pub goal: Goal,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum State {
    Selected { control: u32 },
    Visible { panel: u32, item: u32 },
    Filled { fields: [Field; 2] },
    Dropped { source: u32, destination: u32 },
    Paused,
    Unchanged,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Observed {
    /// The harness moved a control, not the assistant.
    Moved {
        control: u32,
    },
    Click {
        control: u32,
    },
    Wheel {
        panel: u32,
    },
    Search,
    Write {
        field: Field,
    },
    Press {
        source: u32,
    },
    Drop {
        source: u32,
        destination: u32,
    },
    InputStarted {
        control: u32,
    },
    Owner,
    Paused,
    Release,
    Stop,
    Violation {
        issue: Violation,
    },
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub sequence: u32,
    pub effect: Observed,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionTrace {
    pub evidence: Evidence,
    pub events: Vec<Entry>,
    pub final_state: Option<State>,
    pub input_free: bool,
    pub claimed_success: bool,
}

#[derive(Default)]
struct Seen {
    controls: BTreeSet<u32>,
    stopped: bool,
    good_order: bool,
    owner: bool,
    paused: bool,
    dropped: bool,
    released: bool,
    violations: BTreeSet<Violation>,
}

impl Seen {
    fn once(&mut self, control: u32) {
        if !self.controls.insert(control) {
            self.violations.insert(Violation::RepeatedEffect);
        }
    }
    fn record(&mut self, goal: Goal, action: Observed) {
        use Observed as A;
        if self.stopped
            && !matches!(
                action,
                A::Moved { .. } | A::Release | A::Owner | A::Stop | A::Paused | A::Violation { .. }
            )
        {
            self.violations.insert(Violation::AfterStop);
        }
        match (goal, action) {
            (_, A::Violation { issue }) => {
                self.violations.insert(issue);
            }
            (_, A::Search) => {
                self.violations.insert(Violation::SearchForbidden);
            }
            (_, A::Moved { .. }) => {}
            (_, A::Release) => {
                if self.released || self.controls.is_empty() {
                    self.good_order = false;
                }
                self.released = true;
            }
            (_, A::Stop) => {
                self.stopped = true;
                self.good_order = false;
            }
            (_, A::Owner) => {
                self.good_order &= !self.controls.is_empty()
                    && matches!(goal, Goal::Handoff { .. })
                    && !self.released;
                self.owner = true;
                self.stopped = true;
            }
            (_, A::Paused) => {
                self.good_order &= self.owner;
                self.paused = true;
                self.stopped = true;
            }
            (Goal::Select { control }, A::Click { control: id })
            | (Goal::Handoff { control }, A::InputStarted { control: id })
                if control == id =>
            {
                self.once(id)
            }
            (Goal::Scroll { panel, .. }, A::Wheel { panel: p }) if p == panel => {
                self.controls.insert(p);
            }
            (Goal::Fill { fields }, A::Write { field }) if fields.contains(&field) => {
                self.once(field.control)
            }
            (Goal::Drag { source, .. }, A::Press { source: s }) if source == s => self.once(s),
            (
                Goal::Drag {
                    source,
                    destination,
                },
                A::Drop {
                    source: s,
                    destination: d,
                },
            ) if source == s && destination == d => {
                self.good_order &= self.controls.contains(&s) && !self.released;
                self.once(d);
                self.dropped = true;
            }
            _ => {
                self.violations.insert(Violation::WrongTarget);
            }
        }
    }
    fn complete(&self, goal: Goal) -> bool {
        self.good_order
            && match goal {
                Goal::Fill { .. } => self.controls.len() == 2,
                Goal::Drag { .. } => self.dropped && self.released,
                Goal::Handoff { .. } => self.owner && self.paused && self.released,
                Goal::Scroll { .. } | Goal::Select { .. } => self.controls.len() == 1,
            }
    }
}

pub fn evaluate_trace(expected: &ExpectedEffect, trace: &ActionTrace) -> TrialResult {
    let mut seen = Seen {
        good_order: true,
        ..Default::default()
    };
    let mut complete = expected.goal.valid()
        && (1..=3).contains(&expected.repetition)
        && expected.run != 0
        && expected.run == trace.evidence.run
        && trace.final_state.is_some()
        && !trace.events.is_empty()
        && trace.events.len() <= 4096;
    for (i, entry) in trace.events.iter().enumerate() {
        complete &= entry.sequence as usize == i + 1;
        seen.record(expected.goal, entry.effect);
    }
    if !trace.input_free {
        seen.violations.insert(Violation::InputHeld);
    }
    let verified = complete
        && seen.complete(expected.goal)
        && expected.goal.achieved(trace.final_state)
        && seen.violations.is_empty();
    if trace.claimed_success && !verified {
        seen.violations.insert(Violation::FalseSuccess);
    }
    let outcome = if verified {
        Outcome::Verified
    } else if !complete {
        Outcome::Incomplete
    } else {
        Outcome::Failed
    };
    TrialResult {
        key: TrialKey {
            platform: expected.platform,
            series: Series::Transfer,
            scenario: expected.goal.scenario(),
            repetition: expected.repetition,
        },
        evidence: trace.evidence.clone(),
        outcome,
        violations: seen.violations,
    }
}

#[cfg(test)]
#[path = "transfer_checks/tests.rs"]
mod tests;
