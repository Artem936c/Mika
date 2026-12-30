//! Review exercise with a public Rust API, an unchanged consumer and a
//! generated counterexample. Every executable byte belongs to a known tree.
use crate::{
    document_probe::digest,
    project_commands::{Program, Runtime},
    project_examples::{exercise, normalized, rust_body, Diff, Lesson, Tree},
    project_profiles::{Language, Profile},
    project_review::{parse_rust_cases, CaseState, CommandLog, Phase, Regression, Sample},
    project_review_notes::{review_module, ReviewSheet},
    project_snapshot::{Overview, ProjectReviews, ProjectSnapshot, Reason},
};
use mika_core::work_order::WorkOrders;
use serde::Serialize;

#[cfg(test)]
mod tests;

pub(crate) const SOURCE: &str = "src/escape.rs";
const CLIENT: &str = "tests/client.rs";
const REGRESSION_TEST: &str = "tests/contract.rs";
const MODULE: &str = include_str!("project_examples/templates/escape.rs.in");
const OLD_GUIDE: &str = "# Esc\n\nModule: `src/gesture.rs`\n";
const CLIENT_CODE: &str = r#"use escape_demo::{first_stop, Gesture};

#[test]
fn public_client() {
    let stop: fn(&str) -> i64 = first_stop;
    let press: fn(&mut Gesture, u8, u64) -> bool = Gesture::press;
    let mut input = Gesture::default();
    assert!(!press(&mut input, b'D', 0));
    assert!(!press(&mut input, b'U', 150));
    assert!(press(&mut input, b'D', 599));
    assert_eq!(stop("D0 U150 D599"), 599);
    assert_eq!(stop("D0 U150 D601"), -1);
    assert_eq!(stop("D0 D65 D120 U400"), -1);
}
"#;

fn generated_test() -> String {
    let example = Regression::Boundary.sample();
    format!(
        r#"use escape_demo::{{first_stop, Gesture}};

#[test]
fn {id}() {{
    assert_eq!(first_stop({events:?}), {expected});
    let mut input = Gesture::default();
    assert!(!input.press(b'D', 0));
    assert!(!input.press(b'U', 150));
    assert!(input.press(b'D', {expected}));
}}
"#,
        id = example.id,
        events = example.events,
        expected = example.expected
    )
}

fn instructions() -> String {
    format!(
        r#"# Esc · 600 ms

Файл `src/escape.rs` экспортирует `first_stop` и `Gesture` через `src/lib.rs`.
Два физических нажатия с отпусканием ровно за 600 мс дают сигнал на 600 мс.
Повтор при удержании не считается. Учебные записи не влияют на клавиатуру.

The public API in `src/lib.rs` re-exports `first_stop` and `Gesture` from `src/escape.rs`.
Two physical presses 600 ms apart with a release produce a signal at 600 ms.
A held key counts once. All events are prerecorded.

## Проверка · Offline checks

Установи Rust 1.70 или новее с Cargo и системным линкером. Открой папку с Cargo.toml.
Use Rust 1.70 or newer, Cargo and a system linker. Start in the folder containing Cargo.toml.

```sh
cargo test --locked --offline --test client -- --test-threads=1
cargo test --locked --offline --test contract -- --test-threads=1
cargo test --locked --offline --test gestures -- --test-threads=1
```

Ожидается 1, 1 и 48 успешных проверок. Expected passing counts are 1, 1 and 48.
Пример · Example: `first_stop("{events}") == {n}`.
"#,
        events = Regression::Boundary.sample().events,
        n = Regression::Boundary.sample().expected
    )
}

pub(crate) fn review_kit() -> Tree {
    let mut tree = exercise(Language::Rust);
    let faulty = MODULE
        .replace("let previous =", "let p =")
        .replace("previous.is_some_and(", "p.is_some_and(")
        .replace("ms - t <= 600", "ms - t < 600");
    tree.0.insert(SOURCE.into(), faulty);
    tree.0.insert(CLIENT.into(), CLIENT_CODE.into());
    tree.0.insert("README.md".into(), OLD_GUIDE.into());
    tree
}

pub(crate) fn api(tree: &Tree) -> Vec<String> {
    ["src/lib.rs", SOURCE]
        .into_iter()
        .flat_map(|name| tree.0[name].trim_start_matches('\u{feff}').lines())
        .map(str::trim)
        .filter(|s| s.starts_with("pub "))
        .map(str::to_owned)
        .collect()
}

#[derive(Clone)]
pub(crate) struct ContractChange {
    pub reference: Tree,
    pub review: ReviewSheet,
}

pub(crate) fn recognize_contract(
    snapshot: &ProjectSnapshot,
    profile: &Profile,
) -> Result<Option<Lesson>, Reason> {
    if profile.language != Language::Rust {
        return Ok(None);
    }
    let prefix = if profile.directory.is_empty() {
        String::new()
    } else {
        format!("{}/", profile.directory)
    };
    let kit = review_kit();
    let mut before = Tree::default();
    let mut source_id = None;
    for row in snapshot
        .overview()
        .files
        .iter()
        .filter(|f| f.root == profile.root)
    {
        let Some(path) = row.path.strip_prefix(&prefix) else {
            continue;
        };
        let Some(expected) = kit.0.get(path) else {
            if path.ends_with(".md") || path == "LICENSE" {
                continue;
            }
            return Ok(None);
        };
        if row.active.bytes > 48 * 1024 {
            return Ok(None);
        }
        let Ok(text) = String::from_utf8(snapshot.read_file(row.id)?) else {
            return Ok(None);
        };
        let Some(clean) = normalized(&text) else {
            return Ok(None);
        };
        if path == SOURCE {
            if rust_body(&clean) != rust_body(expected) {
                return Ok(None);
            }
            source_id = Some(row.id);
        } else if clean != *expected {
            return Ok(None);
        }
        before.0.insert(path.into(), text);
    }
    if before.0.len() != kit.0.len() {
        return Ok(None);
    }
    let file = source_id.ok_or(Reason::Changed)?;
    let Some(review) = review_module(snapshot, profile)? else {
        return Ok(None);
    };
    let mut reference = before.clone();
    let source = &before.0[SOURCE];
    // Only match the exact reviewed executable lines. User comments may
    // mention the same expression and must survive all three revisions.
    let change = |old: &str, style: bool| -> String {
        old.split_inclusive('\n')
            .map(|line| {
                if line.trim_start().starts_with("// ") {
                    return line.to_owned();
                }
                if style {
                    line.replace("let p =", "let prior_press_ms =")
                        .replace("p.is_some_and(", "prior_press_ms.is_some_and(")
                } else {
                    line.replace("ms - t < 600", "ms - t <= 600")
                }
            })
            .collect()
    };
    let fixed = change(source, false);
    let styled = change(&fixed, true);
    reference.0.insert(SOURCE.into(), fixed);
    reference.0.insert(REGRESSION_TEST.into(), generated_test());
    reference.0.insert("README.md".into(), instructions());
    let mut after = reference.clone();
    after.0.insert(SOURCE.into(), styled.clone());
    if api(&before) != api(&after) {
        return Err(Reason::Changed);
    }
    let lines = source.lines().map(str::to_owned).collect::<Vec<_>>();
    let first = lines
        .iter()
        .position(|s| s.trim_start().starts_with("let p ="))
        .ok_or(Reason::Changed)?;
    let last = lines
        .iter()
        .position(|s| s.trim_start().starts_with("p.is_some_and("))
        .ok_or(Reason::Changed)?;
    let diff = Diff {
        file,
        path: format!("{prefix}{SOURCE}"),
        before: digest(source.as_bytes()),
        after: digest(styled.as_bytes()),
        start: first + 1,
        context: lines[first.saturating_sub(3)..first].to_vec(),
        removed: lines[first..=last].to_vec(),
        added: styled
            .lines()
            .skip(first)
            .take(last + 1 - first)
            .map(str::to_owned)
            .collect(),
        following: lines[last + 1..].iter().take(3).cloned().collect(),
    };
    let suite = after.suite(SOURCE, Language::Rust, true);
    Ok(Some(Lesson {
        language: Language::Rust,
        before,
        after,
        source: SOURCE,
        diff: Some(diff),
        suite,
        contract: Some(ContractChange { reference, review }),
    }))
}

impl ProjectReviews {
    pub async fn open_review_sample(
        &self,
        orders: WorkOrders,
        key: u64,
    ) -> Result<Option<Overview>, Reason> {
        self.open_generated(orders, key, |dir| {
            review_kit().write(dir)?;
            Ok(dir.to_owned())
        })
        .await
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Check {
    ClientBefore,
    RegressionBefore,
    BeforeRename,
    ClientAfter,
    RegressionAfter,
}

impl Check {
    const ALL: [Self; 5] = [
        Self::ClientBefore,
        Self::RegressionBefore,
        Self::BeforeRename,
        Self::ClientAfter,
        Self::RegressionAfter,
    ];
    pub(crate) fn stage(self) -> Phase {
        match self {
            Self::ClientBefore | Self::RegressionBefore => Phase::Before,
            Self::BeforeRename => Phase::Target,
            Self::ClientAfter | Self::RegressionAfter => Phase::Full,
        }
    }
    fn target(self) -> &'static str {
        match self {
            Self::ClientBefore | Self::ClientAfter => "client",
            Self::RegressionBefore | Self::RegressionAfter => "contract",
            Self::BeforeRename => "gestures",
        }
    }
    pub(crate) fn tree(self, lesson: &Lesson) -> Result<Tree, Reason> {
        let change = lesson.contract.as_ref().ok_or(Reason::Untrusted)?;
        Ok(match self {
            Self::ClientBefore => lesson.before.clone(),
            Self::RegressionBefore => {
                let mut tree = lesson.before.clone();
                tree.0.insert(REGRESSION_TEST.to_owned(), generated_test());
                tree
            }
            Self::BeforeRename => change.reference.clone(),
            Self::ClientAfter | Self::RegressionAfter => lesson.after.clone(),
        })
    }
    fn accepts(self, log: &CommandLog) -> bool {
        let transcript = &log.transcript;
        let failure = self == Self::RegressionBefore;
        if !transcript.evidence() || transcript.exit != Some(if failure { 101 } else { 0 }) {
            return false;
        }
        let client = Sample {
            id: "public_client".into(),
            events: String::new(),
            expected: 0,
        };
        let expected = match self {
            Self::ClientBefore | Self::ClientAfter => std::slice::from_ref(&client),
            Self::RegressionBefore | Self::RegressionAfter => {
                Regression::Boundary.required(Phase::Target)
            }
            Self::BeforeRename => Regression::Boundary.required(Phase::Full),
        };
        let parsed = parse_rust_cases(&transcript.stdout, expected, 0);
        parsed.complete
            && if failure {
                parsed.cases.len() == 1
                    && parsed.cases[0].state == CaseState::Failed
                    && parsed.cases[0].actual == Some(Regression::Boundary.observed())
            } else {
                parsed.cases.iter().all(|c| c.state == CaseState::Passed)
            }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Trial {
    pub kind: Check,
    pub version: String,
    pub command: Program,
}

#[derive(Clone, Debug, Serialize)]
pub struct ContractPlan {
    pub review: ReviewSheet,
    pub signatures: Vec<String>,
    pub consumer_sha256: String,
    pub regression_test: String,
    pub instructions: String,
    pub steps: Vec<Trial>,
}

impl ContractPlan {
    pub(crate) fn build(lesson: &Lesson, runtime: &Runtime) -> Result<Option<Self>, Reason> {
        let Some(change) = &lesson.contract else {
            return Ok(None);
        };
        let mut steps = vec![];
        for kind in Check::ALL {
            let command = runtime
                .rust_test(kind.target(), None)
                .ok_or(Reason::MissingRuntime)?;
            let version = kind.tree(lesson)?.version();
            let documented = format!("cargo {}", command.args.join(" "));
            if !lesson.after.0["README.md"].lines().any(|l| l == documented) {
                return Err(Reason::Changed);
            }
            steps.push(Trial {
                kind,
                version,
                command,
            });
        }
        Ok(Some(Self {
            review: change.review.clone(),
            signatures: api(&lesson.before),
            consumer_sha256: digest(lesson.before.0[CLIENT].as_bytes()),
            regression_test: lesson.after.0[REGRESSION_TEST].clone(),
            instructions: lesson.after.0["README.md"].clone(),
            steps,
        }))
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Observed {
    pub kind: Check,
    pub version: String,
    pub accepted: bool,
    pub log: CommandLog,
}

impl Trial {
    pub(crate) fn observe(&self, log: CommandLog) -> Observed {
        Observed {
            kind: self.kind,
            version: self.version.clone(),
            accepted: self.kind.accepts(&log),
            log,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ContractReport {
    pub plan: ContractPlan,
    pub checks: Vec<Observed>,
}

impl ContractReport {
    pub(crate) fn complete(&self) -> bool {
        self.plan.steps.iter().map(|t| t.kind).eq(Check::ALL)
            && self.checks.len() == self.plan.steps.len()
            && self
                .checks
                .iter()
                .zip(&self.plan.steps)
                .all(|(actual, trial)| {
                    actual.kind == trial.kind
                        && actual.version == trial.version
                        && actual.log.args == trial.command.args
                        && actual.accepted
                        && trial.kind.accepts(&actual.log)
                })
    }
}
