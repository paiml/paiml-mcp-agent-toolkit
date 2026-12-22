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

/// How long a query that rebuilds nothing may take. The defect these tests guard is a
/// wait on the writer lock that never ends.
const BOUND: Duration = Duration::from_secs(2);
/// The same for the one query that rebuilds the index. That is real work, and it has
/// taken more than two seconds on a busy CI runner.
const REBUILD_BOUND: Duration = Duration::from_secs(20);
const MAX_FILES: usize = 1000;

fn source_project() -> (TempDir, PathBuf) {
    let dir = TempDir::new().expect("a temp dir for the test project");
    std::fs::write(dir.path().join("lib.rs"), "pub fn alpha() -> u32 { 1 }\n")
        .expect("write the test source file");
    let root = dir.path().to_path_buf();
    (dir, root)
}

/// A project whose `.pmat/context.idx` was saved by a complete writer.
fn project_with_index() -> (TempDir, PathBuf) {
    let (dir, root) = source_project();
    let index = AgentContextIndex::build(&root).expect("build the test index");
    index
        .save(&root.join(".pmat/context.idx"))
        .expect("save the test index");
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
    std::fs::create_dir_all(root.join(".pmat")).expect("create the .pmat test directory");
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join(".pmat/index.lock"))
        .expect("open the test index.lock");
    lock.lock_exclusive().expect("take the writer lock");
    lock
}

/// Drop the SQLite half of a saved index, leaving only `manifest.json`: the
/// partial state a crashed rebuild leaves behind.
fn plant_partial_index(root: &Path) {
    std::fs::remove_file(root.join(".pmat/context.db")).expect("remove the test context.db");
}

/// Make `path` look written `secs` seconds from now (or in the past when negative).
fn set_mtime_offset(path: &Path, secs: i64) {
    let now = std::time::SystemTime::now();
    let when = if secs >= 0 {
        now + Duration::from_secs(secs.unsigned_abs())
    } else {
        now - Duration::from_secs(secs.unsigned_abs())
    };
    OpenOptions::new()
        .write(true)
        .open(path)
        .expect("open the file whose mtime is set")
        .set_modified(when)
        .expect("set the test mtime");
}

#[test]
fn dead_pid_leftover_lock_file_does_not_hang_query() {
    let (_dir, root) = project_with_index();
    plant_partial_index(&root);
    // A crashed writer leaves a 0-byte index.lock behind; nothing holds its flock.
    std::fs::write(root.join(".pmat/index.lock"), b"").expect("plant the leftover index.lock");

    let out = load_count_within(&root, REBUILD_BOUND)
        .expect("query must not hang on a leftover 0-byte index.lock");
    assert!(
        out.is_ok_and(|n| n > 0),
        "a dead lock must not block rebuilding a partial index"
    );
}

#[test]
fn reader_never_deletes_index_while_writer_holds_lock() {
    let (_dir, root) = project_with_index();
    plant_partial_index(&root);
    let _writer = hold_writer_lock(&root);

    let out = load_count_within(&root, BOUND)
        .expect("a reader must return while a live writer holds the lock");
    assert!(
        out.is_err(),
        "a partial index with a live writer has nothing to serve"
    );
    assert!(
        root.join(".pmat/context.idx/manifest.json").exists(),
        "a reader must not delete the live writer's index directory"
    );
}

/// Make the manifest name a different save than the database beside it, as a
/// writer does between its database rename and its manifest rename.
fn manifest_from_another_save(root: &Path) {
    let manifest = root.join(".pmat/context.idx/manifest.json");
    let raw = std::fs::read_to_string(&manifest).expect("read the test manifest");
    let mut value: serde_json::Value = serde_json::from_str(&raw).expect("parse the test manifest");
    value["built_at"] = serde_json::json!("2000-01-01T00:00:00+00:00");
    std::fs::write(
        &manifest,
        serde_json::to_string_pretty(&value).expect("serialise the test manifest"),
    )
    .expect("write the test manifest");
}

#[test]
fn reader_in_writer_window_deletes_nothing() {
    let (_dir, root) = project_with_index();
    // The writer's database rename landed for a save whose manifest is not yet
    // renamed: the manifest still describes the previous save.
    manifest_from_another_save(&root);
    let db = root.join(".pmat/context.db");
    set_mtime_offset(&db, 60);
    let _writer = hold_writer_lock(&root);

    let out =
        load_count_within(&root, BOUND).expect("a reader inside the writer window must return");
    assert!(
        out.is_err(),
        "a db newer than its manifest with a live writer has nothing to serve"
    );
    assert!(
        db.exists(),
        "a reader must not delete the database a writer is replacing"
    );
    assert!(
        root.join(".pmat/context.idx/manifest.json").exists(),
        "a reader must not delete the manifest the writer is about to rename over"
    );
}

#[test]
fn benign_newer_db_of_the_same_save_is_served() {
    let (_dir, root) = project_with_index();
    // A quality-gate write moved the database's mtime but not the save it holds.
    set_mtime_offset(&root.join(".pmat/context.db"), 60);

    let out = load_count_within(&root, BOUND).expect("query must return");
    assert!(
        out.is_ok_and(|n| n > 0),
        "a db newer than its manifest with the same built_at is one save and is served"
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
    std::fs::write(root.join(".pmat/context.idx/manifest.json"), "{ torn")
        .expect("tear the test manifest");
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
    std::fs::write(&scratch, b"half-written garbage").expect("plant the scratch file");
    // Old enough for the writer-side sweep to reclaim it: a reader must still leave it.
    set_mtime_offset(&scratch, -7200);

    let out = load_count_within(&root, BOUND).expect("query must return");
    assert!(
        out.is_ok_and(|n| n > 0),
        "the index must load from context.db, not the leftover scratch file"
    );
    assert!(
        scratch.exists(),
        "a reader must not sweep a scratch file a writer may still own"
    );
}

#[test]
fn unopenable_lock_file_is_busy_and_writes_nothing() {
    let (_dir, root) = project_with_index();
    plant_partial_index(&root);
    // The lock path cannot be opened as a file: a directory sits where index.lock goes.
    std::fs::create_dir_all(root.join(".pmat/index.lock")).expect("plant a directory as the lock");

    let out = load_count_within(&root, BOUND).expect("query must return");
    assert!(
        out.is_err(),
        "an unopenable lock is treated as a live writer: nothing to serve without a last good index"
    );
    assert!(
        !root.join(".pmat/context.db").exists(),
        "a query whose lock cannot be opened must not write context.db over a possible live writer"
    );
}
