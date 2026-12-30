//! A checked, byte-identical copy is a distinct, explicit alternative to
//! activating Save in a third-party program. No conversion, current unsaved
//! buffer, overwrite or file path from a command definition is involved.
use super::plan::{safe_name, valid_text};
use crate::{
    document_probe::{load_bytes, ordinary},
    read_guard::{install_new, Handle},
};
use mika_core::{
    document_scope::{absolute_path, DocumentPick, DocumentScope, Format},
    flow::Version,
    flow_receipt::{self as receipt, reconcile_effect, Decision, Evidence, Identity, Prepared},
    storage::Db,
    work_order::OrderContext,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Error {
    Selection,
    Changed,
    Stopped,
    Stale,
    Unreadable,
    Unsupported,
    Uncertain,
    Earlier,
    Different,
    Gone,
    Storage,
    Write,
    Cancelled,
}
impl From<receipt::Error> for Error {
    fn from(e: receipt::Error) -> Self {
        match e {
            receipt::Error::Stale => Self::Stale,
            receipt::Error::Different => Self::Different,
            receipt::Error::Earlier => Self::Earlier,
            receipt::Error::Storage => Self::Storage,
            receipt::Error::Uncertain => Self::Uncertain,
            receipt::Error::Gone => Self::Gone,
            receipt::Error::Unsupported => Self::Unsupported,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Create,
    Verify,
}
#[derive(Clone, Serialize)]
pub struct Summary {
    pub attempt: u64,
    pub source: String,
    pub destination: String,
    pub bytes: u64,
    pub reused: bool,
}
pub enum Review {
    Ready(Box<CopyPlan>),
    Verified(Summary),
}

struct Input {
    scope: DocumentScope,
    source: PathBuf,
    destination: PathBuf,
    input: Handle,
    folder: Handle,
    limit: u64,
    expected: Evidence,
    identity: Identity,
}
pub struct CopyPlan {
    input: Input,
    pending: Prepared,
    info: Summary,
}

pub fn names(path: &Path) -> Result<(&str, String), Error> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| valid_text(s) && safe_name(s))
        .ok_or(Error::Selection)?;
    let ext = path
        .extension()
        .and_then(|x| x.to_str())
        .ok_or(Error::Unsupported)?
        .to_ascii_lowercase();
    if !absolute_path(path)
        || !matches!(
            ext.as_str(),
            "txt"
                | "md"
                | "markdown"
                | "csv"
                | "docx"
                | "xlsx"
                | "pptx"
                | "pdf"
                | "jpg"
                | "jpeg"
                | "png"
                | "bmp"
                | "tif"
                | "tiff"
        )
    {
        return Err(Error::Unsupported);
    }
    Ok((name, ext))
}
fn parent(path: &Path) -> Result<&Path, Error> {
    let p = path.parent().ok_or(Error::Selection)?;
    if !ordinary(p).is_ok_and(|m| m.is_dir()) {
        return Err(Error::Selection);
    }
    Ok(p)
}
fn key(path: &Path) -> Result<[u8; 32], Error> {
    let canonical = parent(path)?
        .canonicalize()
        .map_err(|_| Error::Selection)?
        .join(path.file_name().ok_or(Error::Selection)?);
    #[cfg(windows)]
    let canonical = PathBuf::from(canonical.to_str().ok_or(Error::Selection)?.to_lowercase());
    Ok(Sha256::digest(canonical.as_os_str().as_encoded_bytes()).into())
}
fn exists(path: &Path) -> Result<bool, Error> {
    match path.symlink_metadata() {
        Ok(m) if m.is_file() && ordinary(path).is_ok() => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        _ => Err(Error::Selection),
    }
}
fn bytes(path: &Path, limit: u64) -> Result<Vec<u8>, Error> {
    load_bytes(path, limit).map_err(|_| Error::Unreadable)
}
fn handle(path: &Path) -> Result<Handle, Error> {
    Handle::from_path(path).map_err(|_| Error::Changed)
}
fn verified(path: &Path, limit: u64, expected: Evidence) -> Result<Evidence, Error> {
    let before = handle(path)?;
    let actual = Evidence::of(&bytes(path, limit)?);
    if handle(path)? != before {
        return Err(Error::Changed);
    }
    if actual != expected {
        return Err(Error::Different);
    }
    Ok(actual)
}

impl Input {
    fn current(&self) -> Result<(), Error> {
        if self.scope.role(&self.source).is_none() {
            return Err(Error::Stopped);
        }
        if handle(&self.source)? != self.input || handle(parent(&self.destination)?)? != self.folder
        {
            return Err(Error::Changed);
        }
        Ok(())
    }
    fn read(&self) -> Result<Vec<u8>, Error> {
        self.current()?;
        let content = bytes(&self.source, self.limit)?;
        if Evidence::of(&content) != self.expected {
            return Err(Error::Changed);
        }
        self.current()?;
        Ok(content)
    }
    fn actual(&self) -> Result<Option<Evidence>, Error> {
        self.current()?;
        let evidence = exists(&self.destination)?
            .then(|| verified(&self.destination, self.limit, self.expected))
            .transpose()?;
        self.current()?;
        Ok(evidence)
    }
}

/// The file picker is the only caller that supplies paths. Never accept
/// either path in the renderer protocol.
pub fn review(
    db: &Db,
    owner: &OrderContext,
    version: Version,
    step: &str,
    source: PathBuf,
    destination: PathBuf,
    mode: Mode,
) -> Result<Review, Error> {
    if !owner.is_live() {
        return Err(Error::Stopped);
    }
    let (from, ext) = names(&source)?;
    let (to, target_ext) = names(&destination)?;
    if ext != target_ext {
        return Err(Error::Unsupported);
    }
    let limit = Format::of(&source).max_bytes().ok_or(Error::Unsupported)?;
    let scope = DocumentScope::select(owner.clone(), vec![DocumentPick::file(source.clone())])
        .ok_or(Error::Stopped)?;
    if !ordinary(&source).is_ok_and(|m| m.is_file() && m.len() > 0 && m.len() <= limit) {
        return Err(Error::Unreadable);
    }
    let input = handle(&source)?;
    let folder = handle(parent(&destination)?)?;
    let src = key(&source)?;
    let dst = key(&destination)?;
    if src == dst {
        return Err(Error::Selection);
    }
    if scope.role(&source).is_none() {
        return Err(Error::Stopped);
    }
    let content = bytes(&source, limit)?;
    let expected = Evidence::of(&content);
    let identity = Identity::new(db, version, step, src, dst, expected)?;
    let mut info = Summary {
        attempt: 0,
        source: from.to_owned(),
        destination: to.to_owned(),
        bytes: content.len() as u64,
        reused: false,
    };
    let selection = Input {
        scope,
        source,
        destination,
        input,
        folder,
        limit,
        expected,
        identity,
    };
    let actual = selection.actual()?;
    if mode == Mode::Verify && actual.is_none() {
        return Err(Error::Gone);
    }
    match reconcile_effect(db, &selection.identity, actual)? {
        Decision::Ready(pending) => {
            info.attempt = pending.number();
            Ok(Review::Ready(Box::new(CopyPlan {
                input: selection,
                pending,
                info,
            })))
        }
        Decision::Verified(n) => {
            info.attempt = n;
            info.reused = true;
            selection.current()?;
            Ok(Review::Verified(info))
        }
    }
}
/// Clean up only the particular staging file we created, even if a
/// different application replaces it or the selected directory moves.
struct Stage<'a> {
    input: &'a Input,
    path: PathBuf,
    file: Handle,
    published: bool,
}
impl<'a> Stage<'a> {
    fn write(input: &'a Input, content: &[u8]) -> Result<Self, Error> {
        input.current()?;
        let (mut file, path) = tempfile::Builder::new()
            .prefix(".mika-copy-")
            .tempfile_in(parent(&input.destination)?)
            .and_then(|f| f.keep().map_err(|e| e.error))
            .map_err(|_| Error::Write)?;
        let owner = Handle::from_file(&file).map_err(|_| Error::Write)?;
        let stage = Self {
            input,
            path,
            file: owner,
            published: false,
        };
        input.current()?;
        file.write_all(content)
            .and_then(|_| file.sync_all())
            .map_err(|_| Error::Write)?;
        drop(file);
        if !stage.owned() {
            return Err(Error::Changed);
        }
        verified(&stage.path, input.limit, input.expected)?;
        Ok(stage)
    }
    fn owned(&self) -> bool {
        parent(&self.path)
            .and_then(handle)
            .is_ok_and(|h| h == self.input.folder)
            && ordinary(&self.path).is_ok_and(|m| m.is_file())
            && handle(&self.path).is_ok_and(|h| h == self.file)
    }
    fn commit(&mut self, allowed: &impl Fn() -> bool) -> Result<(), Error> {
        self.input.current()?;
        if !self.owned() || exists(&self.input.destination)? {
            return Err(Error::Changed);
        }
        if !allowed() || !self.input.scope.active() {
            return Err(Error::Stopped);
        }
        install_new(&self.path, &self.input.destination).map_err(|_| Error::Write)?;
        self.published = true;
        #[cfg(unix)]
        fs::File::open(parent(&self.input.destination)?)
            .and_then(|dir| dir.sync_all())
            .map_err(|_| Error::Uncertain)?;
        Ok(())
    }
}
impl Drop for Stage<'_> {
    fn drop(&mut self) {
        if !self.published && self.owned() {
            let _ = fs::remove_file(&self.path);
        }
    }
}
impl CopyPlan {
    pub fn summary(&self) -> Summary {
        self.info.clone()
    }
    pub fn publish(self, db: &Db, allowed: impl Fn() -> bool) -> Result<Summary, Error> {
        self.publish_at(db, allowed, |_| {})
    }
    fn publish_at(
        self,
        db: &Db,
        allowed: impl Fn() -> bool,
        mut checkpoint: impl FnMut(u8),
    ) -> Result<Summary, Error> {
        let Self {
            input,
            pending,
            mut info,
        } = self;
        if !allowed() {
            return Err(Error::Stopped);
        }
        let content = input.read()?;
        if let Some(actual) = input.actual()? {
            if !allowed() {
                return Err(Error::Stopped);
            }
            if let Decision::Verified(n) = reconcile_effect(db, &input.identity, Some(actual))? {
                info.attempt = n;
                info.reused = true;
                return Ok(info);
            }
            return Err(Error::Changed);
        }
        input.current()?;
        if !allowed() {
            return Err(Error::Stopped);
        }
        let begun = pending.begin(db)?;
        checkpoint(1);
        let result = (|| {
            if !allowed() {
                return Err(Error::Stopped);
            }
            let mut stage = Stage::write(&input, &content)?;
            input.read()?;
            stage.commit(&allowed)?;
            checkpoint(2);
            if !allowed() {
                return Err(Error::Stopped);
            }
            let actual = input.actual()?.ok_or(Error::Gone)?;
            input.read()?;
            begun.confirm(db, actual)?;
            Ok::<_, Error>(info)
        })();
        // Once begun, even a provider failure requires external evidence.
        result.map_err(|_| Error::Uncertain)
    }
}
