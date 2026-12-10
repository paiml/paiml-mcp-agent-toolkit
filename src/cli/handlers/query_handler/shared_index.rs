//! Shared base index: one index per repository, kept in the git common dir and
//! read in place by every worktree of that repository that has no `.pmat/`.
//!
//! `pmat index --publish-shared` writes the base (temp, fsync, rename). Queries
//! only read it. A query never writes into the base, never deletes it, and
//! never creates its own `.pmat/`. A base stamped with another HEAD is still
//! served; the files that differ are reported by [`changed_files_since_base`]
//! for the overlay. A refresh is the timer's job, never the query's.

use super::indexing;
use crate::services::agent_context::AgentContextIndex;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Environment variable overriding the base directory.
pub(super) const SHARED_INDEX_DIR_ENV: &str = "PMAT_SHARED_INDEX_DIR";

/// Name of the base's HEAD stamp file, written last by publish.
const HEAD_STAMP: &str = "source-head";

/// Base directory for `project`: `PMAT_SHARED_INDEX_DIR` when set, otherwise
/// `<git-common-dir>/pmat`. `None` when `project` is not in a git repository.
pub(super) fn shared_base_dir(project: &Path) -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os(SHARED_INDEX_DIR_ENV) {
        return Some(PathBuf::from(dir));
    }
    let common = git_output(project, &["rev-parse", "--git-common-dir"])?;
    let common = PathBuf::from(common);
    let common = if common.is_absolute() {
        common
    } else {
        project.join(common)
    };
    Some(common.join("pmat"))
}

/// The base index for `project`, read in place, with its `project_root`
/// rewritten in memory to `project`. `None` when the base is absent or
/// unusable. Nothing is written or deleted, and a corrupt base stays on disk.
pub(super) fn load_shared_base(project: &Path, base_dir: &Path) -> Option<AgentContextIndex> {
    let root = project.canonicalize().ok()?.display().to_string();
    AgentContextIndex::load_read_only(&base_dir.join("context.idx"), &root).ok()
}

/// The shared base to read in place when there is no local index and no `--rebuild`.
/// Nothing is written locally and the base is never touched. `None` means the caller
/// builds or loads its own index as before.
pub(super) fn shared_fallback(
    project: &Path,
    index_path: &Path,
    rebuild_index: bool,
    quiet: bool,
) -> Option<AgentContextIndex> {
    if rebuild_index || index_path.exists() || index_path.with_extension("db").exists() {
        return None;
    }
    let base = shared_base_dir(project)?;
    let shared = load_shared_base(project, &base)?;
    if !quiet {
        eprintln!("Using shared index from {:?}", base);
    }
    Some(shared)
}

/// Files that differ between the base's HEAD and `project`'s working tree:
/// committed changes since the base HEAD, tracked dirty files, and untracked
/// files. Paths are absolute. Consumed by the overlay (Q7).
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn changed_files_since_base(project: &Path, base_head: &str) -> Vec<PathBuf> {
    let listings = [
        vec!["diff", "--name-only", base_head, "HEAD"],
        vec!["diff", "--name-only", "HEAD"],
        vec!["ls-files", "--others", "--exclude-standard"],
    ];
    let mut changed = std::collections::BTreeSet::new();
    for args in &listings {
        if let Some(out) = git_output(project, args) {
            changed.extend(out.lines().map(|line| project.join(line)));
        }
    }
    changed.into_iter().collect()
}

/// Write the index of `project` into `base_dir`, stamped with its HEAD.
///
/// Builds into a staging directory, fsyncs, then renames: the database first,
/// the manifest directory next, the HEAD stamp last. Holds the index build lock
/// for the whole publish so two publishers cannot interleave.
pub(super) fn publish_index_to_shared(project: &Path, base_dir: &Path) -> Result<PathBuf, String> {
    let head = git_output(project, &["rev-parse", "HEAD"])
        .ok_or_else(|| format!("{} has no HEAD to stamp", project.display()))?;
    with_build_lock(base_dir, || publish_locked(project, base_dir, &head))?;
    Ok(base_dir.join("context.db"))
}

/// Run `publish` while holding the index build lock of `base_dir`.
fn with_build_lock(
    base_dir: &Path,
    publish: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    std::fs::create_dir_all(base_dir).map_err(|e| format!("create {}: {e}", base_dir.display()))?;
    let _lock = indexing::acquire_index_build_lock(&base_dir.join("context.idx"))
        .map_err(|e| format!("lock the shared base: {e}"))?;
    publish()
}

/// Stage, then install, the index of `project` into `base_dir`. The caller holds the build lock.
fn publish_locked(project: &Path, base_dir: &Path, head: &str) -> Result<(), String> {
    let staging = base_dir.join(format!("staging-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    let built = build_staging(project, &staging, head);
    let renamed = built.and_then(|()| install_staged(&staging, base_dir));
    let _ = std::fs::remove_dir_all(&staging);
    renamed
}

/// Build the index of `project` and its HEAD stamp into `staging`, then fsync
/// every file that publish will rename into place.
fn build_staging(project: &Path, staging: &Path, head: &str) -> Result<(), String> {
    std::fs::create_dir_all(staging).map_err(|e| format!("create staging: {e}"))?;
    AgentContextIndex::build(project).and_then(|index| index.save(&staging.join("context.idx")))?;
    std::fs::write(staging.join(HEAD_STAMP), format!("{head}\n"))
        .map_err(|e| format!("write stamp: {e}"))?;
    fsync_all(&[
        staging.join("context.db"),
        staging.join("context.idx/manifest.json"),
        staging.join(HEAD_STAMP),
    ])
}

/// Flush each file to disk, failing on the first one that cannot be synced.
fn fsync_all(files: &[PathBuf]) -> Result<(), String> {
    files.iter().try_for_each(|file| {
        std::fs::File::open(file)
            .and_then(|f| f.sync_all())
            .map_err(|e| format!("fsync {}: {e}", file.display()))
    })
}

/// Move the staged database, index and HEAD stamp into `base_dir`, in that order.
fn install_staged(staging: &Path, base_dir: &Path) -> Result<(), String> {
    rename_into_place(&staging.join("context.db"), &base_dir.join("context.db"))
        .and_then(|()| {
            rename_into_place(&staging.join("context.idx"), &base_dir.join("context.idx"))
        })
        .and_then(|()| rename_into_place(&staging.join(HEAD_STAMP), &base_dir.join(HEAD_STAMP)))
}

/// Move `from` over `to`, replacing a directory `to` if one is there.
fn rename_into_place(from: &Path, to: &Path) -> Result<(), String> {
    if to.is_dir() {
        std::fs::remove_dir_all(to).map_err(|e| format!("remove {}: {e}", to.display()))?;
    }
    std::fs::rename(from, to).map_err(|e| format!("rename into {}: {e}", to.display()))
}

/// HEAD commit stamped on the base in `base_dir`, if any.
pub(super) fn published_head(base_dir: &Path) -> Option<String> {
    std::fs::read_to_string(base_dir.join(HEAD_STAMP))
        .ok()
        .map(|s| s.trim().to_owned())
}

/// Trimmed stdout of a git command run in `dir`, `None` on failure or empty output.
fn git_output(dir: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?;
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

#[cfg(test)]
mod tests {
    use super::super::indexing::load_query_index;
    use super::*;
    use std::collections::BTreeMap;
    use std::time::SystemTime;

    fn git(dir: &Path, args: &[&str]) {
        let status = Command::new("git")
            .args([
                "-c",
                "user.name=pmat-test",
                "-c",
                "user.email=pmat-test@example.invalid",
            ])
            .args(args)
            .current_dir(dir)
            .status()
            .expect("git must be installed to run this test");
        assert!(status.success(), "git {args:?} failed in {dir:?}");
    }

    /// A one-commit repository holding one Rust file.
    fn origin_repo(root: &Path) -> PathBuf {
        let origin = root.join("origin");
        std::fs::create_dir_all(origin.join("src")).unwrap();
        std::fs::write(origin.join("src/lib.rs"), "pub fn alpha() -> u32 { 1 }\n").unwrap();
        git(&origin, &["init", "-q"]);
        git(&origin, &["add", "-A"]);
        git(&origin, &["commit", "-q", "-m", "root"]);
        origin
    }

    /// Bytes and mtime of every file under `dir`, keyed by relative path.
    fn snapshot(dir: &Path) -> BTreeMap<PathBuf, (Vec<u8>, SystemTime)> {
        fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, (Vec<u8>, SystemTime)>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(root, &path, out);
                } else {
                    let bytes = std::fs::read(&path).unwrap();
                    let mtime = entry.metadata().unwrap().modified().unwrap();
                    out.insert(
                        path.strip_prefix(root).unwrap().to_path_buf(),
                        (bytes, mtime),
                    );
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(dir, dir, &mut out);
        out
    }

    /// Publish `origin` and return the base directory and the publish result.
    fn published_base(origin: &Path) -> PathBuf {
        let base = shared_base_dir(origin).expect("a git repository has a shared base dir");
        publish_index_to_shared(origin, &base).expect("publish must succeed");
        base
    }

    #[test]
    fn fresh_worktree_query_reads_the_shared_base_without_writing_it() {
        let tmp = tempfile::tempdir().unwrap();
        let origin = origin_repo(tmp.path());
        let base = published_base(&origin);
        let before = snapshot(&base);
        assert!(!before.is_empty(), "publish must leave files in the base");

        // A linked worktree shares the git common dir, so it sees the same base.
        let wt = tmp.path().join("wt");
        git(
            &origin,
            &["worktree", "add", "-q", "--detach", wt.to_str().unwrap()],
        );

        let loaded = load_query_index(&wt, false, &[], true, 0)
            .expect("a fresh worktree must load the shared base");

        let wt_root = wt.canonicalize().unwrap().display().to_string();
        assert_eq!(
            loaded.manifest().project_root,
            wt_root,
            "the loaded index must describe the worktree, not the publisher"
        );
        assert!(
            !wt.join(".pmat").exists(),
            "a query must not create ./.pmat"
        );
        assert_eq!(
            snapshot(&base),
            before,
            "a query must leave the shared base's bytes and mtimes unchanged"
        );
    }

    #[test]
    fn worktree_at_another_head_is_still_served_and_reports_the_changed_files() {
        let tmp = tempfile::tempdir().unwrap();
        let origin = origin_repo(tmp.path());
        let base = published_base(&origin);
        let base_head = published_head(&base).expect("publish must stamp the HEAD");

        let wt = tmp.path().join("wt");
        git(
            &origin,
            &["worktree", "add", "-q", "--detach", wt.to_str().unwrap()],
        );
        std::fs::write(wt.join("src/lib.rs"), "pub fn beta() -> u32 { 2 }\n").unwrap();
        git(&wt, &["commit", "-q", "-am", "next"]);
        std::fs::write(wt.join("dirty.rs"), "pub fn gamma() {}\n").unwrap();

        assert!(
            load_shared_base(&wt, &base).is_some(),
            "a base at another HEAD must still be served"
        );
        let changed = changed_files_since_base(&wt, &base_head);
        assert!(
            changed.iter().any(|p| p.ends_with("src/lib.rs")),
            "a committed change since the base HEAD must be reported: {changed:?}"
        );
        assert!(
            changed.iter().any(|p| p.ends_with("dirty.rs")),
            "an untracked file must be reported: {changed:?}"
        );
    }

    #[test]
    fn a_corrupt_base_is_never_deleted_by_a_reader() {
        let tmp = tempfile::tempdir().unwrap();
        let origin = origin_repo(tmp.path());
        let base = published_base(&origin);
        let wt = tmp.path().join("wt");
        git(
            &origin,
            &["worktree", "add", "-q", "--detach", wt.to_str().unwrap()],
        );

        assert!(
            load_shared_base(&wt, &base).is_some(),
            "a healthy base must be served before it is corrupted"
        );

        std::fs::write(base.join("context.db"), b"not a sqlite database").unwrap();
        let before = snapshot(&base);

        assert!(
            load_shared_base(&wt, &base).is_none(),
            "a corrupt base must not be served"
        );
        assert!(
            load_query_index(&wt, false, &[], true, 0).is_ok(),
            "a corrupt base must fall back to the local build"
        );
        assert_eq!(
            snapshot(&base).keys().collect::<Vec<_>>(),
            before.keys().collect::<Vec<_>>(),
            "a reader must not delete any file of the corrupt base"
        );
        assert!(base.join("context.idx/manifest.json").exists());
    }
}
