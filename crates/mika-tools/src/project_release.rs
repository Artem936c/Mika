//! Local, versioned release evidence and an in-memory recipient exercise.
//! A checked source may produce a ZIP. Building or saving it cannot send a
//! branch, create a pull request, sign, deploy or publish the release.
use crate::{
    document_probe::digest,
    project_commands::{Program, Tool},
    project_examples::Tree,
    project_profiles::{Language, Profile},
    project_remote::{Lab, Report, Source},
    project_review::CommandLog,
    project_run::{new_ticket, Active, ProjectRuns, Recheck},
    project_snapshot::{ProjectSnapshot, Reason},
};
use mika_core::project_consent::Revision;
use serde::Serialize;
use std::{sync::atomic::Ordering, time::Instant};
use tokio_util::sync::CancellationToken;

mod artifact;
mod session;
#[cfg(all(test, unix))]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Proposal,
    Disk,
    Commit,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FileEvidence {
    pub name: String,
    pub bytes: usize,
    pub sha256: String,
}
impl FileEvidence {
    fn of(name: &str, bytes: &[u8]) -> Self {
        Self {
            name: name.into(),
            bytes: bytes.len(),
            sha256: digest(bytes),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Edition {
    pub task_id: u64,
    pub epoch: u64,
    pub root: usize,
    pub profile: usize,
    pub language: Language,
    pub origin: Origin,
    pub version: String,
    pub suite: String,
    pub files: Vec<FileEvidence>,
    pub source: Option<Source>,
}

struct Material {
    edition: Edition,
    tree: Tree,
    profile: Profile,
}

impl ProjectRuns {
    fn material(&self, snapshot: &ProjectSnapshot, index: usize) -> Result<Material, Reason> {
        let (profile, lesson) = self.change_basis(snapshot, index)?;
        let (tree, suite, origin, source) = if let Some(approved) = self
            .transfer
            .selected
            .as_ref()
            .filter(|s| s.profile == index)
        {
            approved.revalidate(snapshot, &profile)?;
            let source = if let Some(branch) = &approved.branch {
                Some(Source {
                    name: branch.name.clone(),
                    change: Revision {
                        parent: branch.parent.clone(),
                        tree: branch.tree.clone(),
                        commits: vec![branch.commit.clone().ok_or(Reason::Changed)?],
                        version: approved.tree.version(),
                        files: approved.changes.clone(),
                    },
                })
            } else {
                None
            };
            let origin = if source.is_some() {
                Origin::Commit
            } else {
                Origin::Disk
            };
            (
                approved.tree.clone(),
                approved.suite.clone(),
                origin,
                source,
            )
        } else {
            if !self.proposal_current(snapshot) {
                return Err(Reason::Changed);
            }
            (lesson.after, lesson.suite, Origin::Proposal, None)
        };
        if !snapshot.active() {
            return Err(Reason::Revoked);
        }
        let view = snapshot.overview();
        let edition = Edition {
            task_id: view.task_id,
            epoch: view.epoch,
            root: profile.root,
            profile: index,
            language: profile.language,
            origin,
            version: tree.version(),
            suite,
            source,
            files: tree
                .0
                .iter()
                .map(|(path, text)| FileEvidence::of(path, text.as_bytes()))
                .collect(),
        };
        Ok(Material {
            edition,
            tree,
            profile,
        })
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct BuildPlan {
    pub ticket: String,
    pub edition: Edition,
    pub tools: Vec<Tool>,
    pub probes: Vec<Program>,
    pub commands: [Program; 3],
    pub driver: String,
    pub expected: String,
    pub instructions: String,
}

struct Pending {
    plan: BuildPlan,
    src: Tree,
    runtime: Recheck,
    created: Instant,
}

#[derive(Clone, Debug, Serialize)]
pub struct Attempt {
    pub library: CommandLog,
    pub build: CommandLog,
    pub smoke: CommandLog,
    pub sha256: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct ReleaseEvidence {
    pub ticket: String,
    pub edition: Edition,
    pub runs: Vec<Attempt>,
    pub probes: Vec<CommandLog>,
    pub expected: String,
    pub product: FileEvidence,
    pub archive: FileEvidence,
    pub instructions: String,
}

struct Package {
    evidence: ReleaseEvidence,
    bytes: Vec<u8>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PublishStatus {
    pub task_id: u64,
    pub epoch: u64,
    pub profile: usize,
    pub current: Option<Edition>,
    pub issue: Option<Reason>,
    pub running: Option<String>,
    pub release: Option<ReleaseEvidence>,
    pub last: Option<Report>,
    pub pushes: usize,
    pub requests: usize,
}

#[derive(Default)]
pub(crate) struct Publication {
    pending: Option<Pending>,
    active: Option<Active>,
    package: Option<Package>,
    lab: Lab,
}

impl Publication {
    pub(crate) fn is_running(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|a| !a.drained.is_cancelled())
    }
    pub(crate) fn unconfirmed(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|a| a.unknown.load(Ordering::Acquire))
    }
    pub(crate) fn invalidate(&mut self) {
        self.pending = None;
        self.lab.invalidate();
    }
    pub(crate) fn shutdown(&mut self) -> Option<CancellationToken> {
        self.invalidate();
        let active = self.active.as_ref()?;
        active.stop.cancel();
        (!active.drained.is_cancelled()).then(|| active.drained.clone())
    }
}
