use super::{Error, Result};
use crate::document_probe::{load_bytes, ordinary};
use serde::Serialize;
use std::{io::Write, path::Path};

#[derive(Clone, Serialize)]
pub struct Saved {
    pub name: String,
    pub bytes: usize,
}

pub(super) fn destination(path: &Path) -> Result<&Path> {
    if !mika_core::document_scope::absolute_path(path)
        || !matches!(path.symlink_metadata(),Err(e) if e.kind()==std::io::ErrorKind::NotFound)
    {
        return Err(Error::Destination);
    }
    let folder = path.parent().ok_or(Error::Destination)?;
    if !ordinary(folder).is_ok_and(|m| m.is_dir()) {
        return Err(Error::Destination);
    }
    Ok(folder)
}

/// Neither the picker overwrite prompt nor a prior save grants permission
/// to replace an existing file. Publish a verified sibling without clobbering.
pub(crate) fn fresh(
    path: &Path,
    ext: &str,
    bytes: &[u8],
    verify: impl FnOnce(&[u8]) -> Result<()>,
) -> Result<Saved> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or(Error::Destination)?
        .to_string();
    if !path
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case(ext))
    {
        return Err(Error::Destination);
    }
    let folder = destination(path)?;
    let mut file = tempfile::Builder::new()
        .prefix(".mika-")
        .tempfile_in(folder)
        .map_err(|_| Error::Write)?;
    file.write_all(bytes)
        .and_then(|_| file.as_file().sync_all())
        .map_err(|_| Error::Write)?;
    let tmp = file.into_temp_path();
    let read = load_bytes(&tmp, bytes.len() as u64).map_err(|_| Error::Write)?;
    if read != bytes {
        return Err(Error::Write);
    }
    destination(path)?;
    verify(&read)?;
    tmp.persist_noclobber(path)
        .map_err(|_| Error::Destination)?;
    Ok(Saved {
        name,
        bytes: bytes.len(),
    })
}
