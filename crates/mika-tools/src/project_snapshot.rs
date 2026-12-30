//! Owner-selected, cancellable source copy. This module never invokes Git,
//! a shell, a build system or a project hook. The filesystem is the only input.
use crate::document_probe::{load_bytes, ordinary, Skip};
use mika_core::project_scope::{ProjectAccess, ProjectScope};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{atomic::AtomicBool, Arc},
};
use tempfile::TempDir;

mod collect;
pub(crate) mod filters;
pub(crate) use filters::sensitive;
pub(crate) mod git;
mod review;
pub use git::{DiskChange, FileState, GitState, Repository};
pub(crate) use review::ide::{visible as ide_visible, Target as IdeTarget};
pub use review::{ProjectReviews, Selection};
#[cfg(test)]
mod tests;

const MAX_FILE: usize = 2 * 1024 * 1024;
const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_ENTRIES: usize = 25_000;
const MAX_FILES: usize = 6000;
const MAX_DEPTH: usize = 24;
const MAX_SKIPS: usize = 400;

#[derive(Debug, Copy, Clone, Serialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    Busy,
    Outside,
    Excluded,
    Private,
    Generated,
    Ignored,
    IgnoreRules,
    Binary,
    Linked,
    TooLarge,
    Unsupported,
    Unreadable,
    Changed,
    Conflict,
    Revoked,
    Limit,
    InvalidRoot,
    CopyFailed,
    Untrusted,
    MissingRuntime,
    Unapproved,
    Unconfirmed,
}

impl From<Skip> for Reason {
    fn from(why: Skip) -> Self {
        match why {
            Skip::NotSelected => Self::Outside,
            Skip::Revoked => Self::Revoked,
            Skip::LinkedPath => Self::Linked,
            Skip::Changed => Self::Changed,
            Skip::ByteLimit => Self::TooLarge,
            _ => Self::Unreadable,
        }
    }
}

#[derive(Debug, Copy, Clone, Serialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Encoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
}

#[derive(Debug, Copy, Clone, Serialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Lines {
    None,
    Lf,
    Crlf,
    Cr,
    Mixed,
}

#[derive(Debug, Clone, Serialize, Eq, PartialEq)]
pub struct Version {
    pub encoding: Encoding,
    pub lines: Lines,
    pub bytes: usize,
    pub sha256: String,
}

/// Only the native adapter may submit an unsaved editor version. No webview or
/// language model can send a source path. Bytes retain the editor's encoding.
pub struct EditorBuffer {
    pub path: PathBuf,
    pub version: u64,
    pub base: Option<String>,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Serialize)]
pub struct FileRecord {
    pub id: usize,
    pub root: usize,
    pub path: String,
    pub disk: Option<Version>,
    pub editor: Option<u64>,
    pub active: Version,
    pub vcs: FileState,
}

#[derive(Clone, Serialize)]
pub struct Omission {
    pub root: Option<usize>,
    pub path: Option<String>,
    pub reason: Reason,
}

#[derive(Clone, Serialize)]
pub struct Overview {
    pub task_id: u64,
    pub epoch: u64,
    pub access: ProjectAccess,
    pub roots: Vec<String>,
    pub exclusions: Vec<String>,
    pub command_started: bool,
    pub network_allowed: bool,
    pub complete: bool,
    pub git: Vec<Repository>,
    pub files: Vec<FileRecord>,
    pub bytes: usize,
    pub skip_count: usize,
    pub skips: Vec<Omission>,
}

/// No Clone: one holder is responsible for removing the private copy.
pub struct ProjectSnapshot {
    directory: TempDir,
    scope: ProjectScope,
    report: Overview,
    editor_leases: Vec<Arc<AtomicBool>>,
}
impl ProjectSnapshot {
    /// Call while holding the review lock, before replacing a disk file. Any
    /// editor borrowing this file or a previously observed unsaved version
    /// requires an explicit review in the editor. No capability is serialized.
    pub fn editor_paired(&self, file: usize) -> bool {
        self.editor_leases.get(file).is_some_and(|lease| {
            Arc::strong_count(lease) > 1 || lease.load(std::sync::atomic::Ordering::Acquire)
        })
    }

    pub(crate) fn source_scope(&self) -> ProjectScope {
        self.scope.clone()
    }
    pub fn overview(&self) -> &Overview {
        &self.report
    }
    pub(crate) fn copy_path(&self) -> &Path {
        self.directory.path()
    }
    pub fn active(&self) -> bool {
        self.scope.active()
    }
    pub fn read_file(&self, id: usize) -> Result<Vec<u8>, Reason> {
        if !self.active() {
            return Err(Reason::Revoked);
        }
        let file = self
            .report
            .files
            .get(id)
            .filter(|f| f.id == id)
            .ok_or(Reason::Outside)?;
        let path = self
            .copy_path()
            .join(file.root.to_string())
            .join(&file.path);
        let data = load_bytes(&path, MAX_FILE as u64)?;
        if hash(&data) != file.active.sha256 {
            return Err(Reason::Changed);
        }
        if !self.active() {
            return Err(Reason::Revoked);
        }
        Ok(data)
    }
    pub(crate) fn read_text(&self, id: usize) -> Result<String, Reason> {
        let data = self.read_file(id)?;
        let (_, text) = filters::decode(&data)?;
        if sensitive(&text) {
            return Err(Reason::Private);
        }
        self.active().then_some(text).ok_or(Reason::Revoked)
    }
    /// A bounded preview of a numbered entry in the copy. Never follow a
    /// caller-supplied path, execute markup or fall back to the original.
    pub fn preview(&self, id: usize) -> Result<Preview, Reason> {
        let body = self.read_text(id)?;
        let text: String = body.chars().take(32_000).collect();
        if !self.active() {
            return Err(Reason::Revoked);
        }
        Ok(Preview {
            truncated: text.len() < body.len(),
            text,
        })
    }
    pub fn close(self) -> Result<(), Reason> {
        self.scope.revoke();
        self.directory.close().map_err(|_| Reason::CopyFailed)
    }
}

#[derive(Serialize)]
pub struct Preview {
    pub text: String,
    pub truncated: bool,
}

fn hash(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

/// A mapped network drive is still a drive letter on Windows. Check before
/// metadata, traversal or SDK probing so a local task never visits a share.
#[cfg(windows)]
pub(crate) fn local_drive(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    use windows::Win32::{
        Storage::FileSystem::GetDriveTypeW,
        System::WindowsProgramming::{DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOVABLE},
    };
    let Some(Component::Prefix(p)) = path.components().next() else {
        return false;
    };
    let Prefix::Disk(letter) = p.kind() else {
        return false;
    };
    let root = [letter as u16, 58, 92, 0];
    // SAFETY: the root is a null-terminated DOS drive string.
    let kind = unsafe { GetDriveTypeW(windows::core::PCWSTR(root.as_ptr())) };
    matches!(kind, DRIVE_FIXED | DRIVE_RAMDISK | DRIVE_REMOVABLE)
}

#[cfg(not(windows))]
pub(crate) fn local_drive(path: &Path) -> bool {
    path.is_absolute()
}

pub(crate) fn private_folder(base: &Path, prefix: &str) -> Result<TempDir, Reason> {
    if !local_drive(base) || !ordinary(base)?.is_dir() {
        return Err(Reason::CopyFailed);
    }
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let dir = builder
        .prefix(prefix)
        .tempdir_in(base)
        .map_err(|_| Reason::CopyFailed)?;
    if !ordinary(dir.path())?.is_dir() {
        return Err(Reason::CopyFailed);
    }
    Ok(dir)
}

pub fn snapshot_project(
    scope: ProjectScope,
    editors: &[EditorBuffer],
) -> Result<ProjectSnapshot, Reason> {
    if !scope.active() {
        return Err(Reason::Revoked);
    }
    let temp = std::env::temp_dir();
    if !local_drive(&temp) || !ordinary(&temp)?.is_dir() {
        return Err(Reason::CopyFailed);
    }
    let normal_temp = fs::canonicalize(&temp).map_err(|_| Reason::CopyFailed)?;
    for root in scope.roots() {
        if filters::sensitive(&root.to_string_lossy())
            || root.iter().any(|part| {
                matches!(
                    part.to_string_lossy().to_ascii_lowercase().as_str(),
                    ".git"
                        | ".ssh"
                        | ".aws"
                        | ".gnupg"
                        | ".kube"
                        | ".azure"
                        | ".docker"
                        | ".pki"
                        | ".password-store"
                        | ".configstore"
                        | ".vault"
                        | ".terraform.d"
                )
            })
        {
            return Err(Reason::Private);
        }
        if !scope.permits(root) || !local_drive(root) || !ordinary(root)?.is_dir() {
            return Err(Reason::InvalidRoot);
        }
        let normal_root = fs::canonicalize(root).map_err(|_| Reason::InvalidRoot)?;
        if normal_temp.starts_with(&normal_root) || temp.starts_with(root) {
            return Err(Reason::InvalidRoot);
        }
    }
    let dir = private_folder(&temp, "mika-review-")?;
    let stamp = scope.owner();
    let mut report = Overview {
        task_id: stamp.task_id.0,
        epoch: stamp.epoch,
        access: scope.access(),
        roots: scope
            .roots()
            .iter()
            .map(|p| p.display().to_string())
            .collect(),
        exclusions: scope
            .excluded()
            .iter()
            .map(|p| {
                let path = p.display().to_string();
                if filters::sensitive(&path) {
                    "•••".to_owned()
                } else {
                    path
                }
            })
            .collect(),
        command_started: false,
        network_allowed: false,
        complete: true,
        git: Vec::new(),
        files: Vec::new(),
        bytes: 0,
        skip_count: 0,
        skips: Vec::new(),
    };
    collect::copy(&scope, dir.path(), editors, &mut report)?;
    if !scope.active() {
        return Err(Reason::Revoked);
    }
    Ok(ProjectSnapshot {
        directory: dir,
        scope,
        editor_leases: report
            .files
            .iter()
            .map(|f| Arc::new(AtomicBool::new(f.editor.is_some())))
            .collect(),
        report,
    })
}

/// Reopen using the same revocable scope. Only the private directory is
/// released here. The original viewer still owns the order and its token.
pub(crate) fn current_overview(scope: ProjectScope) -> Result<Overview, Reason> {
    let copy = snapshot_project(scope, &[])?;
    copy.directory.close().map_err(|_| Reason::CopyFailed)?;
    Ok(copy.report)
}
