//! Compare immediately before installation and again after the OS swap.
//! An interrupted transfer may restore only its own exact installed bytes.
use super::{Edit, MAX_SOURCE};
use crate::{
    document_probe::{load_bytes, ordinary},
    project_snapshot::{filters, local_drive, Reason},
};
use mika_core::project_scope::ProjectScope;
use std::{
    collections::BTreeSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

pub(crate) fn target(scope: &ProjectScope, root: usize, relative: &str) -> Result<PathBuf, Reason> {
    let dir = scope.roots().get(root).ok_or(Reason::Outside)?;
    if relative.is_empty()
        || relative.contains('\\')
        || relative
            .split('/')
            .any(|p| p.is_empty() || p == "." || p == "..")
    {
        return Err(Reason::Outside);
    }
    for (i, part) in relative.rsplit('/').enumerate() {
        filters::name(part, i != 0)?;
    }
    let path = dir.join(relative);
    if !path.starts_with(dir) || !scope.permits(&path) || !local_drive(&path) {
        return Err(Reason::Outside);
    }
    if !ordinary(path.parent().ok_or(Reason::Outside)?)?.is_dir() {
        return Err(Reason::Outside);
    }
    let mut rules = vec![];
    let mut at = dir.clone();
    for part in relative.split('/') {
        let ignore = at.join(".gitignore");
        if !scope.permits(&ignore) {
            return Err(Reason::Excluded);
        }
        if !matches(&ignore, None) {
            rules.push(filters::ignore_at(&at, &load_bytes(&ignore, 256 * 1024)?)?);
        }
        at.push(part);
        if filters::ignored(&rules, &at, at != path) {
            return Err(Reason::Ignored);
        }
    }
    Ok(path)
}

pub(crate) fn matches(path: &Path, bytes: Option<&[u8]>) -> bool {
    match bytes {
        Some(bytes) => load_bytes(path, bytes.len() as u64).is_ok_and(|v| v == bytes),
        None => {
            path.parent()
                .is_some_and(|p| ordinary(p).is_ok_and(|m| m.is_dir()))
                && fs::symlink_metadata(path)
                    .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        }
    }
}

#[cfg(target_os = "linux")]
fn swap(path: &Path, temporary: &Path) -> Result<PathBuf, Reason> {
    use rustix::fs::{openat2, renameat_with, Mode, OFlags, RenameFlags, ResolveFlags, CWD};
    let parent = path.parent().ok_or(Reason::Outside)?;
    if temporary.parent() != Some(parent) {
        return Err(Reason::Outside);
    }
    let dir = openat2(
        CWD,
        parent,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::NO_SYMLINKS,
    )
    .map_err(|_| Reason::Linked)?;
    let name = path.file_name().ok_or(Reason::Outside)?;
    let temp = temporary.file_name().ok_or(Reason::Outside)?;
    renameat_with(&dir, temp, &dir, name, RenameFlags::EXCHANGE).map_err(|_| Reason::CopyFailed)?;
    Ok(temporary.to_owned())
}

#[cfg(windows)]
fn swap(path: &Path, temporary: &Path) -> Result<PathBuf, Reason> {
    use windows::{
        core::HSTRING,
        Win32::Storage::FileSystem::{ReplaceFileW, REPLACE_FILE_FLAGS},
    };
    let mut name = temporary.as_os_str().to_owned();
    name.push(".prior");
    let backup = PathBuf::from(name);
    if !matches(&backup, None) {
        return Err(Reason::Conflict);
    }
    let name = HSTRING::from(path.as_os_str());
    let replacement = HSTRING::from(temporary.as_os_str());
    let prior = HSTRING::from(backup.as_os_str());
    // SAFETY: all three local names are NUL-terminated HSTRINGs alive for
    // the call. ReplaceFile keeps the destination ACL and saves its bytes.
    unsafe {
        ReplaceFileW(
            &name,
            &replacement,
            &prior,
            REPLACE_FILE_FLAGS(0),
            None,
            None,
        )
    }
    .map_err(|_| {
        if matches(&backup, None) {
            Reason::CopyFailed
        } else {
            Reason::Unconfirmed
        }
    })?;
    Ok(backup)
}

#[cfg(not(any(target_os = "linux", windows)))]
fn swap(_path: &Path, _temporary: &Path) -> Result<PathBuf, Reason> {
    Err(Reason::Unsupported)
}

pub(crate) fn replace(path: &Path, old: Option<&[u8]>, new: &[u8]) -> Result<(), Reason> {
    let parent = path.parent().ok_or(Reason::Outside)?;
    if !ordinary(parent)?.is_dir() || !matches(path, old) {
        return Err(Reason::Changed);
    }
    let mut stage = tempfile::Builder::new()
        .prefix(".mika-write-")
        .tempfile_in(parent)
        .map_err(|_| Reason::CopyFailed)?;
    if old.is_some() {
        let permissions = ordinary(path)?.permissions();
        if permissions.readonly() {
            return Err(Reason::Unapproved);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if permissions.mode() & 0o7000 != 0 {
                return Err(Reason::Unapproved);
            }
        }
        stage
            .as_file()
            .set_permissions(permissions)
            .map_err(|_| Reason::CopyFailed)?;
    }
    stage
        .write_all(new)
        .and_then(|_| stage.as_file().sync_all())
        .map_err(|_| Reason::CopyFailed)?;
    if !matches(stage.path(), Some(new)) || !matches(path, old) {
        return Err(Reason::Changed);
    }
    if let Some(old) = old {
        let temporary = stage
            .into_temp_path()
            .keep()
            .map_err(|_| Reason::CopyFailed)?;
        let backup = swap(path, &temporary).inspect_err(|_| {
            if matches(&temporary, Some(new)) {
                let _ = fs::remove_file(&temporary);
            }
        })?;
        if !matches(&backup, Some(old)) {
            // A writer raced the last comparison. Put its file back only if
            // the destination is still ours. Never delete displaced bytes.
            if matches(path, Some(new)) && ordinary(&backup).is_ok_and(|m| m.is_file()) {
                if let Ok(displaced) = swap(path, &backup) {
                    if matches(&displaced, Some(new)) && fs::remove_file(&displaced).is_ok() {
                        return Err(Reason::Changed);
                    }
                }
            }
            return Err(Reason::Unconfirmed);
        }
        fs::remove_file(&backup).map_err(|_| Reason::Unconfirmed)?;
    } else {
        stage
            .persist_noclobber(path)
            .map_err(|_| Reason::Conflict)?;
    }
    if !matches(path, Some(new)) {
        return Err(Reason::Unconfirmed);
    }
    Ok(())
}

/// Move the exact newly-added file aside first. A concurrent replacement
/// must survive even between the last comparison and the directory update.
pub(crate) fn remove_owned(path: &Path, bytes: &[u8]) -> Result<(), Reason> {
    if !matches(path, Some(bytes)) {
        return Err(Reason::Changed);
    }
    let parent = path.parent().ok_or(Reason::Outside)?;
    let dir = crate::project_snapshot::private_folder(parent, ".mika-revert-")?;
    let backup = dir.path().join("owned");
    fs::rename(path, &backup).map_err(|_| Reason::Unconfirmed)?;
    if !matches(&backup, Some(bytes)) {
        if fs::hard_link(&backup, path).is_err() {
            let _ = dir.keep();
            return Err(Reason::Unconfirmed);
        }
        return Err(Reason::Changed);
    }
    dir.close().map_err(|_| Reason::Unconfirmed)
}

pub(crate) struct Undo(Vec<(PathBuf, Edit)>);

impl Undo {
    pub(crate) fn paths(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(|(_, edit)| edit.path.as_str())
    }

    pub(crate) fn restore(&self, scope: &ProjectScope) -> Result<(), Reason> {
        if !scope.active() {
            return Err(Reason::Revoked);
        }
        if self
            .0
            .iter()
            .any(|(path, edit)| !scope.permits(path) || !matches(path, Some(&edit.after)))
        {
            return Err(Reason::Changed);
        }
        self.rollback()
    }

    // Immediate failure recovery remains limited to these preauthorised,
    // exact destinations even if the enclosing order has just been revoked.
    pub(crate) fn rollback(&self) -> Result<(), Reason> {
        let mut complete = true;
        for (path, edit) in self.0.iter().rev() {
            if !matches(path, Some(&edit.after)) {
                complete = false;
                continue;
            }
            let restored = if let Some(before) = &edit.before {
                replace(path, Some(&edit.after), before).is_ok()
            } else {
                remove_owned(path, &edit.after).is_ok()
            };
            complete &= restored && matches(path, edit.before.as_deref());
        }
        complete.then_some(()).ok_or(Reason::Unconfirmed)
    }
}

pub(crate) fn apply(
    scope: &ProjectScope,
    root: usize,
    edits: &[Edit],
    before: impl Fn(usize) -> Result<(), Reason>,
) -> Result<Undo, Reason> {
    if edits.is_empty() || edits.len() > 16 {
        return Err(Reason::Unapproved);
    }
    if !scope.active() {
        return Err(Reason::Revoked);
    }
    let mut seen = BTreeSet::new();
    for edit in edits {
        let path = target(scope, root, &edit.path)?;
        if !seen.insert(edit.path.to_lowercase())
            || edit.after.len() > MAX_SOURCE
            || edit.before.as_deref() == Some(&edit.after)
            || !matches(&path, edit.before.as_deref())
        {
            return Err(Reason::Changed);
        }
        filters::inspect(&edit.after)?;
    }
    let mut undo = Undo(vec![]);
    let mut install = || -> Result<(), Reason> {
        for (i, edit) in edits.iter().enumerate() {
            before(i)?;
            let path = target(scope, root, &edit.path)?;
            replace(&path, edit.before.as_deref(), &edit.after)?;
            undo.0.push((path, edit.clone()));
        }
        if !scope.active() {
            return Err(Reason::Revoked);
        }
        if undo
            .0
            .iter()
            .any(|(path, e)| !matches(path, Some(&e.after)))
        {
            return Err(Reason::Changed);
        }
        Ok(())
    };
    if let Err(why) = install() {
        undo.rollback()?;
        return Err(why);
    }
    Ok(undo)
}
