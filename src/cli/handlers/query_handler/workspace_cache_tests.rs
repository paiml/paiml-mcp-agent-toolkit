//! Workspace-cache fast path must not serve a body that changed on disk.
//!
//! `is_workspace_cache_fresh` compares index-file mtimes only, so an edit to a
//! source file leaves the cache "fresh" and the query returned the old body.

use super::indexing::load_query_index;
use crate::services::agent_context::AgentContextIndex;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

fn write_project(root: &Path, body: &str) {
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(
        root.join("src/lib.rs"),
        format!("pub fn alpha() -> u32 {{\n    {body}\n}}\n"),
    )
    .unwrap();
}

fn set_mtime_ago(path: &Path, secs_ago: u64) {
    let when = SystemTime::now() - Duration::from_secs(secs_ago);
    fs::OpenOptions::new()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(when)
        .unwrap();
}

fn save_index(project: &Path, blob: &Path) {
    let idx = AgentContextIndex::build_with_max_files(project, 0).unwrap();
    fs::create_dir_all(blob.parent().unwrap()).unwrap();
    idx.save_via_staging(blob).unwrap();
}

/// Project `A` lists sibling `B`, so `load_query_index` takes the
/// workspace-cache fast path with a non-empty sibling list.
fn workspace_fixture(tmp: &Path) -> PathBuf {
    let a = tmp.join("a");
    let b = tmp.join("b");
    write_project(&a, "1");
    write_project(&b, "7");
    fs::create_dir_all(a.join(".pmat")).unwrap();
    fs::write(a.join(".pmat/workspace.toml"), "siblings = [\"../b\"]\n").unwrap();
    save_index(&b, &b.join(".pmat/context.idx"));
    save_index(&a, &a.join(".pmat/context.idx"));
    save_index(&a, &a.join(".pmat/workspace.idx"));
    // Sources predate every index file, and the cache is newer than the sibling
    // and the local index.
    set_mtime_ago(&a.join("src/lib.rs"), 400);
    set_mtime_ago(&b.join("src/lib.rs"), 400);
    set_mtime_ago(&b.join(".pmat/context.idx/manifest.json"), 300);
    set_mtime_ago(&a.join(".pmat/context.idx/manifest.json"), 200);
    set_mtime_ago(&a.join(".pmat/workspace.idx/manifest.json"), 100);
    a
}

#[test]
fn untouched_sources_keep_the_workspace_cache_answer() {
    let tmp = tempfile::tempdir().unwrap();
    let a = workspace_fixture(tmp.path());

    let mut loaded = load_query_index(&a, false, &[], true, 0).unwrap();
    loaded.load_all_source();
    let alpha = loaded
        .all_functions()
        .iter()
        .find(|f| f.function_name == "alpha")
        .expect("alpha is indexed");
    assert!(alpha.source.contains("\n    1\n"), "got {:?}", alpha.source);
}

#[test]
fn workspace_cache_does_not_serve_a_body_whose_source_was_deleted() {
    let tmp = tempfile::tempdir().unwrap();
    let a = workspace_fixture(tmp.path());

    // The recorded source is gone. Its cached body must not be served.
    fs::remove_file(a.join("src/lib.rs")).unwrap();

    if let Ok(mut loaded) = load_query_index(&a, false, &[], true, 0) {
        loaded.load_all_source();
        assert!(
            !loaded
                .all_functions()
                .iter()
                .any(|f| f.function_name == "alpha"),
            "the workspace cache served a body whose source was deleted"
        );
    }
}

#[test]
fn workspace_cache_does_not_serve_a_body_after_an_mtime_restored_edit() {
    let tmp = tempfile::tempdir().unwrap();
    let a = workspace_fixture(tmp.path());

    // Edit the source, then give it an mtime from before the cache was written,
    // as cp -p, tar -x or rsync -t would. Only the inode change time records the edit.
    write_project(&a, "42");
    let before_cache = SystemTime::now() - Duration::from_secs(400);
    fs::OpenOptions::new()
        .write(true)
        .open(a.join("src/lib.rs"))
        .unwrap()
        .set_modified(before_cache)
        .unwrap();

    let mut loaded = load_query_index(&a, false, &[], true, 0).unwrap();
    loaded.load_all_source();
    let alpha = loaded
        .all_functions()
        .iter()
        .find(|f| f.function_name == "alpha")
        .expect("alpha is indexed");
    assert!(
        alpha.source.contains("42"),
        "the workspace cache served a body edited under a restored mtime: {:?}",
        alpha.source
    );
}

#[test]
fn workspace_cache_serves_the_body_on_disk_after_a_source_edit() {
    let tmp = tempfile::tempdir().unwrap();
    let a = workspace_fixture(tmp.path());

    // Edit the source only. No index file is rewritten, so mtimes still say "fresh".
    write_project(&a, "42");

    let mut loaded = load_query_index(&a, false, &[], true, 0).unwrap();
    loaded.load_all_source();
    let alpha = loaded
        .all_functions()
        .iter()
        .find(|f| f.function_name == "alpha")
        .expect("alpha is indexed");
    assert!(
        alpha.source.contains("42"),
        "the workspace cache served a stale body: {:?}",
        alpha.source
    );
}
