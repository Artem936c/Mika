//! Previews consist solely of regenerated assets. A user's own JavaScript,
//! arbitrary style rules and image pixels never enter a preview. The only
//! saved change is an in-memory link to the original digest per root.
use crate::{
    project_create::{build_from_brief, ProjectDraft},
    project_profiles::Language,
    project_run::ProjectRuns,
    project_snapshot::{private_folder, Overview, ProjectReviews, ProjectSnapshot, Reason},
};
use mika_core::{
    project_brief::{Brief, ScreenSpec},
    work_order::WorkOrders,
};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Serialize)]
pub struct WebPreview {
    pub task_id: u64,
    pub epoch: u64,
    pub root: usize,
    pub original: String,
    pub version: String,
    pub spec: ScreenSpec,
    pub srcdoc: String,
    pub files: BTreeMap<String, String>,
    pub changes: Vec<String>,
}

impl ProjectRuns {
    pub(crate) fn draft(
        &self,
        snapshot: &ProjectSnapshot,
        root: usize,
    ) -> Result<(ProjectDraft, ProjectDraft), Reason> {
        let original = ProjectDraft::recognize(snapshot, root)?;
        let active = match self.filters.get(&root) {
            None => original.clone(),
            Some(version) if *version == original.tree.version() => original.add_filter()?,
            Some(_) => return Err(Reason::Changed),
        };
        Ok((original, active))
    }
}

fn render(
    snapshot: &ProjectSnapshot,
    root: usize,
    original: ProjectDraft,
    draft: ProjectDraft,
) -> WebPreview {
    let view = snapshot.overview();
    let changes = draft
        .tree
        .0
        .iter()
        .filter(|(path, text)| original.tree.0.get(*path) != Some(*text))
        .map(|(path, _)| path.clone())
        .collect();
    WebPreview {
        task_id: view.task_id,
        epoch: view.epoch,
        root,
        original: original.tree.version(),
        version: draft.tree.version(),
        srcdoc: draft.preview(),
        spec: draft.spec,
        files: draft.tree.0,
        changes,
    }
}

impl ProjectReviews {
    pub async fn open_draft(
        &self,
        orders: WorkOrders,
        key: u64,
        brief: Brief,
    ) -> Result<Option<Overview>, Reason> {
        self.open_generated(orders, key, move |parent| {
            build_from_brief(&brief, Language::Web)?.materialize(parent)
        })
        .await
    }

    pub fn web_preview(&self, key: u64, root: usize) -> Result<WebPreview, Reason> {
        self.with_checks(key, |runs, snapshot, _| {
            let (original, draft) = runs.draft(snapshot, root)?;
            Ok(render(snapshot, root, original, draft))
        })
    }

    /// Directly requested change in an independent copy. Never writes to
    /// the source, grants process access or qualifies as a test report.
    pub fn web_filter(
        &self,
        key: u64,
        root: usize,
        version: &str,
        approved: bool,
    ) -> Result<WebPreview, Reason> {
        if !approved {
            return Err(Reason::Unapproved);
        }
        self.with_checks(key, |runs, snapshot, close| {
            if runs.is_running() {
                return Err(Reason::Busy);
            }
            let (original, active) = runs.draft(snapshot, root)?;
            if active.tree.version() != version {
                return Err(Reason::Changed);
            }
            let draft = active.add_filter()?;
            let temp = private_folder(&std::env::temp_dir(), "mika-web-")?;
            draft.materialize(temp.path())?;
            temp.close().map_err(|_| Reason::CopyFailed)?;
            if !snapshot.active() || close.is_cancelled() {
                return Err(Reason::Revoked);
            }
            runs.filters.insert(root, original.tree.version());
            Ok(render(snapshot, root, original, draft))
        })
    }
}
