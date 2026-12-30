//! Parse structured evidence separately from the screen-sized text summary.
//! The owner of a run keeps immutable assertions and the version of each tree.
use crate::project_process::Transcript;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, sync::OnceLock};

#[cfg(test)]
mod tests;

pub const HOLD: &str = "hold_is_not_double";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Sample {
    pub id: String,
    pub events: String,
    pub expected: i64,
}

fn contract() -> &'static [Sample] {
    static CASES: OnceLock<Vec<Sample>> = OnceLock::new();
    CASES.get_or_init(|| {
        let cases: Vec<Sample> =
            serde_json::from_str(include_str!("../../../dev/fixtures/escape.json"))
                .expect("checked-in Esc contract");
        assert_eq!(cases.len(), 48);
        cases
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Before,
    Target,
    Full,
    Audit,
}

impl Phase {
    pub const ALL: [Self; 4] = [Self::Before, Self::Target, Self::Full, Self::Audit];

    pub fn filter(self) -> Option<String> {
        (self == Self::Target).then(|| HOLD.to_owned())
    }

    pub fn excludes(self) -> usize {
        if self == Self::Target {
            contract().len() - 1
        } else {
            0
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Regression {
    Held,
    Boundary,
}

impl Regression {
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Held => HOLD,
            Self::Boundary => "at_600",
        }
    }

    pub(crate) fn observed(self) -> i64 {
        match self {
            Self::Held => 65,
            Self::Boundary => -1,
        }
    }

    // A strict < 600 comparison affects every recording whose first
    // qualifying physical pair is exactly 600 ms apart, including offsets.
    pub(crate) fn affected(self, sample: &Sample) -> bool {
        if self == Self::Held {
            return sample.id == HOLD;
        }
        let mut held = false;
        let mut start = None;
        for token in sample.events.split_whitespace() {
            if token.starts_with('U') {
                held = false;
                continue;
            }
            if held {
                continue;
            }
            let Some(ms) = token.strip_prefix('D').and_then(|s| s.parse::<i64>().ok()) else {
                continue;
            };
            held = true;
            if ms == sample.expected {
                return start == ms.checked_sub(600);
            }
            start = Some(ms);
        }
        false
    }

    pub(crate) fn sample(self) -> &'static Sample {
        contract()
            .iter()
            .find(|s| s.id == self.id())
            .expect("reviewed regression")
    }

    pub(crate) fn required(self, phase: Phase) -> &'static [Sample] {
        if phase == Phase::Target {
            std::slice::from_ref(self.sample())
        } else {
            required(phase)
        }
    }

    pub(crate) fn filter(self, phase: Phase) -> Option<String> {
        (phase == Phase::Target).then(|| self.id().to_owned())
    }

    pub(crate) fn parse(self, text: &str, phase: Phase) -> Parsed {
        parse_rust_cases(text, self.required(phase), phase.excludes())
    }
}

pub fn required(phase: Phase) -> &'static [Sample] {
    match phase {
        Phase::Before | Phase::Full => contract(),
        Phase::Target => Regression::Held.required(phase),
        Phase::Audit => {
            // Control inputs never in the public 48, nor copied into the
            // module under test. They run separately against a clean tree.
            static AUDIT: OnceLock<Vec<Sample>> = OnceLock::new();
            AUDIT.get_or_init(|| {
                [
                    ("repeat_after_virtual_up", "D41 u43 D61 U450 D480", 480),
                    ("release_after_repeat", "D290 D470 U550 D890", 890),
                    ("wide_hold", "D4294967285 D4294967301 U4294967700", -1),
                    ("wide_outside", "D4294967333 U4294967340 D4294967934", -1),
                ]
                .into_iter()
                .map(|(id, events, expected)| Sample {
                    id: id.into(),
                    events: events.into(),
                    expected,
                })
                .collect()
            })
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CaseState {
    Passed,
    Failed,
    Ignored,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CaseResult {
    pub id: String,
    pub state: CaseState,
    pub actual: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CommandLog {
    pub folder: String,
    pub program: String,
    pub args: Vec<String>,
    pub transcript: Transcript,
}

#[derive(Debug, Clone, Serialize)]
pub struct TestResult {
    #[serde(skip)]
    pub(crate) libtest: bool,
    #[serde(skip)]
    pub(crate) regression: Regression,
    pub phase: Phase,
    pub version: String,
    pub suite: String,
    pub filter: Option<String>,
    pub filtered: usize,
    pub exit: Option<i32>,
    pub report_complete: bool,
    pub cases: Vec<CaseResult>,
    pub log: Vec<CommandLog>,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Verified,
    AlreadyPassing,
    NotReproduced,
    Changed,
    SuiteChanged,
    Incomplete,
    Failed,
    Unstable,
    Cancelled,
    TimedOut,
    Unconfirmed,
    Runtime,
    ToolChanged,
}

#[derive(Default)]
pub(crate) struct Parsed {
    pub cases: Vec<CaseResult>,
    pub filtered: usize,
    pub complete: bool,
}

fn all_present(expected: &[Sample], cases: &[CaseResult]) -> bool {
    let mut seen = BTreeSet::new();
    cases.len() == expected.len()
        && cases
            .iter()
            .all(|c| seen.insert(&c.id) && expected.iter().any(|s| s.id == c.id))
}

pub(crate) fn parse_rust_cases(text: &str, inputs: &[Sample], excluded: usize) -> Parsed {
    let mut parsed = Parsed::default();
    let mut header = None;
    let mut footer = None;
    let mut matching = None;
    for line in text.lines().map(str::trim) {
        if !line.is_empty() && footer.is_some() {
            return parsed;
        }
        if let Some(n) = line.strip_prefix("running ") {
            if header.is_some() {
                return parsed;
            }
            header = n
                .strip_suffix(" tests")
                .or_else(|| n.strip_suffix(" test"))
                .and_then(|n| n.parse::<usize>().ok());
            if header.is_none() {
                return parsed;
            }
        } else if let Some(s) = line.strip_prefix("test result: ") {
            if header.is_none() || footer.replace(s).is_some() {
                return parsed;
            }
        } else if let Some(row) = line.strip_prefix("test ") {
            let Some((id, status)) = row.split_once(" ... ") else {
                return parsed;
            };
            let state = match status {
                "ok" => CaseState::Passed,
                "FAILED" => CaseState::Failed,
                s if s.starts_with("ignored") => CaseState::Ignored,
                _ => return parsed,
            };
            if header.is_none() || parsed.cases.len() >= inputs.len() {
                return parsed;
            }
            parsed.cases.push(CaseResult {
                id: id.into(),
                state,
                actual: None,
            });
        } else if let Some(id) = line
            .strip_prefix("---- ")
            .and_then(|s| s.strip_suffix(" stdout ----"))
        {
            if matching.is_some() {
                return parsed;
            }
            matching = parsed.cases.iter().position(|case| {
                case.id == id && case.state == CaseState::Failed && case.actual.is_none()
            });
            if matching.is_none() {
                return parsed;
            }
        } else if let Some(index) = matching {
            let case = &mut parsed.cases[index];
            if let Some(value) = line.strip_prefix("left: ") {
                if case.actual.is_some() {
                    return parsed;
                }
                case.actual = value.trim().parse().ok();
                if case.actual.is_none() {
                    return parsed;
                }
            } else if let Some(value) = line.strip_prefix("right: ") {
                let expected = inputs.iter().find(|s| s.id == case.id).map(|s| s.expected);
                if expected.is_none()
                    || expected != value.trim().parse().ok()
                    || case.actual.is_none()
                    || case.actual == expected
                {
                    return parsed;
                }
                matching = None;
            }
        }
    }
    if matching.is_some()
        || parsed
            .cases
            .iter()
            .any(|c| c.state == CaseState::Failed && c.actual.is_none())
    {
        return parsed;
    }
    if !all_present(inputs, &parsed.cases) || header != Some(parsed.cases.len()) {
        return parsed;
    }
    let count = |state| parsed.cases.iter().filter(|c| c.state == state).count();
    let passed = count(CaseState::Passed);
    let failed = count(CaseState::Failed);
    let ignored = count(CaseState::Ignored);
    let status = if failed == 0 { "ok" } else { "FAILED" };
    let Some((summary, time)) = footer.and_then(|s| s.split_once("; finished in ")) else {
        return parsed;
    };
    if !time.strip_suffix('s').is_some_and(|s| {
        s.chars().all(|c| c.is_ascii_digit() || c == '.')
            && s.parse::<f64>().is_ok_and(f64::is_finite)
    }) {
        return parsed;
    }
    let Some((counts, filter)) = summary.rsplit_once("; ") else {
        return parsed;
    };
    let Some(filtered) = filter
        .strip_suffix(" filtered out")
        .and_then(|n| n.parse().ok())
    else {
        return parsed;
    };
    parsed.filtered = filtered;
    parsed.complete = counts
        == format!("{status}. {passed} passed; {failed} failed; {ignored} ignored; 0 measured")
        && filtered == excluded
        && ignored == 0;
    parsed
}

/// Numeric programs print one indexed observation per input. Verdicts
/// and expected values come exclusively from the independent Rust reader.
pub(crate) fn parse_values(text: &str, phase: Phase) -> Parsed {
    let mut parsed = Parsed {
        filtered: phase.excludes(),
        ..Parsed::default()
    };
    let inputs = required(phase);
    for (i, line) in text.lines().enumerate() {
        let Some(s) = inputs.get(i) else {
            return parsed;
        };
        let Some((index, actual)) = line.split_once('\t') else {
            return parsed;
        };
        if index.parse::<usize>() != Ok(i) {
            return parsed;
        }
        let Ok(observed) = actual.parse() else {
            return parsed;
        };
        let state = if observed == s.expected {
            CaseState::Passed
        } else {
            CaseState::Failed
        };
        parsed.cases.push(CaseResult {
            id: s.id.clone(),
            state,
            actual: Some(observed),
        });
    }
    parsed.complete = parsed.cases.len() == inputs.len();
    parsed
}

impl TestResult {
    pub fn failed(&self) -> usize {
        self.cases
            .iter()
            .filter(|c| c.state == CaseState::Failed)
            .count()
    }
    pub fn passed(&self) -> usize {
        self.cases
            .iter()
            .filter(|c| c.state == CaseState::Passed)
            .count()
    }

    pub(crate) fn complete(&self) -> bool {
        let Some((run, setup)) = self.log.split_last() else {
            return false;
        };
        if !run.transcript.evidence()
            || setup
                .iter()
                .any(|l| !l.transcript.evidence() || l.transcript.exit != Some(0))
        {
            return false;
        }
        let parsed = if self.libtest {
            self.regression.parse(&run.transcript.stdout, self.phase)
        } else {
            parse_values(&run.transcript.stdout, self.phase)
        };
        let expected_exit = if self.libtest && self.failed() > 0 {
            101
        } else {
            0
        };
        self.report_complete
            && parsed.complete
            && parsed.filtered == self.filtered
            && parsed.cases == self.cases
            && self.exit == Some(expected_exit)
            && self.exit == run.transcript.exit
            && all_present(self.regression.required(self.phase), &self.cases)
            && self.filter == self.regression.filter(self.phase)
            && self.filtered == self.phase.excludes()
            && self.cases.iter().all(|c| {
                c.state != CaseState::Ignored
                    && c.actual.is_none_or(|actual| {
                        self.regression.required(self.phase).iter().any(|s| {
                            s.id == c.id && (s.expected == actual) == (c.state == CaseState::Passed)
                        })
                    })
            })
    }

    pub fn baseline(&self) -> Option<Verdict> {
        if self.phase != Phase::Before || !self.complete() {
            return Some(Verdict::Incomplete);
        }
        if self.failed() == 0 && self.exit == Some(0) {
            return Some(Verdict::AlreadyPassing);
        }
        if !contract().iter().all(|sample| {
            self.cases.iter().any(|case| {
                case.id == sample.id
                    && if self.regression.affected(sample) {
                        case.state == CaseState::Failed
                            && case.actual == Some(self.regression.observed())
                    } else {
                        case.state == CaseState::Passed
                    }
            })
        }) {
            return Some(Verdict::NotReproduced);
        }
        None
    }
}

pub fn review_patch(
    before: &str,
    current: &str,
    after: &str,
    suite: &str,
    tests: &[TestResult],
) -> Verdict {
    if before.is_empty() || after.is_empty() || suite.is_empty() {
        return Verdict::Incomplete;
    }
    if before != current
        || before == after
        || tests.iter().any(|t| {
            t.version
                != if t.phase == Phase::Before {
                    before
                } else {
                    after
                }
        })
    {
        return Verdict::Changed;
    }
    if tests
        .iter()
        .any(|t| t.suite != suite || t.regression != tests[0].regression)
    {
        return Verdict::SuiteChanged;
    }
    for (i, test) in tests.iter().enumerate() {
        if tests[..i].iter().any(|prior| {
            prior.phase == test.phase && (prior.exit != test.exit || prior.cases != test.cases)
        }) {
            return Verdict::Unstable;
        }
    }
    if !tests.iter().map(|t| t.phase).eq(Phase::ALL) {
        return Verdict::Incomplete;
    }
    if let Some(verdict) = tests[0].baseline() {
        return verdict;
    }
    for test in &tests[1..] {
        if test.failed() > 0 || test.exit.is_some_and(|c| c != 0) {
            return Verdict::Failed;
        }
        if !test.complete() {
            return Verdict::Incomplete;
        }
    }
    Verdict::Verified
}
