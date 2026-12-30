//! Only a numbered file that passed the initial review can receive a buffer.
//! All original paths come from the native picker + the enumerated file list.
use super::*;
use std::io::Write;

#[derive(Clone)]
pub(crate) struct Target {
    pub scope: ProjectScope,
    pub closed: CancellationToken,
    pub key: u64,
    pub file: usize,
    pub root: PathBuf,
    pub path: PathBuf,
    pub disk: Version,
    pub base: Version,
    pub editor: Option<u64>,
}

impl Target {
    pub fn active(&self) -> bool {
        !self.closed.is_cancelled() && self.scope.permits(&self.path)
    }

    pub fn check_disk(&self) -> Result<(), Reason> {
        if !self.active() {
            return Err(Reason::Revoked);
        }
        let source = load_bytes(&self.path, MAX_FILE as u64)?;
        if hash(&source) != self.disk.sha256 {
            return Err(Reason::Changed);
        }
        if !self.active() {
            return Err(Reason::Revoked);
        }
        Ok(())
    }

    /// Some IDEs expose LF offsets even for CRLF files. Keep the original
    /// encoding, BOM and newline style. Never guess how to restore mixed EOL.
    pub fn encode(&self, text: &str) -> Result<(Vec<u8>, Version), Reason> {
        if text.len() > MAX_FILE {
            return Err(Reason::TooLarge);
        }
        let normalized;
        let text = match self.disk.lines {
            Lines::Crlf if !text.contains('\r') => {
                normalized = text.replace('\n', "\r\n");
                normalized.as_str()
            }
            Lines::Cr if !text.contains('\r') => {
                normalized = text.replace('\n', "\r");
                normalized.as_str()
            }
            _ => text,
        };
        let bytes = match self.disk.encoding {
            Encoding::Utf8 => text.as_bytes().to_vec(),
            Encoding::Utf8Bom => [b"\xef\xbb\xbf".as_slice(), text.as_bytes()].concat(),
            Encoding::Utf16Le => std::iter::once(0xfeff)
                .chain(text.encode_utf16())
                .flat_map(u16::to_le_bytes)
                .collect(),
            Encoding::Utf16Be => std::iter::once(0xfeff)
                .chain(text.encode_utf16())
                .flat_map(u16::to_be_bytes)
                .collect(),
        };
        let version = filters::inspect(&bytes)?;
        if version.encoding != self.disk.encoding
            || (self.disk.lines == Lines::Mixed && self.disk.sha256 != version.sha256)
            || (self.disk.lines != Lines::None
                && version.lines != Lines::None
                && self.disk.lines != version.lines)
        {
            return Err(Reason::Unsupported);
        }
        Ok((bytes, version))
    }
}

pub(crate) fn visible(s: &str) -> bool {
    !s.is_empty()
        && !filters::sensitive(s)
        && !s.chars().any(|c| {
            (c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
                || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}

impl ProjectReviews {
    #[cfg(test)]
    pub(crate) fn has_editor(&self, key: u64, file: usize) -> bool {
        self.0
            .lock()
            .as_ref()
            .filter(|s| s.key == key)
            .and_then(|s| s.snapshot.as_ref())
            .is_some_and(|s| s.editor_paired(file))
    }

    pub(crate) fn ide_target(&self, key: u64, file: usize) -> Result<Target, Reason> {
        self.paired_target(key, file).map(|(target, _)| target)
    }

    /// The editor and the transfer check acquire the same review lock. An
    /// active lease covers pairing, all reads and any write still in flight.
    pub(crate) fn paired_target(
        &self,
        key: u64,
        file: usize,
    ) -> Result<(Target, Arc<AtomicBool>), Reason> {
        let state = self.0.lock();
        let session = state
            .as_ref()
            .filter(|s| s.key == key && !s.close.is_cancelled())
            .ok_or(Reason::Revoked)?;
        let copy = session
            .snapshot
            .as_ref()
            .filter(|s| s.active())
            .ok_or(Reason::Revoked)?;
        let record = copy
            .report
            .files
            .get(file)
            .filter(|f| f.id == file)
            .ok_or(Reason::Outside)?;
        let root = copy
            .scope
            .roots()
            .get(record.root)
            .ok_or(Reason::Outside)?
            .clone();
        let path = record
            .path
            .split('/')
            .fold(root.clone(), |path, part| path.join(part));
        let target = Target {
            scope: copy.scope.clone(),
            closed: session.close.clone(),
            key,
            file,
            root,
            path,
            disk: record.disk.clone().ok_or(Reason::Unsupported)?,
            base: record.active.clone(),
            editor: record.editor,
        };
        copy.read_file(file)?;
        target.check_disk()?;
        let lease = copy.editor_leases.get(file).ok_or(Reason::Outside)?.clone();
        Ok((target, lease))
    }

    pub(crate) fn adopt_ide(
        &self,
        target: &Target,
        version: u64,
        text: &str,
    ) -> Result<Overview, Reason> {
        let (bytes, next) = target.encode(text)?;
        let mut state = self.0.lock();
        let session = state
            .as_mut()
            .filter(|s| s.key == target.key)
            .ok_or(Reason::Revoked)?;
        let copy = session.snapshot.as_ref().ok_or(Reason::Revoked)?;
        let old = copy.report.files.get(target.file).ok_or(Reason::Outside)?;
        if copy.scope.owner() != target.scope.owner()
            || old.id != target.file
            || old.active != target.base
            || old.editor != target.editor
            || old.editor.is_some_and(|v| v >= version)
        {
            return Err(Reason::Conflict);
        }
        let total = copy.report.bytes - old.active.bytes + next.bytes;
        if total > MAX_BYTES {
            return Err(Reason::Limit);
        }
        copy.read_file(target.file)?;
        let path = copy.copy_path().join(old.root.to_string()).join(&old.path);
        let parent = path.parent().ok_or(Reason::CopyFailed)?;
        ordinary(parent)?;
        let mut pending =
            tempfile::NamedTempFile::new_in(parent).map_err(|_| Reason::CopyFailed)?;
        pending.write_all(&bytes).map_err(|_| Reason::CopyFailed)?;
        pending.flush().map_err(|_| Reason::CopyFailed)?;
        let copy = session.update_copy()?;
        target.check_disk()?;
        copy.read_file(target.file)?;
        pending.persist(&path).map_err(|_| Reason::CopyFailed)?;
        let record = &mut copy.report.files[target.file];
        record.editor = Some(version);
        record.active = next;
        copy.report.bytes = total;
        copy.read_file(target.file)?;
        Ok(copy.report.clone())
    }
}
