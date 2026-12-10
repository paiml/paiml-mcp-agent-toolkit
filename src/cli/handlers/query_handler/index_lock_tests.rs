//! Writer-lock behaviour of `load_query_index`: readers never wait, a second
//! writer skips instead of rebuilding, and a leftover `index.lock` cannot hang.

use super::indexing::load_query_index;
use crate::services::agent_context::AgentContextIndex;
use fs2::FileExt;
use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;
use tempfile::TempDir;

const BOUND: Duration = Duration::from_secs(2);
const MAX_FILES: usize = 1000;

fn source_project() -> (TempDir, PathBuf) {
    let dir = TempDir::new().unwrap();
    std::fs::write(dir.path().join("lib.rs"), "pub fn alpha() -> u32 { 1 }\n").unwrap();
    let root = dir.path().to_path_buf();
    (dir, root)
}

/// A project whose `.pmat/context.idx` was saved by a complete writer.
fn project_with_index() -> (TempDir, PathBuf) {
    let (dir, root) = source_project();
    let index = AgentContextIndex::build(&root).unwrap();
    index.save(&root.join(".pmat/context.idx")).unwrap();
    (dir, root)
}

/// Run `load_query_index` on a thread and report its function count, or `None`
/// when it did not return within `bound` (a hang).
fn load_count_within(root: &Path, bound: Duration) -> Option<Result<usize, String>> {
    let (tx, rx) = mpsc::channel();
    let root = root.to_path_buf();
    std::thread::spawn(move || {
        let out = load_query_index(&root, false, &[], true, MAX_FILES)
            .map(|index| index.all_functions().len())
            .map_err(|e| e.to_string());
        let _ = tx.send(out);
    });
    rx.recv_timeout(bound).ok()
}

/// Hold the writer lock the way a live writer does: an exclusive flock on the
/// open `index.lock`. The guard must stay alive for the duration of the test.
fn hold_writer_lock(root: &Path) -> std::fs::File {
    std::fs::create_dir_all(root.join(".pmat")).unwrap();
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join(".pmat/index.lock"))
        .unwrap();
    lock.lock_exclusive().unwrap();
    lock
}

#[test]
fn dead_pid_leftover_lock_file_does_not_hang_query() {
    let (_dir, root) = project_with_index();
    // A crashed writer leaves a 0-byte index.lock behind; nothing holds its flock.
    std::fs::write(root.join(".pmat/index.lock"), b"").unwrap();

    let out = load_count_within(&root, BOUND)
        .expect("query must not hang on a leftover 0-byte index.lock");
    assert!(out.is_ok_and(|n| n > 0), "the saved index must still load");
}

#[test]
fn reader_serves_last_good_index_while_writer_holds_lock() {
    let (_dir, root) = project_with_index();
    let _writer = hold_writer_lock(&root);

    let out =
        load_count_within(&root, BOUND).expect("a reader must not wait for a live writer's lock");
    assert!(
        out.is_ok_and(|n| n > 0),
        "the last good index must be served"
    );
}

#[test]
fn second_writer_skips_instead_of_rebuilding_in_parallel() {
    let (_dir, root) = source_project();
    let _writer = hold_writer_lock(&root);

    let out = load_count_within(&root, BOUND)
        .expect("a second writer must return instead of blocking on the lock");
    assert!(
        out.is_err(),
        "with no base and a live writer there is nothing to serve"
    );
    assert!(
        !root.join(".pmat/context.db").exists(),
        "the skipped writer must not build or write an index"
    );
}

#[test]
fn stale_base_rebuild_skips_while_writer_holds_lock() {
    let (_dir, root) = project_with_index();
    // A torn manifest makes the base unloadable, so the query would rebuild.
    std::fs::write(root.join(".pmat/context.idx/manifest.json"), "{ torn").unwrap();
    let _writer = hold_writer_lock(&root);

    let out = load_count_within(&root, BOUND)
        .expect("a stale-base rebuild must not block on a live writer");
    assert!(
        out.is_err(),
        "the skipped writer must not rebuild the stale index"
    );
}

#[test]
fn temp_file_left_by_killed_writer_is_ignored() {
    let (_dir, root) = project_with_index();
    let scratch = crate::utils::scratch::scratch_path(&root.join(".pmat/context.db"));
    std::fs::write(&scratch, b"half-written garbage").unwrap();

    let out = load_count_within(&root, BOUND).expect("query must return");
    assert!(
        out.is_ok_and(|n| n > 0),
        "a leftover scratch file must not be read"
    );
}
