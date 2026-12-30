//! Local Git object and branch operations on a previously selected repository.
//! The owner index, checked-out branch, HEAD and remotes are never rewritten.
//! Repository scripts, configured filters and credential helpers never run.
use crate::{
    document_probe::{digest, load_bytes, ordinary},
    project_apply::{write, Edit, MAX_SOURCE},
    project_snapshot::{filters, git, GitState, Reason, Repository},
};
use mika_core::project_scope::ProjectScope;
use serde::Serialize;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

mod objects;
#[cfg(all(test, unix))]
pub(crate) mod tests;

pub(crate) const AUTHOR: &str = "Mika <mika@localhost.invalid>";

#[derive(Clone)]
pub(crate) struct Base {
    scope: ProjectScope,
    root_id: usize,
    root: PathBuf,
    branch: Option<String>,
    head: String,
    index: String,
    config: String,
    tree: String,
    owned: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Branch {
    pub name: String,
    pub parent: String,
    pub tree: String,
    pub commit: Option<String>,
    pub index: String,
}

pub(crate) struct PreparedBranch {
    base: Base,
    pub summary: Branch,
    reference: PathBuf,
    old: Option<Vec<u8>>,
    objects: Vec<objects::Object>,
    edits: Vec<Edit>,
}

pub(crate) fn valid_branch(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 96
        && !name.starts_with('-')
        && !name.starts_with("refs/")
        && !name.contains("..")
        && !filters::sensitive(name)
        && name.split('/').all(|part| {
            !part.is_empty()
                && !part.starts_with('.')
                && !part.ends_with('.')
                && !part.to_ascii_lowercase().ends_with(".lock")
                && !part.eq_ignore_ascii_case("HEAD")
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
        })
}

fn valid_message(text: &str) -> bool {
    !text.is_empty()
        && text.trim() == text
        && text.chars().count() <= 160
        && !filters::sensitive(text)
        && !text.chars().any(|ch| {
            ch.is_control() || matches!(ch,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
}

impl Base {
    pub(crate) fn capture(
        scope: ProjectScope,
        root_id: usize,
        expected: &Repository,
    ) -> Result<Self, Reason> {
        let root = scope.roots().get(root_id).ok_or(Reason::Outside)?.clone();
        if expected.state != GitState::Ready
            || !scope.permits(&root.join(".git"))
            || !ordinary(&root.join(".git"))?.is_dir()
        {
            return Err(Reason::Unsupported);
        }
        let mut base = Self {
            scope,
            root_id,
            root,
            branch: expected.branch.clone(),
            head: expected.head.clone().ok_or(Reason::Changed)?,
            index: expected.index_version.clone().ok_or(Reason::Changed)?,
            tree: String::new(),
            config: String::new(),
            owned: None,
        };
        base.config = base.configuration()?;
        base.tree = base.commit_tree(&base.head)?;
        base.guard()?;
        Ok(base)
    }

    fn file(&self, name: &str) -> Result<PathBuf, Reason> {
        let dir = self.root.join(".git");
        let path = dir.join(name);
        if !self.scope.active() {
            return Err(Reason::Revoked);
        }
        if !path.starts_with(&dir) || !self.scope.permits(&path) {
            return Err(Reason::Outside);
        }
        Ok(path)
    }
    fn absent(&self, name: &str) -> Result<bool, Reason> {
        let file = self.file(name)?;
        Ok(git::missing(&file, &self.scope, &self.root))
    }
    fn ensure_dir(&self, dir: &Path) -> Result<(), Reason> {
        let mut path = self.root.join(".git");
        for segment in dir
            .strip_prefix(&path)
            .map_err(|_| Reason::Outside)?
            .components()
        {
            path.push(segment);
            if !self.scope.permits(&path) {
                return Err(Reason::Outside);
            }
            if git::missing(&path, &self.scope, &self.root) {
                fs::create_dir(&path).map_err(|_| Reason::CopyFailed)?;
            }
            if !ordinary(&path)?.is_dir() {
                return Err(Reason::Linked);
            }
        }
        Ok(())
    }

    // No identity or URL is copied from this file. Unresolved configuration
    // includes, alternate hook locations and signed-commit policies block
    // object creation. An active hook needs its own code execution approval.
    fn configuration(&self) -> Result<String, Reason> {
        let path = self.file("config")?;
        if self.absent("config")? {
            return Ok(String::new());
        }
        let bytes = load_bytes(&path, 256 * 1024)?;
        let text = std::str::from_utf8(&bytes).map_err(|_| Reason::Unsupported)?;
        for raw in text.lines() {
            let line = raw.trim().to_ascii_lowercase();
            if line.starts_with('[')
                && line
                    .trim_start_matches('[')
                    .trim_start()
                    .starts_with("include")
                || line.starts_with("hookspath")
                || line.starts_with("worktreeconfig")
                || line.starts_with("refstorage")
                || line.starts_with("gpgsign") && !line.ends_with("false")
            {
                return Err(Reason::Unapproved);
            }
        }
        Ok(digest(&bytes))
    }

    pub(crate) fn guard(&self) -> Result<(), Reason> {
        if !self.scope.active() {
            return Err(Reason::Revoked);
        }
        for lock in ["HEAD.lock", "index.lock", "packed-refs.lock"] {
            if !self.absent(lock)? {
                return Err(Reason::Busy);
            }
        }
        for hook in [
            "reference-transaction",
            "pre-commit",
            "prepare-commit-msg",
            "commit-msg",
            "post-commit",
        ] {
            if !self.absent(&format!("hooks/{hook}"))? {
                return Err(Reason::Unapproved);
            }
        }
        let (branch, head) = git::read_head(&self.scope, &self.root).ok_or(Reason::Changed)?;
        let index = git::metadata_bytes(&self.scope, &self.root, "index", 24 * 1024 * 1024)
            .ok_or(Reason::Changed)?;
        if branch != self.branch
            || head.as_deref() != Some(&self.head)
            || digest(&index) != self.index
            || self.configuration()? != self.config
        {
            return Err(Reason::Changed);
        }
        Ok(())
    }

    fn available(&self, name: &str, old: Option<&[u8]>) -> Result<PathBuf, Reason> {
        if !valid_branch(name)
            || self
                .branch
                .as_ref()
                .is_some_and(|b| b.eq_ignore_ascii_case(name))
        {
            return Err(Reason::Conflict);
        }
        let path = self.file(&format!("refs/heads/{name}"))?;
        if old.is_some() {
            if self.owned.as_deref() != Some(name)
                || !self.absent("worktrees")?
                || !write::matches(&path, old)
            {
                return Err(Reason::Conflict);
            }
        } else if !git::missing(&path, &self.scope, &self.root) {
            return Err(Reason::Conflict);
        }
        if !self.absent("packed-refs")? {
            let packed =
                git::metadata_bytes(&self.scope, &self.root, "packed-refs", 4 * 1024 * 1024)
                    .ok_or(Reason::Unreadable)?;
            let entries = std::str::from_utf8(&packed).map_err(|_| Reason::Unsupported)?;
            let key = name.to_ascii_lowercase();
            for line in entries.lines() {
                let Some((_, reference)) = line.split_once(' ') else {
                    continue;
                };
                let Some(branch) = reference.strip_prefix("refs/heads/") else {
                    continue;
                };
                let branch = branch.to_ascii_lowercase();
                if branch == key
                    || branch.starts_with(&format!("{key}/"))
                    || key.starts_with(&format!("{branch}/"))
                {
                    return Err(Reason::Conflict);
                }
            }
        }
        Ok(path)
    }

    /// Only branches created without a commit by this active copy may be
    /// completed later. An arbitrary existing branch is never advanced.
    pub(crate) fn allow_owned(&mut self, receipt: &Branch) {
        if receipt.parent == self.head && receipt.commit.is_none() && receipt.tree == self.tree {
            self.owned = Some(receipt.name.clone());
        }
    }

    pub(crate) fn prepare(
        &self,
        name: &str,
        create: bool,
        message: Option<&str>,
        edits: &[Edit],
    ) -> Result<PreparedBranch, Reason> {
        self.guard()?;
        if !create && message.is_none() {
            return Err(Reason::Unapproved);
        }
        let old = (!create).then(|| format!("{}\n", self.head).into_bytes());
        let reference = self.available(name, old.as_deref())?;
        let (objects, tree, commit) = if let Some(subject) = message {
            if !valid_message(subject) {
                return Err(Reason::Unapproved);
            }
            let (objects, tree, oid) = self.build(edits, subject)?;
            (objects, tree, Some(oid))
        } else {
            if !edits.is_empty() {
                return Err(Reason::Unapproved);
            }
            (vec![], self.tree.clone(), None)
        };
        let summary = Branch {
            name: name.into(),
            parent: self.head.clone(),
            tree,
            commit,
            index: self.index.clone(),
        };
        Ok(PreparedBranch {
            base: self.clone(),
            summary,
            reference,
            old,
            objects,
            edits: edits.to_owned(),
        })
    }
}

struct Lock {
    path: PathBuf,
    bytes: Vec<u8>,
}
impl Drop for Lock {
    fn drop(&mut self) {
        if write::matches(&self.path, Some(&self.bytes)) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

impl PreparedBranch {
    fn ready(&self) -> Result<(), Reason> {
        self.base.guard()?;
        self.base
            .available(&self.summary.name, self.old.as_deref())?;
        Ok(())
    }

    pub(crate) fn verify(&self) -> Result<(), Reason> {
        self.ready()?;
        if !self
            .base
            .absent(&format!("refs/heads/{}.lock", self.summary.name))?
        {
            return Err(Reason::Busy);
        }
        Ok(())
    }

    #[cfg(all(test, unix))]
    pub(crate) fn install(&self) -> Result<Branch, Reason> {
        self.install_while(|| Ok(()))
    }

    pub(crate) fn install_while(
        &self,
        guard: impl Fn() -> Result<(), Reason>,
    ) -> Result<Branch, Reason> {
        guard()?;
        self.verify()?;
        let parent = self.reference.parent().ok_or(Reason::Outside)?;
        self.base.ensure_dir(parent)?;
        let name = &self.summary.name;
        let path = self.base.file(&format!("refs/heads/{name}.lock"))?;
        let intended = self.summary.commit.as_ref().unwrap_or(&self.summary.parent);
        let bytes = format!("{intended}\n").into_bytes();
        write::replace(&path, None, &bytes)?;
        let _lock = Lock {
            path,
            bytes: bytes.clone(),
        };
        self.ready()?;
        for object in &self.objects {
            guard()?;
            object.save(&self.base)?;
        }
        let tree = self.base.commit_tree(intended)?;
        if tree != self.summary.tree {
            return Err(Reason::Changed);
        }
        for edit in &self.edits {
            if self.base.read_at(&tree, &edit.path)?.as_ref() != Some(&edit.after) {
                return Err(Reason::Changed);
            }
        }
        self.ready()?;
        guard()?;
        write::replace(&self.reference, self.old.as_deref(), &bytes)?;
        if !write::matches(&self.reference, Some(&bytes))
            || self.base.guard().is_err()
            || self.base.commit_tree(intended).as_deref() != Ok(tree.as_str())
        {
            return Err(Reason::Unconfirmed);
        }
        Ok(self.summary.clone())
    }
}

impl Base {
    /// An existing ref must still resolve to our exact verified object,
    /// single parent and tree. Never follow a renamed ref or rewritten tip.
    pub(crate) fn verify_commit(&self, branch: &Branch) -> Result<(), Reason> {
        self.guard()?;
        let id = branch.commit.as_ref().ok_or(Reason::Unapproved)?;
        let expected = format!("{id}\n");
        if self.head != branch.parent
            || !valid_branch(&branch.name)
            || !self.absent(&format!("refs/heads/{}.lock", branch.name))?
            || !write::matches(
                &self.file(&format!("refs/heads/{}", branch.name))?,
                Some(expected.as_bytes()),
            )
        {
            return Err(Reason::Changed);
        }
        let header = format!(
            "tree {}\nparent {}\nauthor {AUTHOR} ",
            branch.tree, branch.parent
        );
        if !self.raw(id, "commit")?.starts_with(header.as_bytes()) {
            return Err(Reason::Changed);
        }
        Ok(())
    }
}
