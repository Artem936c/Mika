//! Publish by moving a verified sibling directory into an absent name.
//! Never fall back to four independent copies or a replacing rename.
use super::*;
use crate::document_probe::{load_bytes, ordinary};
use std::{fs, io::Write};

#[derive(Clone, Serialize)]
pub struct BundleSaved {
    pub folder: String,
    pub reused: bool,
    pub kopecks: i64,
    pub delta: i64,
}
pub(super) struct Published {
    folder: PathBuf,
    receipt: BundleSaved,
}

pub(super) fn promote(from: &Path, to: &Path) -> Result<()> {
    crate::read_guard::install_new(from, to).map_err(|_| Error::BundleConflict)
}
pub(super) fn directory(p: &Path) -> Result<()> {
    if !ordinary(p).is_ok_and(|m| m.is_dir()) {
        return Err(Error::Destination);
    }
    Ok(())
}
fn exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(Error::Destination),
    }
}
fn identical(dir: &Path, data: &Four) -> Result<Four> {
    directory(dir)?;
    let entries = fs::read_dir(dir)
        .map_err(|_| Error::Destination)?
        .take(5)
        .count();
    if entries != 4 {
        return Err(Error::BundleConflict);
    }
    known_outputs(dir, data)
}

// Office creates additional lock files in a directory after opening a result.
// For an existing receipt verify only its four files without listing siblings.
fn known_outputs(dir: &Path, data: &Four) -> Result<Four> {
    directory(dir)?;
    let mut actual = Four::default();
    for ((kind, expected), slot) in Format::ALL.into_iter().zip(data).zip(&mut actual) {
        *slot = load_bytes(&dir.join(kind.name()), expected.len() as u64)
            .map_err(|_| Error::BundleConflict)?;
        if slot != expected {
            return Err(Error::BundleConflict);
        }
    }
    Ok(actual)
}
fn flush(dir: &Path) -> Result<()> {
    #[cfg(target_os = "linux")]
    if fs::File::open(dir).and_then(|f| f.sync_all()).is_err() {
        return Err(Error::Write);
    }
    #[cfg(not(target_os = "linux"))]
    let _ = dir;
    Ok(())
}
impl Staged {
    pub(super) fn commit(
        &mut self,
        sources: &Sources,
        parent: &Path,
        another: bool,
        history: Option<History<'_>>,
        hook: impl Fn(usize, &Path) -> Result<()>,
    ) -> Result<BundleSaved> {
        let claims = self.claims.as_ref().ok_or(Error::Cover)?;
        self.verify_inputs(sources)?;
        directory(parent)?;
        if let Some(previous) = &self.saved {
            if previous.folder.parent() != Some(parent) {
                return Err(Error::BundleConflict);
            }
            identical(&previous.folder, &self.content)?;
            self.verify_inputs(sources)?;
            hook(5, &previous.folder)?;
            if let Some(h) = history {
                mika_core::recovery::Receipts::new(h.db)
                    .reused(reconcile::proof(&previous.folder, &self.content)?)
                    .map_err(|_| Error::Receipt)?;
            }
            return Ok(BundleSaved {
                reused: true,
                ..previous.receipt.clone()
            });
        }
        let seed = self.folder();
        let mut name = seed.clone();
        let mut destination = parent.join(&name);
        if another {
            for id in 2..=200 {
                name = format!("{seed} ({id})");
                destination = parent.join(&name);
                if !exists(&destination)? {
                    break;
                }
            }
        }
        let mut attempt = None;
        let reused = exists(&destination)?;
        if reused {
            if another {
                return Err(Error::BundleConflict);
            }
            let current = identical(&destination, &self.content)?;
            let (_, readers) = self.read(sources, &current)?;
            self.check(sources, claims, &readers)?;
            hook(5, &destination)?;
            if let Some(h) = history {
                mika_core::recovery::Receipts::new(h.db)
                    .reused(reconcile::proof(&destination, &current)?)
                    .map_err(|_| Error::Receipt)?;
            }
        } else {
            if let Some(h) = history {
                attempt = Some(h.reserve(self, sources, &destination, another)?);
            }
            let mut promoting = false;
            let write = (|| -> Result<()> {
                if !sources.scope().active() {
                    return Err(Error::Stopped);
                }
                let mut staged = scratch::Scratch::start(parent)?;
                let temp = staged.path().to_path_buf();
                let folder = temp.as_path();
                for (i, (kind, contents)) in Format::ALL.into_iter().zip(&self.content).enumerate()
                {
                    if !sources.scope().active() {
                        return Err(Error::Stopped);
                    }
                    let mut file = staged.create(kind.name())?;
                    file.write_all(contents)
                        .and_then(|_| file.sync_all())
                        .map_err(|_| Error::Write)?;
                    drop(file);
                    hook(i, folder)?;
                }
                flush(folder)?;
                let fresh = identical(folder, &self.content)?;
                let (_, readers) = self.read(sources, &fresh)?;
                hook(4, folder)?;
                // Repeat byte and scope checks after potentially slow Office/PDF parsing.
                identical(folder, &self.content)?;
                directory(parent)?;
                if exists(&destination)? {
                    return Err(Error::BundleConflict);
                }
                self.check(sources, claims, &readers)?;
                hook(5, folder)?;
                promoting = true;
                staged.finish(&destination)
            })();
            if let Err(e) = write {
                if let Some(started) = attempt {
                    if promoting {
                        started.unknown()
                    } else {
                        started.not_done()
                    }
                    .map_err(|_| Error::Receipt)?;
                }
                return Err(e);
            }
        }
        let receipt = BundleSaved {
            folder: name,
            reused,
            kopecks: self.sales.total,
            delta: self.sales.delta,
        };
        self.saved = Some(Published {
            folder: destination.clone(),
            receipt: receipt.clone(),
        });
        // The directory is already visible. Keep the exact receipt even
        // if the last durability barrier fails, so retry cannot duplicate it.
        if !reused {
            flush(parent)?;
            if let Some(started) = attempt {
                hook(6, &destination)?;
                if !sources.scope().active() {
                    return Err(Error::Stopped);
                }
                let actual = known_outputs(&destination, &self.content)?;
                let proof = reconcile::proof(&destination, &actual)?;
                hook(7, &destination)?;
                if !sources.scope().active() {
                    return Err(Error::Stopped);
                }
                started.checked(proof).map_err(|_| Error::CheckFirst)?;
            }
        }
        Ok(receipt)
    }
}

impl Desk {
    /// Short-lived proof for the local chat and desktop tile. Reading a
    /// summary never authorizes a write. Publication validates everything anew.
    pub fn attest_report(&self, ticket: Option<u64>) -> Result<()> {
        if !self.live() {
            return Err(Error::Stopped);
        }
        if self
            .review
            .as_ref()
            .is_none_or(|v| v.totals.is_none() || !v.issues.is_empty())
        {
            return Err(Error::Missing);
        }
        if self.staged.as_ref().map(|d| d.ticket) != ticket {
            return Err(Error::Stale);
        }
        if let Some(d) = &self.staged {
            d.verify_inputs(&self.sources)?;
            if let Some(s) = &d.saved {
                known_outputs(&s.folder, &d.content).map_err(|_| Error::OutputChanged)?;
            }
        } else {
            for i in 0..self.sources.scope().picks().len() {
                self.sources
                    .bytes(i, 8_000_000)
                    .map_err(|_| Error::Changed)?;
            }
        }
        if !self.live() {
            return Err(Error::Stopped);
        }
        Ok(())
    }
    pub fn open_result(
        &self,
        ticket: u64,
        kind: Format,
        open: impl FnOnce(&Path) -> Result<()>,
    ) -> Result<()> {
        self.attest_report(Some(ticket))?;
        let stage = self.staged.as_ref().ok_or(Error::Stale)?;
        let saved = stage.saved.as_ref().ok_or(Error::Missing)?;
        let path = saved.folder.join(kind.name());
        if !self.live() {
            return Err(Error::Stopped);
        }
        open(&path)
    }
    pub fn commit_bundle(
        &mut self,
        ticket: u64,
        parent: &Path,
        another: bool,
    ) -> Result<BundleSaved> {
        self.commit_bundle_while(ticket, parent, another, || true)
    }
    pub fn published(&self) -> bool {
        self.staged.as_ref().is_some_and(|d| d.saved.is_some())
    }
    pub fn commit_bundle_while(
        &mut self,
        ticket: u64,
        parent: &Path,
        another: bool,
        current: impl Fn() -> bool,
    ) -> Result<BundleSaved> {
        if !current() {
            return Err(Error::Stopped);
        }
        self.publish(ticket, parent, another, |_, _| {
            if current() {
                Ok(())
            } else {
                Err(Error::Stopped)
            }
        })
    }
    pub(super) fn publish(
        &mut self,
        ticket: u64,
        parent: &Path,
        another: bool,
        hook: impl Fn(usize, &Path) -> Result<()>,
    ) -> Result<BundleSaved> {
        self.bundle_ready(ticket)?;
        let draft = self.staged.as_mut().ok_or(Error::Stale)?;
        draft.commit(&self.sources, parent, another, None, hook)
    }
}
