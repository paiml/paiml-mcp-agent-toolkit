// IndexManager implementation
// Split from agent_context_tools.rs for maintainability

/// Message for a rebuild that a live writer in another process holds the lock for.
const INDEX_BUSY_MSG: &str = "index is being rebuilt by another pmat process; retry shortly";

/// Rebuild and save the index under the writer lock, without waiting.
///
/// The old index stays live while the new one is built, and the swap is a
/// rename (`save_via_staging`), so a reader never sees "no index" mid-rebuild.
/// `Ok(None)` means the lock is busy: a live writer holds it, or the lock file
/// cannot be opened. Either way the caller must neither delete nor rewrite
/// anything and must not block.
fn rebuild_under_writer_lock(
    project_path: &std::path::Path,
    index_path: &std::path::Path,
) -> Result<Option<AgentContextIndex>, String> {
    let writer = crate::cli::handlers::query_handler::index_lock::try_writer_lock(index_path)
        .unwrap_or(None);
    let Some(_writer) = writer else {
        return Ok(None);
    };
    let index = AgentContextIndex::build(project_path)?;
    crate::utils::pmat_cache_dir::ensure_parent_dir(index_path)
        .map_err(|e| format!("Failed to create .pmat directory: {}", e))?;
    index.save_via_staging(index_path)?;
    Ok(Some(index))
}

/// Test fixture: build and save an index with no writer lock. Production code
/// never calls this; every production write goes through `rebuild_under_writer_lock`
/// or `save_via_staging` under the lock.
#[cfg(test)]
fn build_and_save_index(
    project_path: &std::path::Path,
    index_path: &std::path::Path,
) -> Result<AgentContextIndex, String> {
    let idx = AgentContextIndex::build(project_path)?;
    crate::utils::pmat_cache_dir::ensure_parent_dir(index_path)
        .map_err(|e| format!("Failed to create .pmat directory: {}", e))?;
    idx.save(index_path)?;
    Ok(idx)
}

/// Build or incrementally load an `AgentContextIndex` for a given project root.
///
/// When `persist_new` is `false`, an unindexed caller-supplied subdirectory is
/// built in-memory without writing `.pmat/` sidecars onto disk. When
/// `merge_siblings` is `false`, sibling repos outside `project_path` are never
/// merged (preserving workspace confinement). Every write goes through the
/// writer lock; a busy lock serves `last_good` or returns `INDEX_BUSY_MSG`.
fn load_or_build_index_scoped(
    project_path: &std::path::Path,
    persist_new: bool,
    merge_siblings: bool,
    last_good: Option<Arc<AgentContextIndex>>,
) -> Result<Arc<AgentContextIndex>, String> {
    let index_path = project_path.join(".pmat/context.idx");
    let mut index = match load_base_index(project_path, &index_path, persist_new, last_good)? {
        Ok(index) => index,
        Err(served) => return Ok(served),
    };

    if merge_siblings {
        let siblings = AgentContextIndex::discover_sibling_indexes(project_path);
        if !siblings.is_empty() {
            index.merge_siblings(&siblings);
        }
    }
    Ok(Arc::new(index))
}

/// The project's own index, before sibling merge. `Err` carries `last_good`, served
/// as-is when the writer lock is busy and the index cannot be read or built now.
fn load_base_index(
    project_path: &std::path::Path,
    index_path: &std::path::Path,
    persist_new: bool,
    last_good: Option<Arc<AgentContextIndex>>,
) -> Result<Result<AgentContextIndex, Arc<AgentContextIndex>>, String> {
    if index_path.exists() {
        return load_existing_index(project_path, index_path, last_good);
    }
    if !persist_new {
        return Ok(Ok(AgentContextIndex::build(project_path)?));
    }
    match rebuild_under_writer_lock(project_path, index_path)? {
        Some(built) => Ok(Ok(built)),
        None => busy_or_last_good(last_good, INDEX_BUSY_MSG.to_string()),
    }
}

/// Load the index on disk, or rebuild it when it cannot be read.
fn load_existing_index(
    project_path: &std::path::Path,
    index_path: &std::path::Path,
    last_good: Option<Arc<AgentContextIndex>>,
) -> Result<Result<AgentContextIndex, Arc<AgentContextIndex>>, String> {
    match AgentContextIndex::load(index_path) {
        Ok(existing) => Ok(Ok(incremental_update_loaded(
            project_path,
            index_path,
            existing,
        )?)),
        Err(reason) => match rebuild_under_writer_lock(project_path, index_path)? {
            Some(rebuilt) => Ok(Ok(rebuilt)),
            None => busy_or_last_good(last_good, format!("{INDEX_BUSY_MSG} ({reason})")),
        },
    }
}

/// `last_good` when present, otherwise the busy message as an error.
fn busy_or_last_good(
    last_good: Option<Arc<AgentContextIndex>>,
    busy: String,
) -> Result<Result<AgentContextIndex, Arc<AgentContextIndex>>, String> {
    match last_good {
        Some(index) => Ok(Err(index)),
        None => Err(busy),
    }
}

fn incremental_update_loaded(
    project_path: &std::path::Path,
    index_path: &std::path::Path,
    existing: AgentContextIndex,
) -> Result<AgentContextIndex, String> {
    if existing.manifest().file_checksums.is_empty() {
        return Ok(existing);
    }
    match AgentContextIndex::build_incremental_if_changed(project_path, &existing) {
        Ok(None) | Err(_) => Ok(existing),
        Ok(Some(mut updated)) => {
            // Backfill deferred (empty) source for reused entries before save()
            // rewrites the DB, or every reused row would persist with source=''.
            updated.load_all_source();
            // This is the reader path: persist only under the writer lock. A busy
            // lock (or one that cannot be opened) skips the save and serves the
            // in-memory update, which is what the caller asked for anyway.
            if let Ok(Some(_writer)) =
                crate::cli::handlers::query_handler::index_lock::try_writer_lock(index_path)
            {
                let _ = updated.save_via_staging(index_path);
            }
            Ok(updated)
        }
    }
}

/// Deadline for blocking index load/build operations on the MCP server (#2236).
/// Configurable via `PMAT_MCP_INDEX_TIMEOUT_SECS` (defaults to 60s).
fn index_build_deadline() -> std::time::Duration {
    let secs = std::env::var("PMAT_MCP_INDEX_TIMEOUT_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|&n| n > 0)
        .unwrap_or(60);
    std::time::Duration::from_secs(secs)
}

/// Offload blocking index work to Tokio's blocking pool with a bounded deadline (#2236).
async fn run_blocking_with_deadline<T, F>(
    label: &'static str,
    deadline: std::time::Duration,
    work: F,
) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    let started = std::time::Instant::now();
    let handle = tokio::task::spawn_blocking(work);
    match tokio::time::timeout(deadline, handle).await {
        Ok(Ok(res)) => res,
        Ok(Err(join_err)) => Err(format!("index {label} task panicked: {join_err}")),
        Err(_) => Err(format!(
            "index is still building ({label}, elapsed {}s); retry shortly",
            started.elapsed().as_secs()
        )),
    }
}

/// The default-root index brought up to the source tree, or `None` when the
/// cached one is still current. A changed tree reloads through
/// `load_or_build_index_scoped`, the same path as the first build. A failed walk
/// or reload keeps the cached index rather than failing the query.
fn reload_if_changed(
    project_path: &std::path::Path,
    cached: &Arc<AgentContextIndex>,
) -> Option<Arc<AgentContextIndex>> {
    match AgentContextIndex::build_incremental_if_changed(project_path, cached) {
        Ok(None) | Err(_) => None,
        Ok(Some(_)) => {
            load_or_build_index_scoped(project_path, true, true, Some(Arc::clone(cached))).ok()
        }
    }
}

fn canonical_root(path: &std::path::Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Read the latest modification time of `.pmat/context.idx` (or `.pmat/context.db`)
/// to detect external index refreshes on disk.
fn index_disk_mtime(project_path: &std::path::Path) -> Option<SystemTime> {
    let idx_mtime = std::fs::metadata(project_path.join(".pmat/context.idx"))
        .and_then(|m| m.modified())
        .ok();
    let db_mtime = std::fs::metadata(project_path.join(".pmat/context.db"))
        .and_then(|m| m.modified())
        .ok();
    match (idx_mtime, db_mtime) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

fn evict_lru_if_full(cache: &mut std::collections::HashMap<PathBuf, CachedWorkspaceIndex>) {
    while cache.len() > MAX_WORKSPACE_INDEXES {
        let oldest_key = cache
            .iter()
            .min_by_key(|(_, entry)| entry.last_used.load(Ordering::Relaxed))
            .map(|(k, _)| k.clone());
        let Some(key) = oldest_key else {
            break;
        };
        cache.remove(&key);
    }
}

impl IndexManager {
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    /// Create a new instance.
    pub fn new(project_path: PathBuf) -> Self {
        Self {
            index: RwLock::new(None),
            project_path,
            workspace_indexes: RwLock::new(std::collections::HashMap::new()),
            access_seq: AtomicU64::new(1),
            build_locks: Mutex::new(std::collections::HashMap::new()),
        }
    }

    /// Configured default workspace root for this manager.
    #[must_use]
    pub fn project_root(&self) -> &std::path::Path {
        &self.project_path
    }

    fn next_access_seq(&self) -> u64 {
        self.access_seq.fetch_add(1, Ordering::Relaxed)
    }

    async fn key_lock(&self, key: &PathBuf) -> Arc<Mutex<()>> {
        let mut locks = self.build_locks.lock().await;
        if locks.len() > MAX_WORKSPACE_INDEXES * 2 {
            locks.retain(|_, lock| Arc::strong_count(lock) > 1);
        }
        Arc::clone(
            locks
                .entry(key.clone())
                .or_insert_with(|| Arc::new(Mutex::new(()))),
        )
    }

    /// Revalidate the default-root index against the source tree: the same check
    /// `get_index_for` runs for other roots. Single-flight under the key lock: a task
    /// that waited for the lock serves what a sibling task just refreshed.
    async fn revalidate_default(&self, seen: Arc<AgentContextIndex>) -> Arc<AgentContextIndex> {
        let key = canonical_root(&self.project_path);
        let lock = self.key_lock(&key).await;
        let _build_guard = lock.lock().await;

        let Some(current) = self.index.read().await.as_ref().map(Arc::clone) else {
            return seen;
        };
        if !Arc::ptr_eq(&current, &seen) {
            return current;
        }
        let project_path = self.project_path.clone();
        let current_for_bg = Arc::clone(&current);
        let fresh = run_blocking_with_deadline("revalidate", index_build_deadline(), move || {
            Ok(reload_if_changed(&project_path, &current_for_bg))
        })
        .await
        .ok()
        .flatten();
        let Some(fresh) = fresh else {
            return current;
        };
        let mut guard = self.index.write().await;
        *guard = Some(Arc::clone(&fresh));
        fresh
    }

    /// Get or build the index, using incremental updates when possible.
    /// Returns a shared `Arc<AgentContextIndex>` without deep-cloning the index.
    /// A cached index is revalidated against the source tree on every call; an
    /// unchanged tree serves the same `Arc`.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn get_index(&self) -> Result<Arc<AgentContextIndex>, String> {
        let cached = self.index.read().await.as_ref().map(Arc::clone);
        if let Some(seen) = cached {
            return Ok(self.revalidate_default(seen).await);
        }

        let key = canonical_root(&self.project_path);
        let lock = self.key_lock(&key).await;
        let _build_guard = lock.lock().await;

        {
            let guard = self.index.read().await;
            if let Some(idx) = guard.as_ref() {
                return Ok(Arc::clone(idx));
            }
        }

        let project_path = self.project_path.clone();
        let index = run_blocking_with_deadline("load", index_build_deadline(), move || {
            load_or_build_index_scoped(&project_path, true, true, None)
        })
        .await?;
        {
            let mut guard = self.index.write().await;
            *guard = Some(Arc::clone(&index));
        }

        Ok(index)
    }

    /// Force rebuild the index and return a shared `Arc<AgentContextIndex>`.
    /// The rebuild runs under the writer lock. If a live writer holds it, the last
    /// good index is returned (or a retry error when there is none) and nothing is
    /// deleted or rewritten.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn rebuild_index(&self) -> Result<Arc<AgentContextIndex>, String> {
        let key = canonical_root(&self.project_path);
        let lock = self.key_lock(&key).await;
        let _build_guard = lock.lock().await;

        let project_path = self.project_path.clone();
        let index_path = self.project_path.join(".pmat/context.idx");
        let rebuilt = run_blocking_with_deadline("rebuild", index_build_deadline(), move || {
            rebuild_under_writer_lock(&project_path, &index_path)
        })
        .await?;
        let index = match rebuilt {
            Some(rebuilt) => Arc::new(rebuilt),
            None => {
                let last_good = self.index.read().await.as_ref().map(Arc::clone);
                return last_good.ok_or_else(|| INDEX_BUSY_MSG.to_string());
            }
        };

        {
            let mut guard = self.index.write().await;
            *guard = Some(Arc::clone(&index));
        }

        Ok(index)
    }

    async fn insert_workspace_index(
        &self,
        key: PathBuf,
        index: Arc<AgentContextIndex>,
        index_mtime: Option<SystemTime>,
    ) {
        let entry = CachedWorkspaceIndex {
            index,
            last_used: AtomicU64::new(self.next_access_seq()),
            index_mtime,
        };
        let mut guard = self.workspace_indexes.write().await;
        guard.insert(key, entry);
        evict_lru_if_full(&mut guard);
    }

    /// Get or build the index for a confined workspace path without restarting the server.
    /// Uses single-flight per-key locking and a bounded LRU cache. A cached entry is
    /// served only while both its `.pmat/context.{idx,db}` marker and the source tree
    /// are unchanged (stat-first walk, no clone when nothing changed); a source edit
    /// reloads a pre-indexed workspace and refreshes an unindexed one in memory.
    /// The one exception is a pre-indexed workspace whose manifest has no file
    /// checksums: there is nothing to walk against, so it is served as is, exactly
    /// as `load_with_incremental_update` and the CLI loader serve it.
    /// Does not write `.pmat/` into unindexed subdirectories or merge external sibling repos.
    pub async fn get_index_for(
        &self,
        project_path: &std::path::Path,
    ) -> Result<Arc<AgentContextIndex>, String> {
        let key = canonical_root(project_path);
        if key == canonical_root(&self.project_path) {
            return self.get_index().await;
        }

        let lock = self.key_lock(&key).await;
        let _build_guard = lock.lock().await;

        if let Some(cached) = self.revalidate_cached_workspace(&key).await? {
            return Ok(cached);
        }

        let last_good = self.cached_workspace(&key).await;
        let key_for_bg = key.clone();
        let index = run_blocking_with_deadline("load_workspace", index_build_deadline(), move || {
            load_or_build_index_scoped(&key_for_bg, false, false, last_good)
        })
        .await?;
        // Capture the index-file mtime AFTER loading: for a pre-indexed workspace
        // `load_with_incremental_update` re-saves `.pmat/context.idx`, so a marker
        // read before the load is already stale and every later lookup would miss.
        let post_load_mtime = index_disk_mtime(&key);
        self.insert_workspace_index(key, Arc::clone(&index), post_load_mtime)
            .await;
        Ok(index)
    }

    /// Revalidate a cached workspace index. The `.pmat/` marker alone cannot see
    /// source edits (nothing rewrites it when a `.rs` file changes), so a cached
    /// entry whose marker still matches is ALSO checked against the source tree
    /// with the stat-first incremental walk (no clone when nothing changed).
    /// * unchanged => the cached `Arc`;
    /// * changed, unindexed (no marker) => refreshed in memory, never persisted;
    /// * changed or marker moved, pre-indexed => `Ok(None)`: the caller reloads
    ///   through `load_with_incremental_update`, which persists the update.
    ///
    /// `Ok(None)` means "no usable cached entry; load from scratch".
    async fn revalidate_cached_workspace(
        &self,
        key: &PathBuf,
    ) -> Result<Option<Arc<AgentContextIndex>>, String> {
        let disk_mtime = index_disk_mtime(key);
        let cached = {
            let guard = self.workspace_indexes.read().await;
            match guard.get(key) {
                Some(entry) if entry.index_mtime == disk_mtime => Arc::clone(&entry.index),
                _ => return Ok(None),
            }
        };
        // A pre-indexed index loaded without checksums cannot be walked against;
        // `load_with_incremental_update` serves such an index as is, so do we.
        if disk_mtime.is_some() && cached.manifest().file_checksums.is_empty() {
            self.touch_workspace(key).await;
            return Ok(Some(cached));
        }
        let key_for_bg = key.clone();
        let cached_for_bg = Arc::clone(&cached);
        let changed =
            run_blocking_with_deadline("revalidate_workspace", index_build_deadline(), move || {
                AgentContextIndex::build_incremental_if_changed(&key_for_bg, &cached_for_bg)
            })
            .await?;
        match changed {
            None => {
                self.touch_workspace(key).await;
                Ok(Some(cached))
            }
            Some(_) if disk_mtime.is_some() => Ok(None),
            Some(updated) => {
                let updated = Arc::new(updated);
                self.insert_workspace_index(key.clone(), Arc::clone(&updated), None)
                    .await;
                Ok(Some(updated))
            }
        }
    }

    /// The cached index for a workspace root, if any: the last good one to serve
    /// while a live writer holds the lock.
    async fn cached_workspace(&self, key: &PathBuf) -> Option<Arc<AgentContextIndex>> {
        self.workspace_indexes
            .read()
            .await
            .get(key)
            .map(|entry| Arc::clone(&entry.index))
    }

    async fn touch_workspace(&self, key: &PathBuf) {
        if let Some(entry) = self.workspace_indexes.read().await.get(key) {
            entry
                .last_used
                .store(self.next_access_seq(), Ordering::Relaxed);
        }
    }

    /// Force rebuild the index for a workspace root and replace any cached entry.
    /// Only a workspace that already has a `.pmat/context.idx` gets the rebuild
    /// saved back; an unindexed one (for example an external
    /// `PMAT_ALLOWED_WORKSPACES` repo) is rebuilt in memory, so a read-only
    /// query never writes `.pmat/` into it, the same rule `get_index_for` keeps.
    pub async fn rebuild_index_for(
        &self,
        project_path: &std::path::Path,
    ) -> Result<Arc<AgentContextIndex>, String> {
        let key = canonical_root(project_path);
        if key == canonical_root(&self.project_path) {
            return self.rebuild_index().await;
        }

        let lock = self.key_lock(&key).await;
        let _build_guard = lock.lock().await;

        let index_path = key.join(".pmat/context.idx");
        let index = if index_path.exists() {
            self.rebuild_indexed_workspace(&key, &index_path).await?
        } else {
            let key_for_bg = key.clone();
            let built =
                run_blocking_with_deadline("build_workspace", index_build_deadline(), move || {
                    AgentContextIndex::build(&key_for_bg)
                })
                .await?;
            Arc::new(built)
        };
        let post_save_mtime = index_disk_mtime(&key);
        self.insert_workspace_index(key, Arc::clone(&index), post_save_mtime)
            .await;
        Ok(index)
    }

    async fn rebuild_indexed_workspace(
        &self,
        key: &PathBuf,
        index_path: &std::path::Path,
    ) -> Result<Arc<AgentContextIndex>, String> {
        let key_for_bg = key.clone();
        let path_for_bg = index_path.to_path_buf();
        let rebuilt =
            run_blocking_with_deadline("rebuild_workspace", index_build_deadline(), move || {
                rebuild_under_writer_lock(&key_for_bg, &path_for_bg)
            })
            .await?;
        match rebuilt {
            Some(idx) => Ok(Arc::new(idx)),
            None => self
                .cached_workspace(key)
                .await
                .ok_or_else(|| INDEX_BUSY_MSG.to_string()),
        }
    }

    #[cfg(test)]
    pub(crate) async fn workspace_cache_len(&self) -> usize {
        self.workspace_indexes.read().await.len()
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod default_root_revalidate_tests {
    use super::*;

    /// A nested temp repo with one source file. The nesting keeps the root deterministic.
    fn repo_with_one_fn() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::TempDir::new().expect("a temp dir must be creatable");
        let root = dir.path().join("repo");
        std::fs::create_dir_all(root.join("src")).expect("creating src/ must succeed");
        std::fs::write(root.join("src/lib.rs"), "pub fn before_edit() -> u32 { 1 }\n")
            .expect("writing the fixture must succeed");
        (dir, root)
    }

    fn has_fn(index: &AgentContextIndex, name: &str) -> bool {
        index.all_functions().iter().any(|f| f.function_name == name)
    }

    #[tokio::test]
    async fn default_root_finds_a_function_written_after_startup() {
        let (_dir, root) = repo_with_one_fn();
        let manager = IndexManager::new(root.clone());
        let first = manager.get_index().await.expect("the first build must succeed");
        assert!(has_fn(&first, "before_edit"), "the startup build sees the fixture");

        std::fs::write(
            root.join("src/fresh.rs"),
            "pub fn added_after_startup_2232() -> u32 { 2 }\n",
        )
        .expect("writing the new file must succeed");

        let second = manager.get_index().await.expect("the revalidated query must succeed");
        assert!(
            has_fn(&second, "added_after_startup_2232"),
            "a function written after startup must be found by the default root"
        );
    }

    #[tokio::test]
    async fn unchanged_default_root_serves_the_same_arc() {
        let (_dir, root) = repo_with_one_fn();
        let manager = IndexManager::new(root);
        let first = manager.get_index().await.expect("the first build must succeed");
        let second = manager.get_index().await.expect("the second query must succeed");
        assert!(Arc::ptr_eq(&first, &second), "an unchanged tree must serve the cached Arc");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn blocking_work_does_not_stall_async_runtime_and_enforces_deadline() {
        let slow = run_blocking_with_deadline(
            "test_slow",
            std::time::Duration::from_millis(30),
            || {
                std::thread::sleep(std::time::Duration::from_millis(180));
                Ok(42usize)
            },
        );
        let fast = async {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            7usize
        };
        let (slow_res, fast_val) = tokio::join!(slow, fast);
        assert_eq!(fast_val, 7);
        let err = slow_res.expect_err("slow build must hit deadline");
        assert!(err.contains("still building"), "unexpected err: {err}");
    }
}
