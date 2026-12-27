//! Workspace-cache fast path must not serve a body that changed on disk.
//!
//! `is_workspace_cache_fresh` compares index-file mtimes only, so an edit to a
//! source file leaves the cache "fresh" and the query returned the old body.
//!
//! The fixture is a real merged workspace cache: project `a` lists sibling `b`
//! in `.pmat/workspace.toml`, and `workspace.idx` is what `merge_siblings` plus
//! `save` write (the code path of `merge_and_cache_workspace`). The slow path
//! loads project `a` only, so a function under `b/` in the loaded index proves the
//! cache was served, and its absence proves the query fell back.

use super::indexing::{cached_sources_changed, load_query_index, source_stamp};
use crate::services::agent_context::AgentContextIndex;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const OLD_BODY: &str = "\n    7\n";

/// Index files must be strictly newer than the sources they were built from, and
/// an edit strictly newer than the cache, so the steps are separated by a tick.
fn tick() {
    std::thread::sleep(Duration::from_millis(40));
}

fn write_project(root: &Path, body: &str) {
    fs::create_dir_all(root.join("src")).expect("test fixture");
    fs::write(
        root.join("src/lib.rs"),
        format!("pub fn alpha() -> u32 {{\n    {body}\n}}\n"),
    )
    .expect("test fixture");
}

fn set_mtime_ago(path: &Path, secs_ago: u64) {
    let when = SystemTime::now() - Duration::from_secs(secs_ago);
    fs::OpenOptions::new()
        .write(true)
        .open(path)
        .expect("test fixture")
        .set_modified(when)
        .expect("test fixture");
}

fn save_index(project: &Path) -> PathBuf {
    let blob = project.join(".pmat/context.idx");
    let mut idx = AgentContextIndex::build_with_max_files(project, 0).expect("test fixture");
    fs::create_dir_all(blob.parent().expect("test fixture")).expect("test fixture");
    idx.save_via_staging(&blob).expect("test fixture");
    blob
}

/// Project `a` (alpha returns 1) with sibling `b` (alpha returns 7) and a fresh
/// merged workspace cache. Sources carry an old mtime, so only their ctime can
/// tell the check that one changed.
fn workspace_fixture(tmp: &Path) -> (PathBuf, PathBuf) {
    let a = tmp.join("a");
    let b = tmp.join("b");
    write_project(&a, "1");
    write_project(&b, "7");
    fs::create_dir_all(a.join(".pmat")).expect("test fixture");
    fs::write(a.join(".pmat/workspace.toml"), "siblings = [\"../b\"]\n").expect("test fixture");
    set_mtime_ago(&a.join("src/lib.rs"), 400);
    set_mtime_ago(&b.join("src/lib.rs"), 400);
    tick();
    let b_idx = save_index(&b);
    tick();
    save_index(&a);
    tick();
    let mut merged = AgentContextIndex::build_with_max_files(&a, 0).expect("test fixture");
    merged.merge_siblings(&[(b_idx, "b".to_string())]);
    merged
        .save(&a.join(".pmat/workspace.idx"))
        .expect("test fixture");
    tick();
    (a, b)
}

/// Every `alpha` in the loaded index as (file_path, source).
fn alphas(index: &mut AgentContextIndex) -> Vec<(String, String)> {
    index.load_all_source();
    index
        .all_functions()
        .iter()
        .filter(|f| f.function_name == "alpha")
        .map(|f| (f.file_path.clone(), f.source.clone()))
        .collect()
}

fn body_at(found: &[(String, String)], path: &str) -> Option<String> {
    found
        .iter()
        .find(|(p, _)| p == path)
        .map(|(_, s)| s.clone())
}

fn restore_old_mtime(path: &Path) {
    set_mtime_ago(path, 400);
}

#[test]
fn untouched_sources_keep_the_workspace_cache_answer() {
    let tmp = tempfile::tempdir().expect("test fixture");
    let (a, _b) = workspace_fixture(tmp.path());

    let mut loaded = load_query_index(&a, false, &[], true, 0).expect("test fixture");
    let found = alphas(&mut loaded);
    // The sibling's function exists only in the merged cache, so this is the
    // fast path.
    let sibling = body_at(&found, "b/src/lib.rs").expect("the merged cache was not served");
    assert!(sibling.contains(OLD_BODY), "got {sibling:?}");
    assert!(body_at(&found, "src/lib.rs")
        .expect("test fixture")
        .contains("\n    1\n"));
}

#[test]
fn workspace_cache_does_not_serve_a_body_whose_source_was_deleted() {
    let tmp = tempfile::tempdir().expect("test fixture");
    let (a, _b) = workspace_fixture(tmp.path());

    fs::remove_file(a.join("src/lib.rs")).expect("test fixture");

    let mut loaded = load_query_index(&a, false, &[], true, 0)
        .expect("the local path must answer when a recorded source is gone");
    let found = alphas(&mut loaded);
    assert!(
        body_at(&found, "src/lib.rs").is_none(),
        "the deleted source's body was served: {found:?}"
    );
    assert!(
        body_at(&found, "b/src/lib.rs").is_none(),
        "the workspace cache was served: {found:?}"
    );
}

#[test]
fn workspace_cache_serves_the_body_on_disk_after_a_source_edit() {
    let tmp = tempfile::tempdir().expect("test fixture");
    let (a, _b) = workspace_fixture(tmp.path());

    // Edit the source only. No index file is rewritten, so mtimes still say "fresh".
    write_project(&a, "42");

    let mut loaded = load_query_index(&a, false, &[], true, 0).expect("test fixture");
    let found = alphas(&mut loaded);
    let body = body_at(&found, "src/lib.rs").expect("alpha is indexed");
    assert!(
        body.contains("42"),
        "the workspace cache served a stale body: {body:?}"
    );
    assert!(
        body_at(&found, "b/src/lib.rs").is_none(),
        "cache served: {found:?}"
    );
}

#[test]
fn workspace_cache_does_not_serve_a_body_after_an_mtime_restored_edit() {
    let tmp = tempfile::tempdir().expect("test fixture");
    let (a, _b) = workspace_fixture(tmp.path());

    // Edit the source, then give it an mtime from before the cache was written,
    // as cp -p, tar -x or rsync -t would. Only the inode change time records the edit.
    write_project(&a, "42");
    restore_old_mtime(&a.join("src/lib.rs"));

    let mut loaded = load_query_index(&a, false, &[], true, 0).expect("test fixture");
    let found = alphas(&mut loaded);
    let body = body_at(&found, "src/lib.rs").expect("alpha is indexed");
    assert!(
        body.contains("42"),
        "the workspace cache served a body edited under a restored mtime: {body:?}"
    );
}

#[test]
fn workspace_cache_does_not_serve_a_sibling_body_after_a_sibling_edit() {
    let tmp = tempfile::tempdir().expect("test fixture");
    let (a, b) = workspace_fixture(tmp.path());

    // The sibling's source changes; its own index and the local files do not.
    write_project(&b, "70");
    restore_old_mtime(&b.join("src/lib.rs"));

    let mut loaded = load_query_index(&a, false, &[], true, 0).expect("test fixture");
    let found = alphas(&mut loaded);
    assert!(
        !found.iter().any(|(_, s)| s.contains(OLD_BODY)),
        "the workspace cache served a sibling body edited on disk: {found:?}"
    );
}

#[test]
fn workspace_cache_does_not_serve_a_sibling_body_whose_source_was_deleted() {
    let tmp = tempfile::tempdir().expect("test fixture");
    let (a, b) = workspace_fixture(tmp.path());

    fs::remove_file(b.join("src/lib.rs")).expect("test fixture");

    let mut loaded = load_query_index(&a, false, &[], true, 0)
        .expect("the local path must answer when a sibling source is gone");
    let found = alphas(&mut loaded);
    assert!(
        body_at(&found, "b/src/lib.rs").is_none(),
        "the workspace cache served a deleted sibling source: {found:?}"
    );
}

/// A sibling whose whole directory is gone is dropped by sibling discovery, so
/// its cached functions have no root to be checked against. They must count as
/// changed, not as unchanged.
#[test]
fn workspace_cache_does_not_serve_a_body_of_a_sibling_that_vanished() {
    let tmp = tempfile::tempdir().expect("test fixture");
    let (a, b) = workspace_fixture(tmp.path());
    // A second sibling `c` stays, so discovery still finds one and the cache is
    // judged against that shorter list.
    let c = tmp.path().join("c");
    write_project(&c, "9");
    set_mtime_ago(&c.join("src/lib.rs"), 400);
    tick();
    let c_idx = save_index(&c);
    tick();
    fs::write(
        a.join(".pmat/workspace.toml"),
        "siblings = [\"../b\", \"../c\"]\n",
    )
    .expect("test fixture");
    let mut merged = AgentContextIndex::build_with_max_files(&a, 0).expect("test fixture");
    merged.merge_siblings(&[
        (b.join(".pmat/context.idx"), "b".to_string()),
        (c_idx, "c".to_string()),
    ]);
    merged
        .save(&a.join(".pmat/workspace.idx"))
        .expect("test fixture");
    tick();

    fs::remove_dir_all(&b).expect("test fixture");

    let mut loaded = load_query_index(&a, false, &[], true, 0)
        .expect("the local path must answer when a sibling is gone");
    let found = alphas(&mut loaded);
    assert!(
        body_at(&found, "b/src/lib.rs").is_none(),
        "the workspace cache served the body of a vanished sibling: {found:?}"
    );
}

/// Sibling names `b` and `bc` share a prefix. Each function must be checked against
/// its own sibling's root: `b/...` against `b`, `bc/...` against `bc`. One of the two
/// is edited per call, so a lookup that maps both names to the same root (a prefix
/// match, whichever order it walks the siblings in) misses the edit in one of the
/// two tests below, whatever the iteration order is.
fn prefix_sibling_edit_is_seen(edited: &str, old: &str, new: &str) {
    let tmp = tempfile::tempdir().expect("test fixture");
    let (a, b) = workspace_fixture(tmp.path());
    let bc = tmp.path().join("bc");
    write_project(&bc, "11");
    set_mtime_ago(&bc.join("src/lib.rs"), 400);
    tick();
    let bc_idx = save_index(&bc);
    tick();
    fs::write(
        a.join(".pmat/workspace.toml"),
        "siblings = [\"../b\", \"../bc\"]\n",
    )
    .expect("test fixture");
    let mut merged = AgentContextIndex::build_with_max_files(&a, 0).expect("test fixture");
    merged.merge_siblings(&[
        (b.join(".pmat/context.idx"), "b".to_string()),
        (bc_idx, "bc".to_string()),
    ]);
    merged
        .save(&a.join(".pmat/workspace.idx"))
        .expect("test fixture");
    tick();

    // Control: nothing changed, so the merged cache is served, both siblings in it.
    let mut loaded = load_query_index(&a, false, &[], true, 0).expect("test fixture");
    let found = alphas(&mut loaded);
    assert!(
        body_at(&found, "bc/src/lib.rs").is_some(),
        "the merged cache was not served: {found:?}"
    );

    let root = if edited == "b" { &b } else { &bc };
    write_project(root, new);
    restore_old_mtime(&root.join("src/lib.rs"));

    let mut loaded = load_query_index(&a, false, &[], true, 0).expect("test fixture");
    let found = alphas(&mut loaded);
    assert!(
        !found.iter().any(|(_, s)| s.contains(&format!("{old}\n"))),
        "the workspace cache served a stale body of sibling {edited}: {found:?}"
    );
}

#[test]
fn an_edit_under_a_sibling_named_b_is_seen_next_to_one_named_bc() {
    prefix_sibling_edit_is_seen("b", "7", "70");
}

#[test]
fn an_edit_under_a_sibling_named_bc_is_seen_next_to_one_named_b() {
    prefix_sibling_edit_is_seen("bc", "11", "110");
}

/// Project `a` (alpha 1) and sibling `b` (alpha 7) are indexed, one source is
/// edited, and only then is the workspace cache written, merged from the stale
/// on-disk indexes. The cache file is newer than the edit but holds the old body.
/// Returns what a query loads and whether the freshness check flagged the edit.
fn edit_between_index_build_and_cache_write(edit_sibling: bool) -> (Vec<(String, String)>, bool) {
    let tmp = tempfile::tempdir().expect("test fixture");
    let a = tmp.path().join("a");
    let b = tmp.path().join("b");
    write_project(&a, "1");
    write_project(&b, "7");
    fs::create_dir_all(a.join(".pmat")).expect("test fixture");
    fs::write(a.join(".pmat/workspace.toml"), "siblings = [\"../b\"]\n").expect("test fixture");
    set_mtime_ago(&a.join("src/lib.rs"), 400);
    set_mtime_ago(&b.join("src/lib.rs"), 400);
    tick();
    let b_idx = save_index(&b);
    let a_idx = save_index(&a);
    tick();
    if edit_sibling {
        write_project(&b, "70");
    } else {
        write_project(&a, "10");
    }
    tick();
    let mut merged = AgentContextIndex::load(&a_idx).expect("test fixture");
    merged.merge_siblings(&[(b_idx.clone(), "b".to_string())]);
    merged
        .save(&a.join(".pmat/workspace.idx"))
        .expect("test fixture");
    tick();

    // The cache file is newer than the edit, so a check against the cache time
    // alone calls the stale body fresh. The check is asked directly as well,
    // because `alphas` re-reads local sources from disk and would hide it.
    let cached = AgentContextIndex::load(&a.join(".pmat/workspace.idx")).expect("test fixture");
    let sibs: Vec<(PathBuf, String)> = vec![(b_idx, "b".to_string())];
    let flagged = cached_sources_changed(&cached, &a, &sibs, SystemTime::now());
    let mut loaded = load_query_index(&a, false, &[], true, 0).expect("test fixture");
    (alphas(&mut loaded), flagged)
}

#[test]
fn workspace_cache_does_not_serve_a_sibling_body_edited_after_its_index_was_built() {
    let (found, flagged) = edit_between_index_build_and_cache_write(true);
    assert!(
        flagged,
        "the freshness check passed an edited sibling source"
    );
    assert!(
        !found.iter().any(|(_, s)| s.contains(OLD_BODY)),
        "the cache served the sibling's pre-edit body: {found:?}"
    );
}

#[test]
fn workspace_cache_does_not_serve_a_local_body_edited_after_its_index_was_built() {
    let (_, flagged) = edit_between_index_build_and_cache_write(false);
    assert!(flagged, "the freshness check passed an edited local source");
}

/// A source stamped in the same clock tick as the cache write cannot be told from
/// an edit made just after it, so it counts as changed. One tick earlier is clean.
#[test]
fn source_stamps_are_compared_with_the_cache_time_inclusively() {
    let tmp = tempfile::tempdir().expect("test fixture");
    let (a, b) = workspace_fixture(tmp.path());
    let cached = AgentContextIndex::load(&a.join(".pmat/workspace.idx")).expect("test fixture");
    let stamp = source_stamp(&fs::metadata(a.join("src/lib.rs")).expect("test fixture"))
        .expect("test fixture");
    let sibs: Vec<(PathBuf, String)> = vec![(b.join(".pmat/context.idx"), "b".to_string())];

    assert!(
        cached_sources_changed(&cached, &a, &sibs, stamp),
        "equal to the cache time"
    );
    assert!(
        cached_sources_changed(&cached, &a, &sibs, stamp - Duration::from_secs(1)),
        "after the cache time"
    );
    assert!(
        !cached_sources_changed(&cached, &a, &sibs, stamp + Duration::from_secs(1)),
        "before the cache time"
    );
}

/// Issue #2293. Project `a` tracks its own `b/src/lib.rs`, and sibling `b` (at
/// `../b`) has `src/lib.rs`, which the merged cache names `b/src/lib.rs` too. The
/// two keys collide, so the sibling function used to skip the sibling check. The
/// sibling is edited after its index was built, and the cache is written after
/// the edit, so only the sibling check can flag it.
fn local_key_collides_with_sibling_path(edit_sibling: bool) -> bool {
    let tmp = tempfile::tempdir().expect("test fixture");
    let a = tmp.path().join("a");
    let b = tmp.path().join("b");
    write_project(&a.join("b"), "1");
    write_project(&b, "7");
    fs::create_dir_all(a.join(".pmat")).expect("test fixture");
    fs::write(a.join(".pmat/workspace.toml"), "siblings = [\"../b\"]\n").expect("test fixture");
    set_mtime_ago(&a.join("b/src/lib.rs"), 400);
    set_mtime_ago(&b.join("src/lib.rs"), 400);
    tick();
    let b_idx = save_index(&b);
    let a_idx = save_index(&a);
    tick();
    if edit_sibling {
        write_project(&b, "70");
    }
    tick();
    let mut merged = AgentContextIndex::load(&a_idx).expect("test fixture");
    merged.merge_siblings(&[(b_idx.clone(), "b".to_string())]);
    merged
        .save(&a.join(".pmat/workspace.idx"))
        .expect("test fixture");
    tick();

    let cached = AgentContextIndex::load(&a.join(".pmat/workspace.idx")).expect("test fixture");
    let sibs: Vec<(PathBuf, String)> = vec![(b_idx, "b".to_string())];
    cached_sources_changed(&cached, &a, &sibs, SystemTime::now())
}

#[test]
fn sibling_edit_is_flagged_when_a_local_key_shares_its_prefixed_path() {
    assert!(
        local_key_collides_with_sibling_path(true),
        "the freshness check passed an edited sibling source whose path equals a local key"
    );
}

#[test]
fn unedited_sibling_is_not_flagged_when_a_local_key_shares_its_prefixed_path() {
    assert!(
        !local_key_collides_with_sibling_path(false),
        "an unedited sibling was flagged as changed"
    );
}
