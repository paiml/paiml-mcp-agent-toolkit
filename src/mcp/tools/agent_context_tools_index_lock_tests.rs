// MCP IndexManager: stale-index rebuild and writer-lock discipline (GH-2204)
// Included from agent_context_tools.rs.

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod index_lock_mcp_tests {
    use super::*;
    use crate::cli::handlers::query_handler::index_lock::try_writer_lock;

    /// A project with one source file and a valid saved `.pmat/context.idx`.
    fn indexed_project() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::TempDir::new().expect("a temp dir must be creatable");
        let root = dir.path().to_path_buf();
        std::fs::create_dir_all(root.join("src")).expect("creating src/ must succeed");
        std::fs::write(root.join("src/lib.rs"), "pub fn delta() -> u32 { 4 }\n")
            .expect("writing the fixture must succeed");
        let index = AgentContextIndex::build(&root).expect("building the index must succeed");
        let idx_path = root.join(".pmat/context.idx");
        crate::utils::pmat_cache_dir::ensure_parent_dir(&idx_path)
            .expect("creating .pmat must succeed");
        index.save(&idx_path).expect("saving the index must succeed");
        (dir, root)
    }

    /// Tear the manifest in half: the index is now unusable and must be rebuilt.
    fn tear_manifest(root: &std::path::Path) {
        let manifest = root.join(".pmat/context.idx/manifest.json");
        let whole = std::fs::read_to_string(&manifest).expect("the manifest must be readable");
        std::fs::write(&manifest, &whole[..whole.len() / 2]).expect("tearing must succeed");
    }

    #[tokio::test]
    async fn stale_index_through_mcp_path_is_rebuilt() {
        let (_dir, root) = indexed_project();
        tear_manifest(&root);
        let manager = IndexManager::new(root.clone());

        let index = manager
            .get_index()
            .await
            .expect("an unusable index must be rebuilt, not reported as an error");
        assert!(!index.all_functions().is_empty(), "the rebuilt index has functions");
        assert!(
            AgentContextIndex::load(&root.join(".pmat/context.idx")).is_ok(),
            "the rebuilt index is saved back to disk"
        );
    }

    #[tokio::test]
    async fn busy_writer_lock_neither_deletes_nor_hangs() {
        let (_dir, root) = indexed_project();
        tear_manifest(&root);
        let idx_path = root.join(".pmat/context.idx");
        let _live_writer = try_writer_lock(&idx_path)
            .expect("the lock file must open")
            .expect("the lock must be free to take");
        let manager = IndexManager::new(root.clone());

        let result = tokio::time::timeout(std::time::Duration::from_secs(20), manager.get_index())
            .await
            .expect("a busy lock must not block the caller");

        assert!(
            result.is_err(),
            "with no last good index a busy lock must be an error"
        );
        let err = result.err().unwrap_or_default();
        assert!(
            err.contains("retry"),
            "the error must say to retry, got: {err}"
        );
        assert!(
            idx_path.join("manifest.json").exists(),
            "a reader must never delete a live writer's index"
        );
    }

    #[tokio::test]
    async fn busy_writer_lock_serves_last_good_index_on_rebuild() {
        let (_dir, root) = indexed_project();
        let manager = IndexManager::new(root.clone());
        let good = manager.get_index().await.expect("a good index must load");

        let idx_path = root.join(".pmat/context.idx");
        let _live_writer = try_writer_lock(&idx_path)
            .expect("the lock file must open")
            .expect("the lock must be free to take");

        let served = tokio::time::timeout(std::time::Duration::from_secs(20), manager.rebuild_index())
            .await
            .expect("a busy lock must not block the rebuild")
            .expect("with a last good index a busy lock serves it");
        assert!(Arc::ptr_eq(&good, &served), "the last good index is served");
        assert!(
            idx_path.join("manifest.json").exists(),
            "a busy rebuild must not delete the index on disk"
        );
    }

    /// `gone.rs` declares `ghost`, `lib.rs` declares `delta`; both are indexed.
    fn two_file_project() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::TempDir::new().expect("a temp dir must be creatable");
        let root = dir.path().to_path_buf();
        std::fs::create_dir_all(root.join("src")).expect("creating src/ must succeed");
        std::fs::write(root.join("src/gone.rs"), "pub fn ghost() -> u32 { 9 }\n")
            .expect("writing the fixture must succeed");
        std::fs::write(root.join("src/lib.rs"), "pub fn delta() -> u32 { 4 }\n")
            .expect("writing the fixture must succeed");
        let index = AgentContextIndex::build(&root).expect("building the index must succeed");
        let idx_path = root.join(".pmat/context.idx");
        crate::utils::pmat_cache_dir::ensure_parent_dir(&idx_path)
            .expect("creating .pmat must succeed");
        index.save(&idx_path).expect("saving the index must succeed");
        (dir, root)
    }

    /// Red reproduction: after a file is deleted and `.pmat/` is read-only, the
    /// in-memory index is renumbered but the on-disk FTS rows still carry the old
    /// ids. Scoring must not map a hit onto the wrong (or a missing) function.
    #[tokio::test]
    async fn read_only_pmat_after_deleted_file_scores_match_served_functions() {
        let (_dir, root) = two_file_project();
        std::fs::remove_file(root.join("src/gone.rs")).expect("removing the file must succeed");
        use std::os::unix::fs::PermissionsExt;
        let pmat = root.join(".pmat");
        let original_mode = std::fs::metadata(&pmat)
            .expect("the .pmat metadata must be readable")
            .permissions()
            .mode();
        std::fs::set_permissions(&pmat, std::fs::Permissions::from_mode(0o555))
            .expect("making .pmat read-only must succeed");
        assert!(
            std::fs::write(pmat.join("probe"), b"x").is_err(),
            "the test needs a non-writable .pmat; running as root would make it vacuous"
        );

        let manager = IndexManager::new(root.clone());
        let index = manager.get_index().await.expect("the index must load");
        let scores = index
            .calculate_relevance_scores("delta")
            .expect("scoring must not fail");
        let functions = index.all_functions();
        let served: Vec<String> = scores
            .iter()
            .map(|(idx, _)| {
                functions
                    .get(*idx)
                    .map_or_else(|| format!("<out of range {idx}>"), |f| f.function_name.clone())
            })
            .collect();

        // Restore write access so the temp dir can be removed, then assert.
        std::fs::set_permissions(&pmat, std::fs::Permissions::from_mode(original_mode))
            .expect("restoring .pmat permissions must succeed");

        assert!(!served.is_empty(), "the query for `delta` must score something");
        assert!(
            served.iter().all(|name| name == "delta"),
            "every score must map to the served `delta` function, got: {served:?}"
        );
    }

    /// Same-count swap: `gone.rs` (ghost) is replaced by `zz_new.rs` (omega), so the
    /// in-memory list keeps two functions and every stale FTS id is in range. The
    /// deleted name must still score nothing: the stale DB must not be consulted.
    #[tokio::test]
    async fn read_only_pmat_same_count_swap_serves_no_deleted_name() {
        let (_dir, root) = two_file_project();
        std::fs::remove_file(root.join("src/gone.rs")).expect("removing the file must succeed");
        std::fs::write(root.join("src/zz_new.rs"), "pub fn omega() -> u32 { 7 }\n")
            .expect("writing the fixture must succeed");
        use std::os::unix::fs::PermissionsExt;
        let pmat = root.join(".pmat");
        let original_mode = std::fs::metadata(&pmat)
            .expect("the .pmat metadata must be readable")
            .permissions()
            .mode();
        std::fs::set_permissions(&pmat, std::fs::Permissions::from_mode(0o555))
            .expect("making .pmat read-only must succeed");
        assert!(
            std::fs::write(pmat.join("probe"), b"x").is_err(),
            "the test needs a non-writable .pmat; running as root would make it vacuous"
        );

        let manager = IndexManager::new(root.clone());
        let index = manager.get_index().await.expect("the index must load");
        let scores = index
            .calculate_relevance_scores("ghost")
            .expect("scoring must not fail");

        std::fs::set_permissions(&pmat, std::fs::Permissions::from_mode(original_mode))
            .expect("restoring .pmat permissions must succeed");
        assert!(
            scores.is_empty(),
            "a deleted name must score nothing, got {scores:?}"
        );
    }

    /// Bounds pin: a DB with more rows than the in-memory index must not yield a
    /// hit past the served function list. The DB is the two-function saved index;
    /// the in-memory index has one function (`delta`).
    #[test]
    fn fts_hit_past_served_functions_is_dropped() {
        let (_dir, root) = two_file_project();
        let saved = AgentContextIndex::load(&root.join(".pmat/context.idx"))
            .expect("the saved index must load");
        let two_fn_db = saved
            .db_path()
            .expect("the saved index must have a DB")
            .to_path_buf();
        let name = saved
            .all_functions()
            .iter()
            .enumerate()
            .find(|(pos, _)| *pos >= 1)
            .map(|(_, f)| f.function_name.clone())
            .expect("the two-file DB must hold a function past position 0");

        let (_one_dir, one_root) = indexed_project();
        let mut one = AgentContextIndex::build(&one_root).expect("building the index must succeed");
        assert_eq!(one.all_functions().len(), 1, "the in-memory index has one function");
        one.set_db_path_for_test(Some(two_fn_db));

        let scores = one
            .calculate_relevance_scores(&name)
            .expect("scoring must not fail");
        assert!(
            scores.iter().all(|(idx, _)| *idx < 1),
            "a hit past the one served function must be dropped, got {scores:?}"
        );
    }

    /// Err-branch pin: a failed incremental update still serves source bodies.
    #[test]
    fn failed_incremental_update_serves_index_with_source() {
        let (_dir, root) = indexed_project();
        let idx_path = root.join(".pmat/context.idx");
        let existing = AgentContextIndex::load(&idx_path).expect("the saved index must load");
        let gone = root.join("no-such-project-root");
        let served = incremental_update_loaded(&gone, &idx_path, existing)
            .expect("a failed update serves the existing index");
        assert!(!served.all_functions().is_empty(), "the served index has functions");
        assert!(
            served.all_functions().iter().all(|f| !f.source.is_empty()),
            "every served function must carry its source body"
        );
    }
}
