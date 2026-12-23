//! Writer lock for the `.pmat` index.
//!
//! Writers take a kernel `flock` on `<pmat_dir>/index.lock` without blocking.
//! A busy lock means another writer is already rebuilding, so the caller skips
//! its write and serves what is on disk. The lock is held by the open file, so
//! a 0-byte `index.lock` left by a dead process holds nothing and never blocks.
//! Readers take no lock at all.

use fs2::FileExt;
use std::fs::{File, OpenOptions};
use std::path::Path;

/// An exclusive `flock` on an open file, held until the guard is dropped.
#[derive(Debug)]
pub(crate) struct LockGuard(File);

impl LockGuard {
    /// Take the lock on `file` without waiting. `Ok(None)` means it is held elsewhere.
    pub(crate) fn try_take(file: File) -> std::io::Result<Option<Self>> {
        match file.try_lock_exclusive() {
            Ok(()) => Ok(Some(Self(file))),
            Err(e) if is_contended(&e) => Ok(None),
            Err(e) => Err(e),
        }
    }
}

impl Drop for LockGuard {
    /// Closing the file is not enough: the lock lives until every copy of the
    /// descriptor is closed, and a process that another thread is starting holds a
    /// copy until it execs.
    fn drop(&mut self) {
        let _ = FileExt::unlock(&self.0);
    }
}

/// Whether a failed try-lock failed because the lock is held elsewhere.
fn is_contended(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::WouldBlock
        || e.raw_os_error() == fs2::lock_contended_error().raw_os_error()
}

/// Try to take the index writer lock without waiting.
///
/// `Ok(Some(guard))` holds the lock until `guard` is dropped; `Ok(None)` means a
/// live writer holds it; `Err` means the lock file itself could not be opened.
pub(crate) fn try_writer_lock(index_path: &Path) -> std::io::Result<Option<LockGuard>> {
    crate::utils::pmat_cache_dir::ensure_parent_dir(index_path)?;
    LockGuard::try_take(
        OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(index_path.with_file_name("index.lock"))?,
    )
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    /// A process that another thread is starting holds a copy of every open descriptor
    /// until it execs. `try_clone` makes such a copy and keeps it.
    #[test]
    fn a_dropped_guard_frees_the_lock_while_its_descriptor_has_a_copy() {
        let dir = tempfile::TempDir::new().expect("a temp dir for the test");
        let index_path = dir.path().join(".pmat/context.idx");
        let take = || try_writer_lock(&index_path).expect("the lock file must open");

        let guard = take().expect("nobody holds the lock yet");
        let _copy = guard.0.try_clone().expect("copy the descriptor");
        assert!(take().is_none(), "a live guard must hold the lock");

        drop(guard);
        assert!(
            take().is_some(),
            "a dropped guard must free the lock at once"
        );
    }
}
