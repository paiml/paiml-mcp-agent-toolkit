//! Shared base index: one index per repository, kept in the git common dir and
//! read by every worktree of that repository that has no `.pmat/`.
//!
//! `pmat index --publish-shared` builds the base from a clean checkout of HEAD at
//! the repository root, then installs it: database, index, and the stamp last,
//! fsynced. A query serves the base only when its stamp names the same
//! repository and agrees with the database it was installed with. It then
//! re-indexes, in memory, whatever differs in its own working tree (changed,
//! added, deleted files) and never saves the result. A query never writes into
//! the base, never deletes it, and never creates its own `.pmat/`.

use crate::services::agent_context::AgentContextIndex;
use fs2::FileExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Environment variable overriding the base directory.
pub(super) const SHARED_INDEX_DIR_ENV: &str = "PMAT_SHARED_INDEX_DIR";

/// Stamp file, written last by publish: HEAD, root commit, `built_at`, one per line.
const HEAD_STAMP: &str = "source-head";

/// Advisory lock held by one publish at a time. Readers never take it.
const PUBLISH_LOCK: &str = "publish.lock";

/// Identity of an installed base, as written by publish and checked on every serve.
struct Stamp {
    head: String,
    root: String,
    built_at: String,
}

impl Stamp {
    fn render(&self) -> String {
        format!("{}\n{}\n{}\n", self.head, self.root, self.built_at)
    }
}

/// What a publish reads from: the commit at HEAD and its repository's root commit.
struct Source {
    head: String,
    root: String,
}

/// A base that passed every serve check, with the HEAD it was published at.
pub(super) struct SharedBase {
    index: AgentContextIndex,
    head: String,
}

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

/// The base for `project`, read in place, with `project_root` rewritten in memory.
/// `None` when `project` is not a repository's top level, the base is absent, from
/// another repository, torn between installs, or corrupt. Nothing is written or deleted.
pub(super) fn load_shared_base(project: &Path, base_dir: &Path) -> Option<SharedBase> {
    if !is_repo_toplevel(project) {
        return None;
    }
    let stamp = read_stamp(base_dir)?;
    if root_commit(project)? != stamp.root {
        return None;
    }
    let root = project.canonicalize().ok()?.display().to_string();
    let index = AgentContextIndex::load_read_only(&base_dir.join("context.idx"), &root).ok()?;
    (index.manifest().built_at == stamp.built_at).then_some(SharedBase {
        index,
        head: stamp.head,
    })
}

/// The shared base to read when there is no local index and no `--rebuild`, brought
/// up to `project`'s working tree in memory. Nothing is written. `None` means the
/// caller builds or loads its own index as before.
pub(super) fn shared_fallback(
    project: &Path,
    index_path: &Path,
    rebuild_index: bool,
    quiet: bool,
) -> Option<AgentContextIndex> {
    if rebuild_index || index_path.exists() || index_path.with_extension("db").exists() {
        return None;
    }
    let base_dir = shared_base_dir(project)?;
    let SharedBase { index, head } = load_shared_base(project, &base_dir)?;
    // Re-walk and re-parse only what differs from the base; the result is never saved.
    let fresh = match AgentContextIndex::build_incremental_if_changed(project, &index) {
        Ok(updated) => updated.unwrap_or(index),
        Err(_) => return None,
    };
    if !quiet {
        eprintln!("Using shared index from {base_dir:?} (published at {head})");
    }
    Some(fresh)
}

/// Write the index of `project` into `base_dir`, stamped with its HEAD.
///
/// Refuses unless `project` is the repository's top level and its tree is clean,
/// so the base is exactly the committed tree it is stamped with. Fails fast with
/// "busy" when another publish holds the lock.
pub(super) fn publish_index_to_shared(project: &Path, base_dir: &Path) -> Result<PathBuf, String> {
    let source = publishable_source(project)?;
    with_publish_lock(base_dir, || publish_locked(project, base_dir, &source))?;
    Ok(base_dir.join("context.db"))
}

/// The commit and repository a publish of `project` is allowed to stamp.
fn publishable_source(project: &Path) -> Result<Source, String> {
    if !is_repo_toplevel(project) {
        return Err(format!(
            "{} is not the top of a git repository; publish from the repository root",
            project.display()
        ));
    }
    let status = git_stdout(project, &["status", "--porcelain"])
        .ok_or_else(|| format!("cannot read the git status of {}", project.display()))?;
    if !status.is_empty() {
        return Err(format!(
            "{} has uncommitted or untracked changes; the shared base must match HEAD, \
             so commit or remove them before publishing",
            project.display()
        ));
    }
    let head = git_output(project, &["rev-parse", "HEAD"])
        .ok_or_else(|| format!("{} has no HEAD to stamp", project.display()))?;
    let root =
        root_commit(project).ok_or_else(|| format!("{} has no root commit", project.display()))?;
    Ok(Source { head, root })
}

/// Run `publish` while holding the publish lock of `base_dir`, without waiting for it.
fn with_publish_lock(
    base_dir: &Path,
    publish: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    std::fs::create_dir_all(base_dir).map_err(|e| format!("create {}: {e}", base_dir.display()))?;
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(base_dir.join(PUBLISH_LOCK))
        .map_err(|e| format!("open the publish lock: {e}"))?;
    if let Err(e) = lock.try_lock_exclusive() {
        return Err(if is_contended(&e) {
            "busy: another publish holds the shared base lock".to_owned()
        } else {
            format!("lock the shared base: {e}")
        });
    }
    publish()
}

/// Whether a failed try-lock failed because the lock is held elsewhere.
fn is_contended(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::WouldBlock
        || e.raw_os_error() == fs2::lock_contended_error().raw_os_error()
}

/// Stage, then install, the index of `source` into `base_dir`. The caller holds the lock.
fn publish_locked(project: &Path, base_dir: &Path, source: &Source) -> Result<(), String> {
    let staging = base_dir.join(format!("staging-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    let built = build_staging(project, &staging, source);
    let installed = built.and_then(|()| install_staged(&staging, base_dir));
    let _ = std::fs::remove_dir_all(&staging);
    installed
}

/// Build the index of `project` and its stamp into `staging`, then fsync every
/// file that publish will rename into place. The stamp records the built database's
/// own `built_at`, so a serve can tell a torn install from a whole one.
fn build_staging(project: &Path, staging: &Path, source: &Source) -> Result<(), String> {
    std::fs::create_dir_all(staging).map_err(|e| format!("create staging: {e}"))?;
    let index = AgentContextIndex::build(project)?;
    index.save(&staging.join("context.idx"))?;
    let stamp = Stamp {
        head: source.head.clone(),
        root: source.root.clone(),
        built_at: index.manifest().built_at.clone(),
    };
    std::fs::write(staging.join(HEAD_STAMP), stamp.render())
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

/// Move the staged database, index and stamp into `base_dir`, the stamp last, then
/// fsync the directory so the renames survive a crash.
fn install_staged(staging: &Path, base_dir: &Path) -> Result<(), String> {
    rename_into_place(&staging.join("context.db"), &base_dir.join("context.db"))
        .and_then(|()| {
            rename_into_place(&staging.join("context.idx"), &base_dir.join("context.idx"))
        })
        .and_then(|()| rename_into_place(&staging.join(HEAD_STAMP), &base_dir.join(HEAD_STAMP)))
        .and_then(|()| fsync_dir(base_dir))
}

/// Move `from` over `to`, replacing a directory `to` if one is there.
fn rename_into_place(from: &Path, to: &Path) -> Result<(), String> {
    if to.is_dir() {
        std::fs::remove_dir_all(to).map_err(|e| format!("remove {}: {e}", to.display()))?;
    }
    std::fs::rename(from, to).map_err(|e| format!("rename into {}: {e}", to.display()))
}

/// Flush a directory's entries to disk, so completed renames survive a crash.
#[cfg(unix)]
fn fsync_dir(dir: &Path) -> Result<(), String> {
    std::fs::File::open(dir)
        .and_then(|d| d.sync_all())
        .map_err(|e| format!("fsync {}: {e}", dir.display()))
}

/// Directory fsync is not available on this platform; renames are still atomic.
#[cfg(not(unix))]
fn fsync_dir(_dir: &Path) -> Result<(), String> {
    Ok(())
}

/// The stamp of the base in `base_dir`, if it is present and complete.
fn read_stamp(base_dir: &Path) -> Option<Stamp> {
    let text = std::fs::read_to_string(base_dir.join(HEAD_STAMP)).ok()?;
    let mut lines = text.lines().map(|line| line.trim().to_owned());
    let head = lines.next().filter(|s| !s.is_empty())?;
    let root = lines.next().filter(|s| !s.is_empty())?;
    let built_at = lines.next().filter(|s| !s.is_empty())?;
    Some(Stamp {
        head,
        root,
        built_at,
    })
}

/// Whether `project` is the top level of its repository (not a subdirectory of it).
fn is_repo_toplevel(project: &Path) -> bool {
    let Some(top) = git_output(project, &["rev-parse", "--show-toplevel"]) else {
        return false;
    };
    matches!(
        (Path::new(&top).canonicalize(), project.canonicalize()),
        (Ok(top), Ok(project)) if top == project
    )
}

/// The first root commit of `project`'s repository.
fn root_commit(project: &Path) -> Option<String> {
    git_output(project, &["rev-list", "--max-parents=0", "HEAD"])?
        .lines()
        .next()
        .map(str::to_owned)
}

/// Trimmed stdout of a git command run in `dir`, empty output included. `None` on failure.
fn git_stdout(dir: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?;
    Some(text.trim().to_owned())
}

/// Trimmed stdout of a git command run in `dir`, `None` on failure or empty output.
fn git_output(dir: &Path, args: &[&str]) -> Option<String> {
    git_stdout(dir, args).filter(|text| !text.is_empty())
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

    /// A one-commit repository holding one Rust file whose body is `body`.
    fn repo_with_body(root: &Path, name: &str, body: &str) -> PathBuf {
        let repo = root.join(name);
        std::fs::create_dir_all(repo.join("src")).expect("create the test repository");
        std::fs::write(repo.join("src/lib.rs"), body).expect("write the test source file");
        git(&repo, &["init", "-q"]);
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", "root"]);
        repo
    }

    /// A one-commit repository holding `pub fn alpha`.
    fn origin_repo(root: &Path) -> PathBuf {
        repo_with_body(root, "origin", "pub fn alpha() -> u32 { 1 }\n")
    }

    /// Bytes and mtime of every file under `dir`, keyed by relative path.
    fn snapshot(dir: &Path) -> BTreeMap<PathBuf, (Vec<u8>, SystemTime)> {
        fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, (Vec<u8>, SystemTime)>) {
            for entry in std::fs::read_dir(dir)
                .expect("read the snapshot directory")
                .flatten()
            {
                let path = entry.path();
                if path.is_dir() {
                    walk(root, &path, out);
                } else {
                    let bytes = std::fs::read(&path).expect("read a snapshot file");
                    let mtime = entry
                        .metadata()
                        .and_then(|m| m.modified())
                        .expect("stat a snapshot file");
                    out.insert(
                        path.strip_prefix(root)
                            .expect("a snapshot file lies under its root")
                            .to_path_buf(),
                        (bytes, mtime),
                    );
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(dir, dir, &mut out);
        out
    }

    /// Publish `origin` and return the base directory.
    fn published_base(origin: &Path) -> PathBuf {
        let base = shared_base_dir(origin).expect("a git repository has a shared base dir");
        publish_index_to_shared(origin, &base).expect("publish must succeed");
        base
    }

    /// Add a linked worktree of `origin` at its current HEAD.
    fn add_worktree(origin: &Path, wt: &Path) {
        git(
            origin,
            &[
                "worktree",
                "add",
                "-q",
                "--detach",
                wt.to_str().expect("a UTF-8 worktree path"),
            ],
        );
    }

    /// Names of the functions a loaded index serves.
    fn served_names(index: &AgentContextIndex) -> Vec<String> {
        index
            .functions
            .iter()
            .map(|f| f.function_name.clone())
            .collect()
    }

    #[test]
    fn fresh_worktree_query_reads_the_shared_base_without_writing_it() {
        let tmp = tempfile::tempdir().expect("a temp dir for the test");
        let origin = origin_repo(tmp.path());
        let base = published_base(&origin);
        let before = snapshot(&base);
        assert!(!before.is_empty(), "publish must leave files in the base");

        // A linked worktree shares the git common dir, so it sees the same base.
        let wt = tmp.path().join("wt");
        add_worktree(&origin, &wt);

        let loaded = load_query_index(&wt, false, &[], true, 0)
            .expect("a fresh worktree must load the shared base");

        let wt_root = wt
            .canonicalize()
            .expect("canonicalise the worktree")
            .display()
            .to_string();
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
    fn worktree_edits_additions_and_deletions_are_visible_to_a_query() {
        let tmp = tempfile::tempdir().expect("a temp dir for the test");
        let origin = origin_repo(tmp.path());
        std::fs::write(origin.join("src/gone.rs"), "pub fn gone() {}\n")
            .expect("write the file that is later deleted");
        git(&origin, &["add", "-A"]);
        git(&origin, &["commit", "-q", "-m", "add gone"]);
        let base = published_base(&origin);

        let wt = tmp.path().join("wt");
        add_worktree(&origin, &wt);
        std::fs::write(wt.join("src/lib.rs"), "pub fn beta() -> u32 { 2 }\n")
            .expect("edit a worktree file");
        std::fs::write(wt.join("src/fresh.rs"), "pub fn fresh() {}\n")
            .expect("add a worktree file");
        std::fs::remove_file(wt.join("src/gone.rs")).expect("delete a worktree file");
        let before = snapshot(&base);

        let loaded = load_query_index(&wt, false, &[], true, 0)
            .expect("a worktree with local edits must still be served");

        let names = served_names(&loaded);
        assert!(names.contains(&"beta".to_owned()), "edited: {names:?}");
        assert!(names.contains(&"fresh".to_owned()), "added: {names:?}");
        assert!(!names.contains(&"alpha".to_owned()), "stale: {names:?}");
        assert!(!names.contains(&"gone".to_owned()), "deleted: {names:?}");
        assert!(
            !wt.join(".pmat").exists(),
            "the refreshed index is never saved"
        );
        assert_eq!(snapshot(&base), before, "the base is never touched");
    }

    #[test]
    fn a_corrupt_base_is_never_deleted_by_a_reader() {
        let tmp = tempfile::tempdir().expect("a temp dir for the test");
        let origin = origin_repo(tmp.path());
        let base = published_base(&origin);
        let wt = tmp.path().join("wt");
        add_worktree(&origin, &wt);

        assert!(
            load_shared_base(&wt, &base).is_some(),
            "a healthy base must be served before it is corrupted"
        );

        std::fs::write(base.join("context.db"), b"not a sqlite database")
            .expect("corrupt the test base database");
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

    #[test]
    fn a_stamp_that_disagrees_with_the_database_is_not_served() {
        let tmp = tempfile::tempdir().expect("a temp dir for the test");
        let origin = origin_repo(tmp.path());
        let base = published_base(&origin);
        let wt = tmp.path().join("wt");
        add_worktree(&origin, &wt);

        // A crash between installs leaves a stamp that names another build.
        let stamp = read_stamp(&base).expect("publish must write a complete stamp");
        let torn = Stamp {
            built_at: "1970-01-01T00:00:00+00:00".to_owned(),
            ..stamp
        };
        std::fs::write(base.join(HEAD_STAMP), torn.render()).expect("tear the test stamp");
        let before = snapshot(&base);

        assert!(
            load_shared_base(&wt, &base).is_none(),
            "a base whose stamp disagrees with its database must not be served"
        );
        assert_eq!(
            snapshot(&base),
            before,
            "a torn base is left in place for the timer"
        );
    }

    #[test]
    fn a_base_from_another_repository_is_not_served() {
        let tmp = tempfile::tempdir().expect("a temp dir for the test");
        let origin = origin_repo(tmp.path());
        let base = published_base(&origin);
        let other = repo_with_body(tmp.path(), "other", "pub fn other() {}\n");

        assert!(
            load_shared_base(&other, &base).is_none(),
            "a base of another repository must not be served"
        );
        assert!(
            shared_fallback(&other, &other.join(".pmat/context.idx"), false, true).is_none(),
            "the fallback must not serve another repository's base"
        );
    }

    #[test]
    fn a_subdirectory_is_never_served_the_whole_repository_base() {
        let tmp = tempfile::tempdir().expect("a temp dir for the test");
        let origin = origin_repo(tmp.path());
        let base = published_base(&origin);
        let wt = tmp.path().join("wt");
        add_worktree(&origin, &wt);
        let sub = wt.join("src");

        assert!(
            load_shared_base(&sub, &base).is_none(),
            "a subdirectory must not be served the repository's base"
        );
        assert!(
            shared_fallback(&sub, &sub.join(".pmat/context.idx"), false, true).is_none(),
            "the fallback must build the subdirectory's own index"
        );
        assert!(
            publish_index_to_shared(&sub, &base).is_err(),
            "publish must refuse a subdirectory"
        );
    }

    #[test]
    fn publish_refuses_a_dirty_tree() {
        let tmp = tempfile::tempdir().expect("a temp dir for the test");
        let origin = origin_repo(tmp.path());
        std::fs::write(origin.join("src/lib.rs"), "pub fn dirty() {}\n")
            .expect("dirty the test repository");
        let base = shared_base_dir(&origin).expect("a git repository has a shared base dir");

        let err = publish_index_to_shared(&origin, &base)
            .expect_err("a dirty tree must not be published as its HEAD");
        assert!(err.contains("uncommitted"), "{err}");
        assert!(
            !base.join("context.db").exists(),
            "nothing may be installed"
        );
    }

    #[test]
    fn publish_returns_busy_promptly_while_the_lock_is_held() {
        let tmp = tempfile::tempdir().expect("a temp dir for the test");
        let origin = origin_repo(tmp.path());
        let base = shared_base_dir(&origin).expect("a git repository has a shared base dir");
        std::fs::create_dir_all(&base).expect("create the test base directory");
        let holder = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(base.join(PUBLISH_LOCK))
            .expect("open the test publish lock");
        holder
            .try_lock_exclusive()
            .expect("hold the test publish lock");

        let (tx, rx) = std::sync::mpsc::channel();
        let (origin_for_thread, base_for_thread) = (origin.clone(), base.clone());
        std::thread::spawn(move || {
            let _ = tx.send(publish_index_to_shared(
                &origin_for_thread,
                &base_for_thread,
            ));
        });
        let result = rx
            .recv_timeout(std::time::Duration::from_secs(20))
            .expect("publish must not wait on a held lock");
        let err = result.expect_err("publish must be refused while the lock is held");
        assert!(err.contains("busy"), "{err}");
    }
}
