//! Startup check for a development build. Do this before the journal, TOML
//! loader or any SQLite connection. Even a read-only SQLite connection can
//! create -wal and -shm files in a writable folder.
use crate::storage::{LEGACY_SCHEMA, SCHEMA};
use std::{
    fs::{self, File},
    io::{ErrorKind, Read},
    path::Path,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ProfileBlock {
    PreviousRelease,
    Unverified,
}

/// Only check the supplied location. Never look for other profiles, create a
/// folder, take a SQLite lock, repair a file or replay a transaction here.
/// A fresh profile has no database. A known development schema can continue
/// through ordinary SQLite recovery and any outstanding dev migrations.
pub fn check_development_profile(database: &Path) -> Result<(), ProfileBlock> {
    use ProfileBlock::*;
    match fs::symlink_metadata(database) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        Ok(meta) if meta.is_file() && meta.len() >= 512 => {}
        _ => return Err(Unverified),
    }
    let mut header = [0; 100];
    File::open(database)
        .and_then(|mut file| file.read_exact(&mut header))
        .map_err(|_| Unverified)?;
    if !header.starts_with(b"SQLite format 3\0") {
        return Err(Unverified);
    }
    // SQLite format 3, database header §1.3.14. A zero or ambiguous
    // checkpoint is not proof that this is a development profile.
    let version = u32::from_be_bytes([header[60], header[61], header[62], header[63]]) as usize;
    match version {
        1..=LEGACY_SCHEMA => Err(PreviousRelease),
        0 => Err(Unverified),
        v if v > SCHEMA => Err(Unverified),
        _ => Ok(()),
    }
}
