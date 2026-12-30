//! Read-only repository metadata. Never use repo-controlled config, hooks,
//! helper programs, remotes or object alternates. Missing evidence is explicit.
use super::*;
use std::{collections::BTreeMap, fmt::Write};
mod index;
mod pack;
mod tree;
pub(crate) use tree::object_bytes;
type Entries = BTreeMap<String, String>;

#[derive(Clone, Debug, Serialize, Eq, PartialEq, Copy)]
#[serde(rename_all = "snake_case")]
pub enum GitState {
    Absent,
    Unavailable,
    Unborn,
    IndexOnly,
    Ready,
}

#[derive(Clone, Debug, Serialize, Eq, PartialEq, Copy)]
#[serde(rename_all = "snake_case")]
pub enum DiskChange {
    Unknown,
    Untracked,
    Unchanged,
    Modified,
    Newlines,
    EditorOnly,
}

#[derive(Clone, Serialize)]
pub struct FileState {
    pub disk: DiskChange,
    pub staged: Option<bool>,
    pub head_blob: Option<String>,
    pub index_blob: Option<String>,
}

#[derive(Clone, Serialize)]
pub struct Removed {
    pub path: String,
    pub staged: bool,
}

#[derive(Clone, Serialize)]
pub struct Repository {
    pub state: GitState,
    pub branch: Option<String>,
    pub head: Option<String>,
    pub index_version: Option<String>,
    pub deleted: Vec<Removed>,
}

pub(super) struct Baseline {
    view: Repository,
    index: Option<Entries>,
    base: Option<Entries>,
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}
pub(crate) fn object_digest(bytes: &[u8], width: usize) -> Vec<u8> {
    if width == 32 {
        Sha256::digest(bytes).to_vec()
    } else {
        sha1::Sha1::digest(bytes).to_vec()
    }
}
fn valid_id(s: &str, width: usize) -> bool {
    matches!(width, 20 | 32) && s.len() == width * 2 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
fn valid_name(s: &str) -> bool {
    !s.contains(['\\', ':'])
        && !s.chars().any(char::is_control)
        && !s
            .split('/')
            .any(|p| matches!(p, "" | "." | "..") || p.eq_ignore_ascii_case(".git"))
}
pub(crate) fn metadata_bytes(
    scope: &ProjectScope,
    root: &Path,
    relative: &str,
    max: u64,
) -> Option<Vec<u8>> {
    if !valid_name(relative) {
        return None;
    }
    let path = root.join(".git").join(relative);
    if !scope.permits(&path) {
        return None;
    }
    let data = load_bytes(&path, max).ok()?;
    scope.active().then_some(data)
}

pub(crate) fn read_head(
    scope: &ProjectScope,
    root: &Path,
) -> Option<(Option<String>, Option<String>)> {
    let bytes = metadata_bytes(scope, root, "HEAD", 1024)?;
    let head = std::str::from_utf8(&bytes).ok()?.trim();
    let Some(address) = head.strip_prefix("ref: ") else {
        return valid_id(head, head.len() / 2).then(|| (None, Some(head.to_owned())));
    };
    let branch = address.strip_prefix("refs/heads/")?;
    if !valid_name(branch) || filters::sensitive(branch) {
        return None;
    }
    let reference = root.join(".git").join(address);
    if !scope.permits(&reference) {
        return None;
    }
    let oid = if let Some(data) = metadata_bytes(scope, root, address, 256) {
        Some(std::str::from_utf8(&data).ok()?.trim().to_string())
    } else {
        if !missing(&reference, scope, root) {
            return None;
        }
        let file = root.join(".git/packed-refs");
        if !scope.permits(&file) {
            return None;
        }
        if missing(&file, scope, root) {
            None
        } else {
            let data = metadata_bytes(scope, root, "packed-refs", 4 * 1024 * 1024)?;
            std::str::from_utf8(&data)
                .ok()?
                .lines()
                .filter_map(|s| s.split_once(' '))
                .find(|(_, name)| *name == address)
                .map(|(oid, _)| oid.to_owned())
        }
    };
    if oid.as_ref().is_some_and(|s| !valid_id(s, s.len() / 2)) {
        return None;
    }
    Some((Some(branch.to_owned()), oid))
}

/// Stop before any linked parent. Only an explicit NotFound is a deletion.
pub(crate) fn missing(file: &Path, scope: &ProjectScope, root: &Path) -> bool {
    if !scope.permits(file) {
        return false;
    }
    let Ok(relative) = file.strip_prefix(root) else {
        return false;
    };
    let mut path = root.to_owned();
    for component in relative.components() {
        path.push(component);
        if !scope.permits(&path) {
            return false;
        }
        match fs::symlink_metadata(&path) {
            Ok(m) if crate::document_probe::linked(&m) => return false,
            Err(e) => return e.kind() == std::io::ErrorKind::NotFound,
            _ => {}
        }
    }
    false
}

impl Baseline {
    pub(super) fn capture(scope: &ProjectScope, root: &Path) -> Self {
        let mut result = Self {
            view: Repository {
                state: GitState::Unavailable,
                branch: None,
                head: None,
                index_version: None,
                deleted: vec![],
            },
            index: None,
            base: None,
        };
        let git = root.join(".git");
        if !scope.permits(&git) {
            return result;
        }
        if missing(&git, scope, root) {
            result.view.state = GitState::Absent;
            return result;
        }
        if !ordinary(&git).is_ok_and(|m| m.is_dir()) {
            return result;
        }
        let Some((branch, head)) = read_head(scope, root) else {
            return result;
        };
        result.view.branch = branch;
        result.view.head = head;
        let data = metadata_bytes(scope, root, "index", 24 * 1024 * 1024);
        if let Some(bytes) = data {
            result.view.index_version = Some(hash(&bytes));
            result.index = if let Some(id) = &result.view.head {
                index::parse(&bytes, id.len() / 2)
            } else {
                index::parse(&bytes, 20).or_else(|| index::parse(&bytes, 32))
            };
        } else if missing(&git.join("index"), scope, root) && result.view.head.is_none() {
            result.index = Some(Entries::new());
        }
        if result.index.is_none() {
            return result;
        }
        if let Some(id) = &result.view.head {
            result.base = tree::head_files(scope, root, id);
            result.view.state = if result.base.is_some() {
                GitState::Ready
            } else {
                GitState::IndexOnly
            };
        } else {
            result.base = Some(Entries::new());
            result.view.state = GitState::Unborn;
        }
        result
    }
    pub(super) fn compare(&self, name: &str, bytes: Option<&[u8]>) -> FileState {
        let index = self.index.as_ref().and_then(|files| files.get(name));
        let head = self.base.as_ref().and_then(|files| files.get(name));
        let staged = self.base.as_ref().map(|_| head != index);
        let disk = match (bytes, index) {
            (None, _) => DiskChange::EditorOnly,
            (_, None) if self.index.is_none() => DiskChange::Unknown,
            (_, None) => DiskChange::Untracked,
            (Some(bytes), Some(oid)) => {
                let same = |bytes: &[u8]| {
                    let mut data = format!("blob {}\0", bytes.len()).into_bytes();
                    data.extend_from_slice(bytes);
                    hex(&object_digest(&data, oid.len() / 2)) == *oid
                };
                if same(bytes) {
                    DiskChange::Unchanged
                } else if bytes.windows(2).any(|p| p == b"\r\n")
                    && same(
                        &bytes
                            .iter()
                            .enumerate()
                            .filter_map(|(i, &b)| {
                                (b != b'\r' || bytes.get(i + 1) != Some(&b'\n')).then_some(b)
                            })
                            .collect::<Vec<_>>(),
                    )
                {
                    DiskChange::Newlines
                } else {
                    DiskChange::Modified
                }
            }
        };
        FileState {
            disk,
            staged,
            head_blob: head.cloned(),
            index_blob: index.cloned(),
        }
    }
    pub(super) fn finish(
        mut self,
        scope: &ProjectScope,
        root: &Path,
    ) -> Result<Repository, Reason> {
        if !scope.active() {
            return Err(Reason::Revoked);
        }
        if let Some(index) = &self.index {
            let current = read_head(scope, root);
            if current.as_ref() != Some(&(self.view.branch.clone(), self.view.head.clone())) {
                return Err(Reason::Changed);
            }
            let version = metadata_bytes(scope, root, "index", 24 * 1024 * 1024).map(|b| hash(&b));
            if version != self.view.index_version {
                return Err(Reason::Changed);
            }
            for (list, staged) in [(self.base.as_ref(), true), (Some(index), false)] {
                let Some(list) = list else {
                    continue;
                };
                for name in list.keys() {
                    if !scope.active() {
                        return Err(Reason::Revoked);
                    }
                    if staged && index.contains_key(name) {
                        continue;
                    }
                    let file = root.join(name);
                    if !scope.permits(&file)
                        || name
                            .split('/')
                            .any(|part| filters::name(part, true).is_err())
                        || file
                            .file_name()
                            .and_then(|s| s.to_str())
                            .is_none_or(|s| filters::name(s, false).is_err())
                    {
                        continue;
                    }
                    if staged || missing(&file, scope, root) {
                        self.view.deleted.push(Removed {
                            path: name.clone(),
                            staged,
                        });
                    }
                }
            }
        }
        Ok(self.view)
    }
}
