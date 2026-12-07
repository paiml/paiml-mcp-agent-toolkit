// IndexManager implementation
// Split from agent_context_tools.rs for maintainability

/// Build or incrementally load an `AgentContextIndex` for a given project root.
fn load_or_build_index(project_path: &std::path::Path) -> Result<AgentContextIndex, String> {
    let index_path = project_path.join(".pmat/context.idx");
    let mut index = if index_path.exists() {
        load_with_incremental_update(project_path, &index_path)?
    } else {
        build_and_save_index(project_path, &index_path)?
    };

    // Auto-discover and merge sibling project indexes
    let siblings = AgentContextIndex::discover_sibling_indexes(project_path);
    if !siblings.is_empty() {
        index.merge_siblings(&siblings);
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

impl IndexManager {
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    /// Create a new instance.
    pub fn new(project_path: PathBuf) -> Self {
        Self {
            index: RwLock::new(None),
            project_path,
            workspace_indexes: RwLock::new(std::collections::HashMap::new()),
        }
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

        let index = Arc::new(load_or_build_index(&self.project_path)?);
        {
            let mut guard = self.index.write().await;
            *guard = Some(Arc::clone(&index));
        }

        Ok(index)
    }

    /// Force rebuild the index and return a shared `Arc<AgentContextIndex>`.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn rebuild_index(&self) -> Result<Arc<AgentContextIndex>, String> {
        let index_path = self.project_path.join(".pmat/context.idx");
        let index = Arc::new(build_and_save_index(&self.project_path, &index_path)?);

        {
            let mut guard = self.index.write().await;
            *guard = Some(Arc::clone(&index));
        }

        Ok(index)
    }

    /// Get or build the index for an arbitrary workspace root without restarting the server.
    pub async fn get_index_for(
        &self,
        project_path: &std::path::Path,
    ) -> Result<Arc<AgentContextIndex>, String> {
        let key = canonical_root(project_path);
        if key == canonical_root(&self.project_path) {
            return self.get_index().await;
        }
        {
            let guard = self.workspace_indexes.read().await;
            if let Some(idx) = guard.get(&key) {
                return Ok(Arc::clone(idx));
            }
        }
        let index = Arc::new(load_or_build_index(&key)?);
        {
            let mut guard = self.workspace_indexes.write().await;
            guard.insert(key, Arc::clone(&index));
        }
        Ok(index)
    }

    /// Force rebuild the index for an arbitrary workspace root.
    pub async fn rebuild_index_for(
        &self,
        project_path: &std::path::Path,
    ) -> Result<Arc<AgentContextIndex>, String> {
        let key = canonical_root(project_path);
        if key == canonical_root(&self.project_path) {
            return self.rebuild_index().await;
        }
        let index_path = key.join(".pmat/context.idx");
        let index = Arc::new(build_and_save_index(&key, &index_path)?);
        {
            let mut guard = self.workspace_indexes.write().await;
            guard.insert(key, Arc::clone(&index));
        }
        Ok(index)
    }
}
