// IndexManager implementation
// Split from agent_context_tools.rs for maintainability

/// Build or incrementally load an `AgentContextIndex` for a given project root.
///
/// When `persist_new` is `false`, an unindexed caller-supplied subdirectory is
/// built in-memory without writing `.pmat/` sidecars onto disk. When
/// `merge_siblings` is `false`, sibling repos outside `project_path` are never
/// merged (preserving workspace confinement).
fn load_or_build_index_scoped(
    project_path: &std::path::Path,
    persist_new: bool,
    merge_siblings: bool,
) -> Result<AgentContextIndex, String> {
    let index_path = project_path.join(".pmat/context.idx");
    let mut index = if index_path.exists() {
        load_with_incremental_update(project_path, &index_path)?
    } else if persist_new {
        build_and_save_index(project_path, &index_path)?
    } else {
        AgentContextIndex::build(project_path)?
    };

    if merge_siblings {
        let siblings = AgentContextIndex::discover_sibling_indexes(project_path);
        if !siblings.is_empty() {
            index.merge_siblings(&siblings);
        }
    }
    Ok(index)
}

fn load_with_incremental_update(
    project_path: &std::path::Path,
    index_path: &std::path::Path,
) -> Result<AgentContextIndex, String> {
    let existing = AgentContextIndex::load(index_path)?;
    if existing.manifest().file_checksums.is_empty() {
        return Ok(existing);
    }
    match AgentContextIndex::build_incremental(project_path, &existing) {
        Ok(mut updated) => {
            // Backfill deferred (empty) source for reused entries before save()
            // rewrites the DB, or every reused row would persist with source=''.
            updated.load_all_source();
            let _ = updated.save(index_path);
            Ok(updated)
        }
        Err(_) => Ok(existing),
    }
}

fn build_and_save_index(
    project_path: &std::path::Path,
    index_path: &std::path::Path,
) -> Result<AgentContextIndex, String> {
    let idx = AgentContextIndex::build(project_path)?;
    // #1070: `.pmat/` gets its ignore rule as it is created, so building
    // an index does not leave `?? .pmat/` in the indexed repo.
    crate::utils::pmat_cache_dir::ensure_parent_dir(index_path)
        .map_err(|e| format!("Failed to create .pmat directory: {}", e))?;
    idx.save(index_path)?;
    Ok(idx)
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

    /// Get or build the index, using incremental updates when possible.
    /// Returns a shared `Arc<AgentContextIndex>` without deep-cloning the index.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn get_index(&self) -> Result<Arc<AgentContextIndex>, String> {
        {
            let guard = self.index.read().await;
            if let Some(idx) = guard.as_ref() {
                return Ok(Arc::clone(idx));
            }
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

        let index = Arc::new(load_or_build_index_scoped(&self.project_path, true, true)?);
        {
            let mut guard = self.index.write().await;
            *guard = Some(Arc::clone(&index));
        }

        Ok(index)
    }

    /// Force rebuild the index and return a shared `Arc<AgentContextIndex>`.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn rebuild_index(&self) -> Result<Arc<AgentContextIndex>, String> {
        let key = canonical_root(&self.project_path);
        let lock = self.key_lock(&key).await;
        let _build_guard = lock.lock().await;

        let index_path = self.project_path.join(".pmat/context.idx");
        let index = Arc::new(build_and_save_index(&self.project_path, &index_path)?);

        {
            let mut guard = self.index.write().await;
            *guard = Some(Arc::clone(&index));
        }

        Ok(index)
    }

    async fn get_cached_workspace_if_fresh(&self, key: &PathBuf) -> Option<Arc<AgentContextIndex>> {
        let disk_mtime = index_disk_mtime(key);
        let guard = self.workspace_indexes.read().await;
        let entry = guard.get(key)?;
        // An entry cached without an on-disk marker (`None`) cannot be vouched for by
        // comparing markers: both sides read `None` forever. Those entries are
        // revalidated against the source tree in `refresh_unindexed_workspace`.
        if entry.index_mtime.is_none() || entry.index_mtime != disk_mtime {
            return None;
        }
        entry
            .last_used
            .store(self.next_access_seq(), Ordering::Relaxed);
        Some(Arc::clone(&entry.index))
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
    /// Uses single-flight per-key locking, index-file mtime freshness checks (reloading when
    /// `.pmat/context.idx` or `.pmat/context.db` changes on disk), and a bounded LRU cache.
    /// Does not write `.pmat/` into unindexed subdirectories or merge external sibling repos.
    pub async fn get_index_for(
        &self,
        project_path: &std::path::Path,
    ) -> Result<Arc<AgentContextIndex>, String> {
        let key = canonical_root(project_path);
        if key == canonical_root(&self.project_path) {
            return self.get_index().await;
        }
        if let Some(cached) = self.get_cached_workspace_if_fresh(&key).await {
            return Ok(cached);
        }

        let lock = self.key_lock(&key).await;
        let _build_guard = lock.lock().await;

        if let Some(cached) = self.get_cached_workspace_if_fresh(&key).await {
            return Ok(cached);
        }

        if let Some(refreshed) = self.refresh_unindexed_workspace(&key).await? {
            return Ok(refreshed);
        }

        let index = Arc::new(load_or_build_index_scoped(&key, false, false)?);
        // Capture the index-file mtime AFTER loading: for a pre-indexed workspace
        // `load_with_incremental_update` re-saves `.pmat/context.idx`, so a marker
        // read before the load is already stale and every later lookup would miss.
        let post_load_mtime = index_disk_mtime(&key);
        self.insert_workspace_index(key, Arc::clone(&index), post_load_mtime)
            .await;
        Ok(index)
    }

    /// Revalidate a cached index of an UNINDEXED workspace (no `.pmat/` marker on
    /// disk, so the marker comparison cannot see source edits) against the source
    /// tree itself, using the stat-first incremental walk (no clone when nothing
    /// changed). `Ok(None)` means "no usable cached entry; load from scratch".
    async fn refresh_unindexed_workspace(
        &self,
        key: &PathBuf,
    ) -> Result<Option<Arc<AgentContextIndex>>, String> {
        if index_disk_mtime(key).is_some() {
            return Ok(None);
        }
        let cached = {
            let guard = self.workspace_indexes.read().await;
            match guard.get(key) {
                Some(entry) if entry.index_mtime.is_none() => Arc::clone(&entry.index),
                _ => return Ok(None),
            }
        };
        match AgentContextIndex::build_incremental_if_changed(key, &cached)? {
            None => {
                if let Some(entry) = self.workspace_indexes.read().await.get(key) {
                    entry
                        .last_used
                        .store(self.next_access_seq(), Ordering::Relaxed);
                }
                Ok(Some(cached))
            }
            Some(updated) => {
                let updated = Arc::new(updated);
                self.insert_workspace_index(key.clone(), Arc::clone(&updated), None)
                    .await;
                Ok(Some(updated))
            }
        }
    }

    /// Force rebuild the index for a workspace root and replace any cached entry.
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
        let index = Arc::new(build_and_save_index(&key, &index_path)?);
        let post_save_mtime = index_disk_mtime(&key);
        self.insert_workspace_index(key, Arc::clone(&index), post_save_mtime)
            .await;
        Ok(index)
    }

    #[cfg(test)]
    pub(crate) async fn workspace_cache_len(&self) -> usize {
        self.workspace_indexes.read().await.len()
    }
}
