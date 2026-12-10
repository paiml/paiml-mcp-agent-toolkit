//! Writer lock for the `.pmat` index.
//!
//! Writers take a kernel `flock` on `<pmat_dir>/index.lock` without blocking.
//! A busy lock means another writer is already rebuilding, so the caller skips
//! its write and serves what is on disk. The lock is held by the open file, so
//! a 0-byte `index.lock` left by a dead process holds nothing and never blocks.
//! Readers take no lock at all.

use fs2::FileExt;
use std::fs::{File, OpenOptions};
use std::io::ErrorKind;
use std::path::Path;

/// Try to take the index writer lock without waiting.
///
/// `Ok(Some(file))` holds the lock until `file` is dropped; `Ok(None)` means a
/// live writer holds it; `Err` means the lock file itself could not be opened.
pub(super) fn try_writer_lock(index_path: &Path) -> std::io::Result<Option<File>> {
    crate::utils::pmat_cache_dir::ensure_parent_dir(index_path)?;
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(index_path.with_file_name("index.lock"))?;
    match file.try_lock_exclusive() {
        Ok(()) => Ok(Some(file)),
        Err(e) if e.kind() == ErrorKind::WouldBlock => Ok(None),
        Err(e) => Err(e),
    }
}
