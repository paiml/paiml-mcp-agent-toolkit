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

    /// Take the writer lock, waiting for a release that is still in flight.
    ///
    /// A lock file descriptor can outlive its guard for a moment: a parallel test
    /// that spawns a child process holds a copy of the fd until the child execs.
    /// Polls `try_writer_lock` in 10 ms steps for at most 5 s and returns the held
    /// guard. It never weakens an assertion about a lock that is meant to be held.
    fn take_writer_lock(index_path: &std::path::Path) -> std::fs::File {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            if let Some(file) = try_writer_lock(index_path).expect("the lock file must open") {
                return file;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the writer lock was still held 5 s after its previous holder dropped it"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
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
        let _live_writer = take_writer_lock(&idx_path);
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
        let _live_writer = take_writer_lock(&idx_path);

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

    #[test]
    fn take_writer_lock_waits_for_a_release_in_flight() {
        let dir = tempfile::TempDir::new().expect("a temp dir must be creatable");
        let idx_path = dir.path().join(".pmat/context.idx");
        let guard = try_writer_lock(&idx_path)
            .expect("the lock file must open")
            .expect("the lock must be free to take");

        let releaser = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            drop(guard);
        });

        let _retaken = take_writer_lock(&idx_path);
        releaser.join().expect("the releasing thread must not panic");
    }
}
