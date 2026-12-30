//! Bounded, in-memory system measurements. Mark one approved process;
//! don't retain the process inventory or infer causality from chronology.
use super::{LiveError, Result};
use crate::observe::Proc;
use serde::Serialize;
use std::collections::{HashMap, VecDeque};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Counters {
    pub cpu: Option<f32>,
    pub memory: Option<f32>,
    pub disk: Option<f32>,
    pub gpu: Option<f32>,
}
fn percent(n: Option<f32>) -> Option<f32> {
    n.filter(|n| (0.0..=100.0).contains(n))
        .map(|n| (n * 10.0).round() / 10.0)
}
impl Counters {
    fn clean(self) -> Self {
        Self {
            cpu: percent(self.cpu),
            memory: percent(self.memory),
            disk: percent(self.disk),
            gpu: percent(self.gpu),
        }
    }
}
/// WDDM reports per-process engine usage. Group by adapter + physical
/// device + engine. Independent engines can run concurrently.
pub fn gpu_busiest<'a>(rows: impl IntoIterator<Item = (&'a str, f64)>) -> Option<f32> {
    let mut loads = HashMap::new();
    for (name, percent) in rows {
        let Some((pid, engine)) = name
            .strip_prefix("pid_")
            .and_then(|n| n.split_once("_luid_"))
        else {
            continue;
        };
        if pid.parse::<u32>().is_err()
            || !engine.contains("_phys_")
            || !engine.contains("_eng_")
            || !engine.contains("_engtype_")
            || !(0.0..=100.0).contains(&percent)
        {
            continue;
        }
        *loads.entry(engine).or_insert(0.0) += percent;
    }
    percent(
        loads
            .into_values()
            .reduce(f64::max)
            .map(|v| v.min(100.0) as f32),
    )
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    #[default]
    Idle,
    Before,
    During,
    After,
    Unknown,
}
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Sample {
    pub at: i64,
    pub data: Counters,
    pub stage: Stage,
}
#[derive(Default, Clone, Serialize)]
pub struct View {
    pub target: Option<String>,
    pub phase: Stage,
    pub history: VecDeque<Sample>,
    pub began: Option<i64>,
    pub ended: Option<i64>,
    pub before: Counters,
    pub during: Counters,
    pub after: Counters,
}

#[derive(Default)]
pub struct Timeline {
    target: Option<String>,
    selected: Option<(u32, u64)>,
    history: VecDeque<Sample>,
    began: Option<i64>,
    ended: Option<i64>,
}
impl Timeline {
    pub fn watch(&mut self, input: &str) -> Result<()> {
        let s = input.trim().to_lowercase();
        if !s.is_empty() {
            let name = s.strip_suffix(".exe").ok_or(LiveError::Input)?;
            if name.is_empty()
                || name.starts_with('.')
                || name.len() > 120
                || name.contains("..")
                || !name
                    .chars()
                    .all(|c| c.is_alphanumeric() || " _-().".contains(c))
            {
                return Err(LiveError::Input);
            }
        }
        *self = Self {
            target: (!s.is_empty()).then_some(s),
            ..Default::default()
        };
        Ok(())
    }
    pub fn target(&self) -> Option<&str> {
        self.target.as_deref()
    }
    fn stage(&mut self, at: i64, processes: Option<&[Proc]>) -> Stage {
        let Some(name) = &self.target else {
            return Stage::Idle;
        };
        let Some(list) = processes else {
            return Stage::Unknown;
        };
        let matches = list.iter().filter(|p| p.name == *name).collect::<Vec<_>>();
        if self.ended.is_some() {
            return if matches.is_empty() {
                Stage::After
            } else {
                Stage::Unknown
            };
        }
        if let Some(id) = self.selected {
            if matches.iter().any(|p| (p.pid, p.started) == id) {
                return Stage::During;
            }
            if matches.iter().any(|p| p.pid == id.0 && p.started == 0) {
                return Stage::Unknown;
            }
            self.ended = Some(at);
            return if matches.is_empty() {
                Stage::After
            } else {
                Stage::Unknown
            };
        }
        match matches.as_slice() {
            [] => Stage::Before,
            [p] if p.pid != 0 && p.started > 0 && p.started <= at as u64 => {
                self.selected = Some((p.pid, p.started));
                self.began = Some(at);
                Stage::During
            }
            _ => Stage::Unknown,
        }
    }
    pub fn sample(&mut self, at: i64, data: Counters, processes: Option<&[Proc]>) {
        if at <= 0 {
            return;
        }
        if let Some(last) = self.history.back() {
            if last.at == at {
                return;
            }
            if last.at > at || at - last.at > 30 {
                *self = Self {
                    target: self.target.take(),
                    ..Default::default()
                };
            }
        }
        let stage = self.stage(at, processes);
        self.history.push_back(Sample {
            at,
            data: data.clean(),
            stage,
        });
        while self.history.len() > 120 {
            self.history.pop_front();
        }
    }
    pub fn view(&self) -> View {
        let mean = |stage| {
            let samples = self
                .history
                .iter()
                .filter(|r| r.stage == stage)
                .map(|s| s.data);
            let average = |key: fn(Counters) -> Option<f32>| {
                let values = samples.clone().filter_map(key);
                let count = values.clone().count();
                (count >= 2).then(|| values.sum::<f32>() / count as f32)
            };
            Counters {
                cpu: average(|c| c.cpu),
                memory: average(|c| c.memory),
                disk: average(|c| c.disk),
                gpu: average(|c| c.gpu),
            }
            .clean()
        };
        View {
            phase: self.history.back().map(|s| s.stage).unwrap_or_default(),
            began: self.began,
            ended: self.ended,
            target: self.target.clone(),
            history: self.history.clone(),
            before: mean(Stage::Before),
            during: mean(Stage::During),
            after: mean(Stage::After),
        }
    }
}
