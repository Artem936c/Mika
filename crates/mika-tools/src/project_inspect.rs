//! Local parser diagnostics for an owner-selected package. The selected
//! scripts, manifests and tests are all data. The parser worker only receives
//! decoded source strings and numeric identities, never paths to import.
use crate::{
    document_probe::digest,
    project_apply::{plan_apply, write, Edit, MAX_SOURCE},
    project_commands::{Program, Runtime, Tool},
    project_process::Transcript,
    project_profiles::{Language, Profile},
    project_review::{CommandLog, Phase, Verdict},
    project_run::{blocked, invoke, new_ticket, original, Active, Drain, ProjectRuns, TICKET_TTL},
    project_snapshot::{
        current_overview, filters, private_folder, Encoding, Lines, ProjectReviews,
        ProjectSnapshot, Reason,
    },
};
use mika_core::{
    bgjobs::{JobBoard, JobCtx, JobId, JobSpec, JobState},
    project_scope::ProjectScope,
    tools::{ToolError, ToolOutput},
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    sync::{atomic::Ordering, Arc, OnceLock},
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

mod source;
use source::{correction, Source};
mod compile;
mod embedded;
pub use embedded::worker_exit;
pub(crate) use embedded::FLAG as RUST_WORKER;
mod execute;
mod session;
pub(crate) use session::Inspection;
#[cfg(test)]
mod tests;
mod transfer;
mod types;
pub use types::TypeCheck;

const MAX_FILES: usize = 384;
const MAX_PACKAGE: usize = 8 * 1024 * 1024;
const SECONDS: u64 = 45;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Scan,
    Repair,
    Transfer,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct File {
    pub id: usize,
    pub path: String,
    pub sha256: String,
    pub editor: Option<u64>,
    pub format: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Correction {
    pub id: usize,
    pub line: usize,
    pub before: String,
    pub after: String,
    pub previous: String,
    pub next: String,
    pub merged: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Setup {
    pub build: Program,
    pub timeout: u64,
    /// Present only for the same approved, in-memory helper on a new action.
    pub reuse: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Plan {
    pub task_id: u64,
    pub epoch: u64,
    pub ticket: String,
    pub action: Action,
    pub profile: usize,
    pub root: usize,
    pub language: Language,
    pub version: String,
    pub after: Option<String>,
    pub configs: Vec<File>,
    pub files: Vec<File>,
    pub omitted: Vec<String>,
    pub tools: Vec<Tool>,
    pub probes: Vec<Program>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub setup: Option<Setup>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub types: Option<TypeCheck>,
    pub command: Program,
    pub driver: &'static str,
    pub worker_sha256: String,
    pub phases: Vec<Phase>,
    pub timeout: u64,
    pub changes: Vec<Correction>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Diagnostic {
    pub line: Option<usize>,
    pub column: Option<usize>,
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finding {
    pub id: usize,
    pub error: Diagnostic,
    pub proposed: Option<Correction>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Pass {
    pub phase: Phase,
    pub version: String,
    pub files: Vec<usize>,
    pub complete: bool,
    pub issues: Vec<Finding>,
    pub log: CommandLog,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub job: JobId,
    pub plan: Plan,
    pub phase: Option<Phase>,
    pub verdict: Option<Verdict>,
    pub probes: Vec<CommandLog>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub build: Option<CommandLog>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub product_sha256: Option<String>,
    pub checks: Vec<Pass>,
    pub written: bool,
    pub restored: bool,
    pub issue: Option<Reason>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SourceView {
    pub id: usize,
    pub sha256: String,
    pub path: String,
    pub text: String,
}

#[derive(Clone)]
struct Prepared {
    plan: Plan,
    runtime: Runtime,
    compiled: Arc<OnceLock<compile::Compiled>>,
    profile: Profile,
    before: Vec<Source>,
    after: Vec<Source>,
    scope: ProjectScope,
    identity: String,
    expected: Vec<Finding>,
    installed: Option<String>,
    created: Instant,
}

impl Prepared {
    fn current(&self) -> bool {
        self.scope.active()
            && current_overview(self.scope.clone()).is_ok_and(|view| {
                original(&view, self.plan.root).as_deref() == Some(&self.identity)
            })
            && self.scope.active()
    }

    fn files(&self, phase: Phase) -> Vec<&Source> {
        let base = self.plan.action == Action::Scan || phase == Phase::Before;
        let sources = if base { &self.before } else { &self.after };
        let mut selected: Vec<_> = sources
            .iter()
            .filter(|file| {
                phase != Phase::Target
                    || self
                        .plan
                        .changes
                        .iter()
                        .any(|change| change.id == file.meta.id)
            })
            .collect();
        if phase == Phase::Audit {
            selected.reverse();
        }
        selected
    }

    fn version(&self, phase: Phase) -> &str {
        if phase != Phase::Before {
            if let Some(version) = &self.plan.after {
                return version;
            }
        }
        &self.plan.version
    }
}
