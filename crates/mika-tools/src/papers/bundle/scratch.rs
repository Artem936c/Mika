//! A draft directory is visible to other local programs. Cleanup owns only
//! the objects we created. In particular, never recursively delete by path.
use super::{Error, Path, PathBuf, Result};
use crate::read_guard::Handle;

use std::fs::{self, File};

pub(super) struct Scratch {
    path: PathBuf,
    dir: Handle,
    files: Vec<(PathBuf, Handle)>,
    published: bool,
}

impl Scratch {
    pub fn start(parent: &Path) -> Result<Self> {
        let path = tempfile::Builder::new()
            .prefix(".mika-report-")
            .tempdir_in(parent)
            .map_err(|_| Error::Write)?
            .keep();
        let dir = Handle::from_path(&path).map_err(|_| Error::Write)?;
        Ok(Self {
            path,
            dir,
            files: Vec::new(),
            published: false,
        })
    }
    fn current(&self) -> bool {
        super::publish::directory(&self.path).is_ok()
            && Handle::from_path(&self.path).is_ok_and(|h| h == self.dir)
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn create(&mut self, name: &'static str) -> Result<File> {
        if !self.current() {
            return Err(Error::Write);
        }
        let path = self.path.join(name);
        let file = File::create_new(&path).map_err(|_| Error::Write)?;
        let handle = Handle::from_file(&file).map_err(|_| Error::Write)?;
        self.files.push((path, handle));
        Ok(file)
    }
    pub fn finish(&mut self, dest: &Path) -> Result<()> {
        if !self.current() || self.files.len() != 4 || self.files.iter().any(|(p, h)| !owned(p, h))
        {
            return Err(Error::BundleConflict);
        }
        super::publish::promote(&self.path, dest)?;
        self.published = true;
        Ok(())
    }
}

fn owned(file: &Path, created: &Handle) -> bool {
    crate::document_probe::ordinary(file).is_ok_and(|m| m.is_file())
        && Handle::from_path(file).is_ok_and(|h| h == *created)
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if self.published {
            return;
        }
        for (file, h) in &self.files {
            if self.current() && owned(file, h) {
                let _ = fs::remove_file(file);
            }
        }
        self.files.clear();
        if self.current() {
            // Fails harmlessly when something else was added.
            let _ = fs::remove_dir(&self.path);
        }
    }
}
