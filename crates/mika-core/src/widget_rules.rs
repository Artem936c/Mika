//! Rules operate on typed observations from the current local task. No
//! expression language and no execution hook exist in the simulator.
pub mod container;
use crate::widget_spec::personal::{Error, Field};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum When {
    Ready,
    Error,
    Above,
    Changed,
    Missing,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reaction {
    Mark,
    Hint,
    Speak,
    Offer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub enabled: bool,
    pub when: When,
    pub metric: Field,
    pub above: u32,
    pub reset: u32,
    pub hold: u32,
    pub reaction: Reaction,
}
impl Rule {
    pub fn new(when: When) -> Self {
        Self {
            enabled: true,
            when,
            metric: Field::Percent,
            above: 90,
            reset: 80,
            hold: if when == When::Missing { 30 } else { 0 },
            reaction: Reaction::Hint,
        }
    }
    pub fn valid(&self) -> bool {
        self.hold <= 86400
            && match self.when {
                When::Missing => self.hold > 0,
                When::Above => {
                    self.reset > 0
                        && self.reset < self.above
                        && match self.metric {
                            Field::Number | Field::Time => self.above <= 1_000_000_000,
                            Field::Percent
                            | Field::Cpu
                            | Field::Memory
                            | Field::Disk
                            | Field::Gpu => self.above < 100,
                            _ => false,
                        }
                }
                _ => true,
            }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Waiting,
    Running,
    Paused,
    Finished,
    Error,
}
#[derive(Default, Clone)]
pub struct Tick {
    at: u64,
    observed: bool,
    stage: Option<State>,
    proof: bool,
    values: BTreeMap<Field, u64>,
}
impl Tick {
    pub fn gap(at: u64) -> Self {
        Self {
            at,
            ..Self::default()
        }
    }
    pub fn at(at: u64) -> Self {
        Self {
            at,
            observed: true,
            ..Self::default()
        }
    }
    pub fn number(mut self, key: Field, value: u32) -> Self {
        self.values.insert(key, u64::from(value) * 10);
        self
    }
    pub fn percent(mut self, key: Field, value: f32) -> Self {
        if (0.0..=100.).contains(&value) {
            self.values.insert(key, (value * 10.).round() as u64);
        }
        self
    }
    pub fn stage(mut self, value: State) -> Self {
        self.stage = Some(value);
        self
    }
    /// Only a verified success from the source may mark a result as ready.
    pub fn verified(mut self) -> Self {
        self.proof = true;
        self
    }
    pub fn ready(&self) -> bool {
        self.observed && self.proof && self.stage == Some(State::Finished)
    }
}

#[derive(Default)]
pub struct Engine {
    rule: Option<Rule>,
    last: Option<u64>,
    observed: Option<u64>,
    stage: Option<State>,
    candidate: Option<u64>,
    latched: bool,
}
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Verdict {
    pub fired: bool,
    pub ready: bool,
}
impl Engine {
    fn clear(&mut self) {
        self.candidate = None;
        self.latched = false;
    }
    pub fn observe(&mut self, rule: &Rule, tick: &Tick) -> Verdict {
        let mut verdict = Verdict {
            ready: tick.ready(),
            fired: false,
        };
        if !rule.enabled || !rule.valid() {
            *self = Self::default();
            return verdict;
        }
        if self.rule != Some(*rule) {
            *self = Self {
                rule: Some(*rule),
                ..Self::default()
            };
        }
        let now = tick.at;
        if self.last.is_some_and(|prev| now <= prev) {
            return verdict;
        }
        // A gap or a suspended computer cannot supply the missing seconds
        // of a sustained threshold. A previous alert stays latched.
        if self.last.is_some_and(|prev| now - prev > 12) {
            self.candidate = None;
        }
        self.last = Some(now);
        if tick.observed {
            self.observed = Some(now)
        }
        if rule.when == When::Missing {
            if tick.observed {
                self.clear();
            } else if !self.latched
                && self
                    .observed
                    .is_some_and(|at| now - at >= u64::from(rule.hold))
            {
                self.latched = true;
                verdict.fired = true;
            }
            return verdict;
        }
        if !tick.observed {
            self.candidate = None;
            return verdict;
        }
        let active = match rule.when {
            When::Ready => tick.ready(),
            When::Error => tick.stage == Some(State::Error),
            When::Changed => {
                let Some(stage) = tick.stage else {
                    self.candidate = None;
                    return verdict;
                };
                if self.stage.replace(stage).is_some_and(|old| old != stage) {
                    self.clear();
                    self.candidate = Some(now);
                }
                self.candidate.is_some()
            }
            When::Above => {
                let Some(&n) = tick.values.get(&rule.metric) else {
                    self.candidate = None;
                    return verdict;
                };
                if self.latched {
                    if n < u64::from(rule.reset) * 10 {
                        self.clear()
                    }
                    return verdict;
                }
                n > u64::from(rule.above) * 10
            }
            When::Missing => unreachable!(),
        };
        if !active {
            self.clear();
            return verdict;
        }
        let start = *self.candidate.get_or_insert(now);
        if !self.latched && now - start >= u64::from(rule.hold) {
            self.latched = true;
            verdict.fired = true;
        }
        verdict
    }
}
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Preview {
    pub signals: Vec<usize>,
    pub ready: Vec<bool>,
    pub rows: usize,
}

pub fn simulate_rule(rule: &Rule, trace: &[Tick]) -> Result<Preview, Error> {
    if trace.len() > 18000 || !rule.valid() {
        return Err(Error::Invalid);
    }
    let mut out = Preview {
        signals: vec![],
        ready: vec![],
        rows: trace.len(),
    };
    let mut engine = Engine::default();
    for (i, tick) in trace.iter().enumerate() {
        let verdict = engine.observe(rule, tick);
        if verdict.fired {
            out.signals.push(i)
        }
        out.ready.push(verdict.ready);
    }
    Ok(out)
}
pub fn sample_trace(rule: &Rule) -> Vec<Tick> {
    let hold = u64::from(rule.hold.min(86_400));
    match rule.when {
        When::Above => {
            let metric = rule.metric;
            let mut rows = vec![Tick::at(0).number(metric, rule.above)];
            let value = rule.above.saturating_add(1);
            let limit = hold;
            for i in (0..limit).step_by(10) {
                rows.push(Tick::at(1 + i).number(metric, value))
            }
            rows.push(Tick::at(1 + limit).number(metric, value));
            rows.push(Tick::at(2 + limit).number(metric, value));
            rows.push(Tick::at(3 + limit).number(metric, rule.reset.saturating_sub(1)));
            rows
        }
        When::Missing => vec![
            Tick::gap(0),
            Tick::at(1),
            Tick::gap(hold + 1),
            Tick::gap(hold + 2),
            Tick::at(hold + 3),
        ],
        _ => {
            let mut rows = vec![Tick::at(0)
                .number(Field::Percent, 100)
                .stage(State::Running)];
            for i in (0..hold).step_by(10) {
                rows.push(Tick::at(i + 1).stage(State::Finished).verified());
            }
            rows.push(Tick::at(hold + 1).stage(State::Finished).verified());
            for i in (0..hold).step_by(10) {
                rows.push(Tick::at(hold + 2 + i).stage(State::Error));
            }
            rows.push(Tick::at(2 * hold + 2).stage(State::Error));
            rows.push(Tick::at(2 * hold + 3).stage(State::Error));
            rows
        }
    }
}
