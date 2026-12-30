use super::{plan_apply, write, Edit, MAX_SOURCE};
use crate::{
    document_probe::{digest, load_bytes},
    project_examples::{normalized, rust_body, Lesson, Tree},
    project_git::{Base, Branch, PreparedBranch},
    project_profiles::{Language, Profile},
    project_snapshot::{current_overview, filters, Overview, ProjectSnapshot, Reason},
};
use mika_core::project_scope::ProjectScope;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const TEST: &str = "tests/contract.rs";
const GUIDE: &str = "README.md";

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, Ord, PartialEq, PartialOrd)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    Fix,
    Rename,
    Test,
    Guide,
}

impl Part {
    pub fn depends_on(self) -> Option<Part> {
        match self {
            Self::Fix => None,
            Self::Rename | Self::Test => Some(Self::Fix),
            Self::Guide => Some(Self::Test),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub profile: usize,
    pub changes: Vec<Part>,
    pub write: bool,
    pub branch: Option<String>,
    pub create_branch: bool,
    pub message: Option<String>,
}

impl Selection {
    pub(crate) fn selected(&self, lesson: &Lesson) -> Result<Tree, Reason> {
        let enabled = self.write || self.message.is_some();
        if (!enabled && !self.create_branch)
            || (self.create_branch || self.message.is_some()) != self.branch.is_some()
            || enabled == self.changes.is_empty()
            || self.changes.len() > 4
            || lesson.diff.is_none()
        {
            return Err(Reason::Unapproved);
        }
        let mut parts = BTreeSet::new();
        let mut tree = lesson.before.clone();
        for &part in &self.changes {
            if !parts.insert(part)
                || part
                    .depends_on()
                    .is_some_and(|p| !self.changes.contains(&p))
            {
                return Err(Reason::Conflict);
            }
        }
        if !enabled {
            return Ok(tree);
        }
        let work = if let Some(contract) = &lesson.contract {
            if parts.contains(&Part::Rename) {
                &lesson.after
            } else {
                &contract.reference
            }
        } else {
            if self.changes != [Part::Fix] {
                return Err(Reason::Unsupported);
            }
            &lesson.after
        };
        for (part, path) in [
            (Part::Fix, lesson.source),
            (Part::Test, TEST),
            (Part::Guide, GUIDE),
        ] {
            if parts.contains(&part) {
                tree.0.insert(
                    path.to_owned(),
                    work.0.get(path).ok_or(Reason::Changed)?.clone(),
                );
            }
        }
        Ok(tree)
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Fragment {
    pub part: Part,
    pub path: String,
    pub requires: Option<Part>,
    pub line: usize,
    pub removed: Vec<String>,
    pub added: Vec<String>,
}

fn path(profile: &Profile, file: &str) -> String {
    if profile.directory.is_empty() {
        file.into()
    } else {
        format!("{}/{file}", profile.directory)
    }
}

pub(crate) fn fragments(profile: &Profile, lesson: &Lesson) -> Vec<Fragment> {
    let mut out = vec![];
    let mut add = |part: Part, name: &str, old: &Tree, new: &Tree| {
        let a = old
            .0
            .get(name)
            .map(String::as_str)
            .unwrap_or_default()
            .lines()
            .collect::<Vec<_>>();
        let b = new
            .0
            .get(name)
            .map(String::as_str)
            .unwrap_or_default()
            .lines()
            .collect::<Vec<_>>();
        let first = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
        let tail = a[first..]
            .iter()
            .rev()
            .zip(b[first..].iter().rev())
            .take_while(|(x, y)| x == y)
            .count();
        out.push(Fragment {
            part,
            path: path(profile, name),
            requires: part.depends_on(),
            line: first + 1,
            removed: a[first..a.len() - tail]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            added: b[first..b.len() - tail]
                .iter()
                .map(|s| s.to_string())
                .collect(),
        });
    };
    if let Some(contract) = &lesson.contract {
        add(
            Part::Fix,
            lesson.source,
            &lesson.before,
            &contract.reference,
        );
        add(
            Part::Rename,
            lesson.source,
            &contract.reference,
            &lesson.after,
        );
        add(Part::Test, TEST, &lesson.before, &lesson.after);
        add(Part::Guide, GUIDE, &lesson.before, &lesson.after);
    } else {
        add(Part::Fix, lesson.source, &lesson.before, &lesson.after);
    }
    out
}

#[derive(Clone, Debug, Copy, Serialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Destination {
    Disk,
    Commit,
}

#[derive(Clone, Debug, Serialize)]
pub struct FileView {
    pub kind: Destination,
    pub path: String,
    pub base: String,
    pub current: String,
    pub proposal: String,
    pub result: Option<String>,
    pub blocked: Option<Reason>,
    pub editor: bool,
}

pub(crate) struct Projection {
    pub root: usize,
    pub fingerprint: String,
    after: String,
    pub selection: Selection,
    pub edits: Vec<Edit>,
    pub disk: Option<Tree>,
    pub commit: Option<Tree>,
    pub branch: Option<PreparedBranch>,
    pub views: Vec<FileView>,
}

fn identity(view: &Overview, root: usize, edits: &[Edit]) -> Result<String, Reason> {
    let repo = view.git.get(root).ok_or(Reason::Outside)?;
    let mut files: BTreeMap<_, _> = view
        .files
        .iter()
        .filter(|f| f.root == root)
        .map(|f| (f.path.clone(), f.active.sha256.clone()))
        .collect();
    for edit in edits {
        files.insert(edit.path.clone(), digest(&edit.after));
    }
    serde_json::to_vec(&(view.task_id, view.epoch, repo, files))
        .map(|v| digest(&v))
        .map_err(|_| Reason::Unreadable)
}

pub(crate) fn working_bytes(
    scope: &ProjectScope,
    view: &Overview,
    root: usize,
    name: &str,
) -> Result<Option<Vec<u8>>, Reason> {
    let location = write::target(scope, root, name)?;
    let Some(file) = view
        .files
        .iter()
        .find(|row| row.root == root && row.path == name)
    else {
        return if write::matches(&location, None) {
            Ok(None)
        } else {
            Err(Reason::Excluded)
        };
    };
    let bytes = load_bytes(&location, MAX_SOURCE as u64)?;
    if digest(&bytes) != file.active.sha256 {
        return Err(Reason::Changed);
    }
    filters::inspect(&bytes)?;
    Ok(Some(bytes))
}

pub(crate) fn paired(snapshot: &ProjectSnapshot, root: usize, path: &str) -> bool {
    snapshot
        .overview()
        .files
        .iter()
        .find(|f| f.root == root && f.path == path)
        .is_some_and(|file| file.editor.is_some() || snapshot.editor_paired(file.id))
}

fn accepts(lesson: &Lesson, name: &str, expected: &str, actual: &str) -> bool {
    let (Some(actual), Some(expected)) = (normalized(actual), normalized(expected)) else {
        return false;
    };
    if lesson.language == Language::Rust && name == lesson.source {
        let (Some(a), Some(b)) = (rust_body(&actual), rust_body(&expected)) else {
            return false;
        };
        a == b
    } else {
        actual == expected
    }
}

struct Inputs<'a> {
    snapshot: &'a ProjectSnapshot,
    view: &'a Overview,
    profile: &'a Profile,
    lesson: &'a Lesson,
    selected: &'a Tree,
}

impl Inputs<'_> {
    fn materialize(
        &self,
        repo: Option<&Base>,
        views: &mut Vec<FileView>,
    ) -> Result<(Tree, Vec<Edit>), Reason> {
        let mut tree = Tree::default();
        let mut edits = vec![];
        let scope = self.snapshot.source_scope();
        let kind = if repo.is_some() {
            Destination::Commit
        } else {
            Destination::Disk
        };
        for (name, desired) in &self.selected.0 {
            let path = path(self.profile, name);
            let old = self.lesson.before.0.get(name);
            let current = if let Some(git) = repo {
                git.read(&path)?
            } else {
                working_bytes(&scope, self.view, self.profile.root, &path)?
            };
            let owner = std::str::from_utf8(current.as_deref().unwrap_or_default())
                .map_err(|_| Reason::Unsupported)?;
            if old == Some(desired) {
                if !accepts(self.lesson, name, desired, owner) {
                    return Err(Reason::Untrusted);
                }
                tree.0.insert(name.clone(), owner.into());
                continue;
            }
            let editor = repo.is_none() && paired(self.snapshot, self.profile.root, &path);
            let assessment = if editor {
                Err(Reason::Conflict)
            } else {
                match (old, &current) {
                    (Some(input), Some(bytes)) => {
                        plan_apply(input.as_bytes(), bytes, desired.as_bytes()).map(|p| p.bytes)
                    }
                    (None, None) => Ok(desired.as_bytes().to_vec()),
                    _ => Err(Reason::Conflict),
                }
            };
            let assessed = assessment.and_then(|bytes| {
                let text = String::from_utf8(bytes).map_err(|_| Reason::Unsupported)?;
                if !accepts(self.lesson, name, desired, &text) {
                    return Err(Reason::Untrusted);
                }
                Ok(text)
            });
            views.push(FileView {
                kind,
                path: path.clone(),
                base: old.cloned().unwrap_or_default(),
                current: owner.into(),
                proposal: desired.clone(),
                result: assessed.as_ref().ok().cloned(),
                blocked: assessed.as_ref().err().copied(),
                editor,
            });
            if let Ok(text) = assessed {
                edits.push(Edit {
                    path,
                    before: current,
                    after: text.as_bytes().to_vec(),
                });
                tree.0.insert(name.clone(), text);
            }
        }
        Ok((tree, edits))
    }
}

impl Projection {
    pub(crate) fn build(
        snapshot: &ProjectSnapshot,
        profile: &Profile,
        lesson: &Lesson,
        selection: Selection,
        owned: Option<&Branch>,
    ) -> Result<Self, Reason> {
        let selected = selection.selected(lesson)?;
        let scope = snapshot.source_scope();
        let view = current_overview(scope.clone())?;
        let root = profile.root;
        let fingerprint = identity(&view, root, &[])?;
        let repo = view.git.get(root).ok_or(Reason::Outside)?;
        let previous = snapshot.overview().git.get(root).ok_or(Reason::Outside)?;
        if repo.head != previous.head || repo.branch != previous.branch {
            return Err(Reason::Changed);
        }
        let inputs = Inputs {
            snapshot,
            view: &view,
            profile,
            lesson,
            selected: &selected,
        };
        let mut views = vec![];
        let (disk, edits) = if selection.write {
            let (tree, edits) = inputs.materialize(None, &mut views)?;
            (Some(tree), edits)
        } else {
            (None, vec![])
        };
        let mut commit = None;
        let mut branch = None;
        if let Some(name) = &selection.branch {
            let mut base = Base::capture(scope, root, repo)?;
            if let Some(receipt) = owned {
                base.allow_owned(receipt);
            }
            let mut patches = vec![];
            if selection.message.is_some() {
                let (tree, edits) = inputs.materialize(Some(&base), &mut views)?;
                commit = Some(tree);
                patches = edits;
            }
            if views.iter().all(|v| v.blocked.is_none()) {
                branch = Some(base.prepare(
                    name,
                    selection.create_branch,
                    selection.message.as_deref(),
                    &patches,
                )?);
            }
        }
        Ok(Self {
            root,
            fingerprint,
            after: identity(&view, root, &edits)?,
            selection,
            edits,
            disk,
            commit,
            branch,
            views,
        })
    }

    pub(crate) fn trees(&self) -> impl Iterator<Item = (Destination, &Tree)> {
        self.disk
            .iter()
            .map(|tree| (Destination::Disk, tree))
            .chain(self.commit.iter().map(|tree| (Destination::Commit, tree)))
    }

    pub(crate) fn ready(&self) -> bool {
        self.views.iter().all(|v| v.blocked.is_none())
            && self.selection.write == self.disk.is_some()
            && self.selection.message.is_some() == self.commit.is_some()
            && self.selection.branch.is_some() == self.branch.is_some()
    }

    pub(crate) fn check_written(&self, snapshot: &ProjectSnapshot) -> Result<(), Reason> {
        if identity(&current_overview(snapshot.source_scope())?, self.root, &[])? != self.after {
            return Err(Reason::Changed);
        }
        Ok(())
    }

    pub(crate) fn revalidate(&self, snapshot: &ProjectSnapshot) -> Result<(), Reason> {
        if !self.ready() {
            return Err(Reason::Conflict);
        }
        if !snapshot.active() {
            return Err(Reason::Revoked);
        }
        if self
            .edits
            .iter()
            .any(|e| paired(snapshot, self.root, &e.path))
        {
            return Err(Reason::Conflict);
        }
        if identity(&current_overview(snapshot.source_scope())?, self.root, &[])?
            != self.fingerprint
        {
            return Err(Reason::Changed);
        }
        if let Some(git) = &self.branch {
            git.verify()?;
        }
        Ok(())
    }
}

/// Keep the exact successfully executed scope. A clean branch result and
/// owner worktree can legitimately differ, even for one selected fragment.
pub(crate) struct CheckedSelection {
    pub(crate) ticket: String,
    pub(crate) profile: usize,
    pub(crate) tree: Tree,
    pub(crate) suite: String,
    pub(crate) branch: Option<Branch>,
    pub(crate) changes: Vec<String>,
    after: String,
}

impl Projection {
    pub(super) fn freeze(&self, receipt: &super::ChangeReceipt) -> Option<CheckedSelection> {
        let selected = self.commit.as_ref().or(self.disk.as_ref())?;
        let kind = if self.commit.is_some() {
            Destination::Commit
        } else {
            Destination::Disk
        };
        let proof = receipt
            .checked
            .iter()
            .find(|check| check.kind == kind && check.version == selected.version())?;
        Some(CheckedSelection {
            ticket: receipt.ticket.clone(),
            profile: self.selection.profile,
            tree: selected.clone(),
            suite: proof.suite.clone(),
            branch: receipt.branch.clone().filter(|b| b.commit.is_some()),
            changes: self
                .views
                .iter()
                .filter(|v| v.kind == kind)
                .map(|v| v.path.clone())
                .collect(),
            after: self.after.clone(),
        })
    }
}

impl CheckedSelection {
    pub(crate) fn revalidate(
        &self,
        snapshot: &ProjectSnapshot,
        profile: &Profile,
    ) -> Result<(), Reason> {
        let scope = snapshot.source_scope();
        let view = current_overview(scope.clone())?;
        if let Some(branch) = &self.branch {
            let repo = view.git.get(profile.root).ok_or(Reason::Outside)?;
            let git = Base::capture(scope, profile.root, repo)?;
            git.verify_commit(branch)?;
            for (name, text) in &self.tree.0 {
                if git.read_at(&branch.tree, &path(profile, name))?.as_deref()
                    != Some(text.as_bytes())
                {
                    return Err(Reason::Changed);
                }
            }
            git.verify_commit(branch)?;
        } else if identity(&view, profile.root, &[])? != self.after
            || self
                .changes
                .iter()
                .any(|name| paired(snapshot, profile.root, name))
        {
            return Err(Reason::Changed);
        }
        Ok(())
    }
}
