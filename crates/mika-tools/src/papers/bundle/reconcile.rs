//! A receipt never carries a path, a file handle, an access token or text.
//! One attempt covers the whole directory promotion.
use super::*;
use mika_core::{
    flow::Version,
    recovery::{self, Attempt, Evidence, Intent, Receipts},
    storage::Db,
};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy)]
pub struct History<'a> {
    pub db: &'a Db,
    pub version: Option<Version>,
}
fn refusal(error: recovery::Error) -> Error {
    match error {
        recovery::Error::CheckFirst => Error::CheckFirst,
        recovery::Error::Stale => Error::Stale,
        _ => Error::Receipt,
    }
}

fn folder_key(path: &Path) -> Result<[u8; 32]> {
    let parent = path.parent().ok_or(Error::Destination)?;
    publish::directory(parent)?;
    let canonical = parent
        .canonicalize()
        .map_err(|_| Error::Destination)?
        .join(path.file_name().ok_or(Error::Destination)?);
    #[cfg(windows)]
    let canonical = PathBuf::from(canonical.to_str().ok_or(Error::Destination)?.to_lowercase());
    Ok(Sha256::digest(canonical.as_os_str().as_encoded_bytes()).into())
}
fn framed(sum: &mut Sha256, bytes: &[u8]) {
    sum.update((bytes.len() as u64).to_le_bytes());
    sum.update(bytes);
}
pub(super) fn proof(dir: &Path, files: &Four) -> Result<Evidence> {
    let mut h = Sha256::new();
    h.update(b"mika/report/1");
    for bytes in files {
        framed(&mut h, bytes)
    }
    Ok(Evidence {
        folder: folder_key(dir)?,
        content: h.finalize().into(),
    })
}

impl<'a> History<'a> {
    pub(super) fn reserve(
        self,
        stage: &Staged,
        sources: &Sources,
        dest: &Path,
        extra: bool,
    ) -> Result<Attempt<'a>> {
        let mut source = Sha256::new();
        framed(&mut source, stage.report.period().iso().as_bytes());
        for group in std::iter::once(sources).chain(stage.templates.as_ref()) {
            source.update((group.scope().picks().len() as u64).to_le_bytes());
            for i in 0..group.scope().picks().len() {
                if !sources.scope().active() {
                    return Err(Error::Stopped);
                }
                let bytes = group.bytes(i, 12_000_000).map_err(|_| Error::Changed)?;
                framed(&mut source, &bytes)
            }
        }
        let intent = Intent {
            version: self.version,
            source: source.finalize().into(),
            base: folder_key(&dest.with_file_name(stage.folder()))?,
            expected: proof(dest, &stage.content)?,
            extra,
        };
        if !sources.scope().active() {
            return Err(Error::Stopped);
        }
        Receipts::new(self.db)
            .prepare(intent)
            .and_then(|p| p.begin())
            .map_err(refusal)
    }
}

/// Only a native folder selection can reach this function. Check the folder
/// fingerprint first, then read exactly four expected ordinary files twice.
/// Extra hidden lock files created by Office don't affect a previous receipt.
pub fn verify_output(db: &Db, id: u64, dir: &Path, live: impl Fn() -> bool) -> Result<bool> {
    if !live() {
        return Err(Error::Stopped);
    }
    let ledger = Receipts::new(db);
    if !ledger.expects(id, folder_key(dir)?).map_err(refusal)? {
        return Ok(false);
    }
    let read = || -> Result<Evidence> {
        if !live() {
            return Err(Error::Stopped);
        }
        publish::directory(dir)?;
        let mut files = Four::default();
        for (kind, slot) in Format::ALL.into_iter().zip(&mut files) {
            if !live() {
                return Err(Error::Stopped);
            }
            *slot = crate::document_probe::load_bytes(&dir.join(kind.name()), 24_000_000)
                .map_err(|_| Error::OutputChanged)?;
        }
        proof(dir, &files)
    };
    let seen = read()?;
    if read()? != seen {
        return Ok(false);
    }
    if !live() {
        return Err(Error::Stopped);
    }
    ledger.confirm(id, seen).map_err(refusal)
}

impl Desk {
    pub fn commit_recorded(
        &mut self,
        ticket: u64,
        parent: &Path,
        another: bool,
        history: History<'_>,
        current: impl Fn() -> bool,
    ) -> Result<BundleSaved> {
        if !current() {
            return Err(Error::Stopped);
        }
        self.recorded(ticket, parent, another, history, |_, _| {
            if current() {
                Ok(())
            } else {
                Err(Error::Stopped)
            }
        })
    }
    pub(super) fn recorded(
        &mut self,
        ticket: u64,
        parent: &Path,
        another: bool,
        history: History<'_>,
        hook: impl Fn(usize, &Path) -> Result<()>,
    ) -> Result<BundleSaved> {
        self.bundle_ready(ticket)?;
        let staged = self.staged.as_mut().ok_or(Error::Stale)?;
        staged.commit(&self.sources, parent, another, Some(history), hook)
    }
}
