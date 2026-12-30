//! P72. A checked box cannot replace the per-configuration observations in
//! the independently captured log. No text from a buffer belongs here.
use crate::trial::{Confirmation, Series, TrialKey};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

mod checks;
pub use checks::{Checkpoint, DebugRequirement, Debugger, Output, TestSet};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Technology {
    Rust,
    Python,
    JavaScript,
    TypeScript,
    CSharp,
    C,
    Cpp,
    Java,
    Kotlin,
    Go,
    Php,
    Web,
    Sql,
    PowerShell,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Editor {
    VsCode,
    VisualStudio,
    Idea,
    PyCharm,
    WebStorm,
    Rider,
    CLion,
    GoLand,
    PhpStorm,
    RustRover,
    DataGrip,
    Other,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Task,
    New,
    Changed,
    Native,
    Visible,
    SecondDisplay,
    Backend,
    Frontend,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Configuration {
    pub stage: Stage,
    pub technology: Option<Technology>,
    pub editor: Option<Editor>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub configuration: Configuration,
    /// Digests of the project tree and independently examined revision.
    pub revision: String,
    pub examined: String,
    pub tool_version: String,
    pub host_version: Option<String>,
    pub extension_version: Option<String>,
    pub checks: BTreeSet<Checkpoint>,
    pub tests: Option<TestSet>,
    pub debugger: Option<Debugger>,
    pub output: Option<Output>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectLog {
    pub key: TrialKey,
    pub run: u64,
    pub build: String,
    pub system_build: u32,
    /// Identifies the permission record, without exposing paths or principals.
    pub permissions: String,
    pub observations: Vec<Observation>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Problem {
    MissingLog,
    DifferentRun,
    InvalidScope,
    MissingConfiguration,
    ExtraConfiguration,
    ReusedRevision,
    Version,
    Checkpoints,
    TestInventory,
    Debugger,
    Output,
    MixedRun,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Requirement {
    pub configuration: Configuration,
    pub checks: Vec<Checkpoint>,
    pub complete_tests: bool,
    pub read_output: bool,
    pub debug: DebugRequirement,
}

pub fn requirements(key: TrialKey) -> Vec<Requirement> {
    use Editor::*;
    use Series::{Code, Language};
    use Stage::*;
    use Technology::*;
    let n = key.scenario;
    let mut rows = vec![];
    let mut add = |stage, technology, editor| {
        let config = Configuration {
            stage,
            technology,
            editor,
        };
        rows.push(checks::required(key, config));
    };
    match key.series {
        Language => {
            if let Some(&tech) = [
                Rust, Python, JavaScript, TypeScript, CSharp, C, Cpp, Java, Kotlin, Go, Php, Web,
                Sql, PowerShell,
            ]
            .get(usize::from(n.wrapping_sub(1)))
            {
                for stage in [New, Changed] {
                    add(stage, Some(tech), None);
                }
            }
        }
        Series::Editor if n == 12 => {
            for stage in [Visible, SecondDisplay] {
                add(stage, None, Some(Other));
            }
        }
        Series::Editor => {
            let matrix: &[(Editor, &[Technology])] = &[
                (VsCode, &[TypeScript, JavaScript, Python, PowerShell]),
                (VisualStudio, &[CSharp, C, Cpp]),
                (Idea, &[Java, Kotlin]),
                (PyCharm, &[Python]),
                (WebStorm, &[JavaScript, TypeScript, Web]),
                (Rider, &[CSharp]),
                (CLion, &[C, Cpp]),
                (GoLand, &[Go]),
                (PhpStorm, &[Php]),
                (RustRover, &[Rust]),
                (DataGrip, &[Sql]),
            ];
            if let Some(&(editor, languages)) = matrix.get(usize::from(n.wrapping_sub(1))) {
                for &tech in languages {
                    add(Native, Some(tech), Some(editor));
                }
            }
        }
        Code if n == 24 => {
            add(Backend, Some(Rust), None);
            add(Frontend, Some(TypeScript), None);
        }
        Code if (1..=23).contains(&n) => add(Task, None, None),
        _ => {}
    }
    rows
}

fn version(v: &str) -> bool {
    (1..=100).contains(&v.len())
        && v.bytes().any(|b| b.is_ascii_digit())
        && v.trim() == v
        && !v.contains(['/', '\\', ':', '@'])
        && !v.chars().any(char::is_control)
}

pub fn assess_code(p: &Confirmation) -> Result<(), Problem> {
    use crate::release_checks::valid_digest;
    use Problem::*;
    use Stage::*;
    let needs = requirements(p.key);
    if needs.is_empty() {
        return Ok(());
    }
    let log = p.project.as_ref().ok_or(MissingLog)?;
    if (log.key, log.run, &log.build, log.system_build) != (p.key, p.run, &p.build, p.system_build)
    {
        return Err(DifferentRun);
    }
    if !valid_digest(&log.permissions) {
        return Err(InvalidScope);
    }
    let rows = &log.observations;
    if rows.len() > needs.len() {
        return Err(ExtraConfiguration);
    }
    for need in &needs {
        let obs = rows
            .iter()
            .find(|r| r.configuration == need.configuration)
            .ok_or(MissingConfiguration)?;
        if !valid_digest(&obs.revision)
            || obs.revision != obs.examined
            || !version(&obs.tool_version)
        {
            return Err(Version);
        }
        let c = obs.configuration;
        let host = obs.host_version.as_deref();
        let plugin = obs.extension_version.as_deref();
        if (c.editor.is_some() && !host.is_some_and(version))
            || (c.stage == Native && !plugin.is_some_and(version))
            || host.is_some_and(|v| !version(v))
            || plugin.is_some_and(|v| !version(v))
            || matches!(c.stage, Visible | SecondDisplay) && plugin.is_some()
        {
            return Err(Version);
        }
        if !need.checks.iter().all(|v| obs.checks.contains(v)) {
            return Err(Checkpoints);
        }
        checks::verify(obs, need, p.key)?;
    }
    match p.key.series {
        Series::Language
            if rows[0].revision == rows[1].revision
                || rows[0].output.as_ref().map(|o| o.observed_run)
                    == rows[1].output.as_ref().map(|o| o.observed_run) =>
        {
            return Err(ReusedRevision)
        }
        Series::Editor if p.key.scenario == 12 && rows[0].host_version == rows[1].host_version => {
            return Err(Version)
        }
        Series::Code if p.key.scenario == 24 => {
            let a = &rows[0];
            let b = &rows[1];
            if a.revision != b.revision
                || a.output
                    .as_ref()
                    .map(|o| (o.observed_run, o.superseded_run))
                    != b.output
                        .as_ref()
                        .map(|o| (o.observed_run, o.superseded_run))
            {
                return Err(MixedRun);
            }
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests;
