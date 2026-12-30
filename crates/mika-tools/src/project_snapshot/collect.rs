use super::*;
use ignore::gitignore::Gitignore;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
};

struct Pass<'a> {
    scope: &'a ProjectScope,
    out: &'a Path,
    report: &'a mut Overview,
    buffers: BTreeMap<PathBuf, Option<&'a EditorBuffer>>,
    entries: usize,
    rules: Vec<Gitignore>,
    baseline: Option<git::Baseline>,
    stopped: bool,
}

impl Overview {
    fn skip(&mut self, root: Option<usize>, path: Option<String>, reason: Reason) {
        self.complete = false;
        self.skip_count += 1;
        if self.skips.len() < MAX_SKIPS {
            let path = path.filter(|s| {
                !matches!(reason, Reason::Private | Reason::Outside) && !filters::sensitive(s)
            });
            self.skips.push(Omission { root, path, reason });
        }
    }
}

pub(super) fn copy(
    scope: &ProjectScope,
    out: &Path,
    editors: &[EditorBuffer],
    report: &mut Overview,
) -> Result<(), Reason> {
    let mut pass = Pass {
        scope,
        out,
        report,
        buffers: BTreeMap::new(),
        entries: 0,
        rules: Vec::new(),
        baseline: None,
        stopped: false,
    };
    if editors.len() > MAX_FILES {
        return Err(Reason::Limit);
    }
    for buffer in editors {
        pass.check()?;
        if !scope.permits(&buffer.path) {
            pass.report.skip(None, None, Reason::Outside);
            continue;
        }
        pass.buffers
            .entry(buffer.path.clone())
            .and_modify(|item| *item = None)
            .or_insert(Some(buffer));
    }
    for (index, root) in scope.roots().iter().enumerate() {
        pass.check()?;
        pass.baseline = Some(git::Baseline::capture(scope, root));
        pass.walk(index, root, root, 0)?;
        let repo = pass
            .baseline
            .take()
            .ok_or(Reason::InvalidRoot)?
            .finish(scope, root)?;
        if matches!(repo.state, GitState::Unavailable | GitState::IndexOnly) {
            pass.report.complete = false;
        }
        pass.report.git.push(repo);
    }
    // A dirty file in a skipped directory must not be reintroduced after the walk.
    for _ in pass.buffers {
        pass.report.skip(None, None, Reason::Excluded);
    }
    Ok(())
}

impl Pass<'_> {
    fn check(&self) -> Result<(), Reason> {
        if self.scope.active() {
            Ok(())
        } else {
            Err(Reason::Revoked)
        }
    }
    fn relative(root: &Path, path: &Path) -> Option<String> {
        let name = path.strip_prefix(root).ok()?.to_str()?;
        Some(name.replace('\\', "/"))
    }
    fn ignore(&self, dir: &Path) -> Result<Option<Gitignore>, Reason> {
        let file = dir.join(".gitignore");
        if !self.scope.permits(&file) {
            return Err(Reason::IgnoreRules);
        }
        match fs::symlink_metadata(&file) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(Reason::IgnoreRules),
            _ => {}
        }
        let data = load_bytes(&file, 128 * 1024).map_err(|_| Reason::IgnoreRules)?;
        filters::ignore_at(dir, &data).map(Some)
    }
    fn walk(&mut self, index: usize, root: &Path, dir: &Path, depth: usize) -> Result<(), Reason> {
        self.check()?;
        if self.stopped {
            return Ok(());
        }
        let relative = Self::relative(root, dir);
        if depth > MAX_DEPTH {
            self.report.skip(Some(index), relative, Reason::Limit);
            return Ok(());
        }
        if !self.scope.permits(dir) {
            self.report.skip(Some(index), relative, Reason::Excluded);
            return Ok(());
        }
        if let Err(reason) = ordinary(dir) {
            self.report.skip(Some(index), relative, reason.into());
            return Ok(());
        }
        let before = self.rules.len();
        match self.ignore(dir) {
            Ok(Some(rules)) => self.rules.push(rules),
            Ok(None) => {}
            Err(reason) => {
                self.report.skip(Some(index), relative, reason);
                return Ok(());
            }
        }
        let mut files = BTreeSet::new();
        if let Ok(list) = fs::read_dir(dir) {
            for item in list {
                self.check()?;
                if self.entries >= MAX_ENTRIES {
                    self.report
                        .skip(Some(index), relative.clone(), Reason::Limit);
                    break;
                }
                self.entries += 1;
                match item {
                    Ok(e) => {
                        files.insert(e.path());
                    }
                    Err(_) => self.report.skip(Some(index), None, Reason::Unreadable),
                }
            }
            files.extend(
                self.buffers
                    .keys()
                    .filter(|p| p.parent() == Some(dir))
                    .cloned(),
            );
            for path in files {
                self.check()?;
                if self.stopped {
                    break;
                }
                if self.report.files.len() >= MAX_FILES || self.report.bytes >= MAX_BYTES {
                    self.report
                        .skip(Some(index), relative.clone(), Reason::Limit);
                    self.stopped = true;
                    break;
                }
                if let Err(reason) = self.entry(index, root, &path, depth) {
                    if matches!(reason, Reason::Revoked | Reason::CopyFailed) {
                        return Err(reason);
                    }
                    self.report
                        .skip(Some(index), Self::relative(root, &path), reason);
                }
            }
        } else {
            self.report.skip(Some(index), relative, Reason::Unreadable);
        }
        self.rules.truncate(before);
        Ok(())
    }
    fn entry(
        &mut self,
        index: usize,
        root: &Path,
        path: &Path,
        depth: usize,
    ) -> Result<(), Reason> {
        let buffer = self.buffers.remove(path);
        if !self.scope.permits(path) {
            return Err(Reason::Excluded);
        }
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or(Reason::Excluded)?;
        let meta = match fs::symlink_metadata(path) {
            Ok(meta) => Some(meta),
            Err(e) if buffer.is_some() && e.kind() == std::io::ErrorKind::NotFound => None,
            Err(_) => return Err(Reason::Unreadable),
        };
        if meta.as_ref().is_some_and(crate::document_probe::linked) {
            return Err(Reason::Linked);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta
                .as_ref()
                .is_some_and(|m| m.file_attributes() & 0x6 != 0)
            {
                return Err(Reason::Private);
            }
        }
        let dir = meta.as_ref().is_some_and(|m| m.is_dir());
        filters::name(name, dir)?;
        if filters::ignored(&self.rules, path, dir) {
            return Err(Reason::Ignored);
        }
        if dir {
            return self.walk(index, root, path, depth + 1);
        }
        let buffer = match buffer {
            Some(None) => return Err(Reason::Conflict),
            x => x.flatten(),
        };
        let original = match meta {
            Some(m) if !m.is_file() => return Err(Reason::Unsupported),
            Some(_) => Some(load_bytes(path, MAX_FILE as u64)?),
            None => None,
        };
        self.check()?;
        let disk = original.as_deref().map(filters::inspect).transpose()?;
        let (editor, body, active) = if let Some(b) = buffer {
            if b.base
                .as_ref()
                .is_some_and(|base| disk.as_ref().map(|v| &v.sha256) != Some(base))
            {
                return Err(Reason::Conflict);
            }
            (
                Some(b.version),
                b.bytes.as_slice(),
                filters::inspect(&b.bytes)?,
            )
        } else {
            (
                None,
                original.as_deref().ok_or(Reason::Unreadable)?,
                disk.clone().ok_or(Reason::Unreadable)?,
            )
        };
        if self.report.bytes + body.len() > MAX_BYTES {
            return Err(Reason::Limit);
        }
        self.check()?;
        let relative = Self::relative(root, path).ok_or(Reason::Outside)?;
        let copy = self.out.join(index.to_string()).join(&relative);
        let parent = copy.parent().ok_or(Reason::CopyFailed)?;
        fs::create_dir_all(parent).map_err(|_| Reason::CopyFailed)?;
        ordinary(parent).map_err(|_| Reason::CopyFailed)?;
        let mut file = fs::File::options()
            .write(true)
            .create_new(true)
            .open(&copy)
            .map_err(|_| Reason::CopyFailed)?;
        file.write_all(body).map_err(|_| Reason::CopyFailed)?;
        drop(file);
        self.check()?;
        let id = self.report.files.len();
        self.report.bytes += body.len();
        self.report.files.push(FileRecord {
            id,
            root: index,
            vcs: self
                .baseline
                .as_ref()
                .ok_or(Reason::InvalidRoot)?
                .compare(&relative, original.as_deref()),
            path: relative,
            disk,
            editor,
            active,
        });
        Ok(())
    }
}
