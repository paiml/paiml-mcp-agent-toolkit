impl TieredStore {
    /// Query TDG records by git commit SHA (Sprint 65 Phase 3)
    ///
    /// Searches both warm and cold storage for records matching the specified commit.
    /// Supports full SHA, short SHA (7 chars), or git tags.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn get_by_commit(&self, commit_ref: &str) -> Result<Vec<FullTdgRecord>> {
        let mut results = self.stored_records()?;
        results.retain(|record| {
            record.git_context.as_ref().is_some_and(|git| {
                git.commit_sha == commit_ref
                    || git.commit_sha_short == commit_ref
                    || git.tags.iter().any(|tag| tag == commit_ref)
            })
        });
        Ok(results)
    }

    /// The records of warm and then of cold storage. What does not parse is left out.
    fn stored_records(&self) -> Result<Vec<FullTdgRecord>> {
        let mut records = Vec::new();
        // NOTE: Using serde_json instead of bincode (see store() method)
        for item in self.warm_backend.iter()? {
            let decompressed = decompress_size_prepended(&item?.1)?;
            records.extend(serde_json::from_slice::<FullTdgRecord>(&decompressed));
        }
        for item in self.cold_backend.iter()? {
            records.extend(serde_json::from_slice::<FullTdgRecord>(&item?.1));
        }
        Ok(records)
    }

    /// Query TDG records in a git commit range (Sprint 65 Phase 3)
    ///
    /// Returns all records with git context, allowing the caller to filter by commit range.
    /// The actual git range resolution happens in the handler (using git2).
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn get_all_with_git_context(&self) -> Result<Vec<FullTdgRecord>> {
        let mut results = self.stored_records()?;
        results.retain(|record| record.git_context.is_some());

        // Newest commit first.
        let time = |record: &FullTdgRecord| {
            let git = record.git_context.as_ref();
            git.map_or(0, |git| git.commit_timestamp.as_second())
        };
        results.sort_by_key(|record| std::cmp::Reverse(time(record)));

        Ok(results)
    }

}

/// Factory for creating tiered storage instances
pub struct TieredStorageFactory;

impl TieredStorageFactory {
    /// Create storage instance with default configuration
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn create_default() -> Result<TieredStore> {
        let home_dir = crate::utils::pmat_cache_dir::home_dir().ok_or_else(|| anyhow!("Could not find home directory"))?;
        TieredStore::new(home_dir)
    }

    /// Create storage instance at specific path
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn create_at_path(path: impl AsRef<Path>) -> Result<TieredStore> {
        TieredStore::new(path)
    }

}


#[cfg(test)]
impl TieredStorageFactory {
    /// Create in-memory storage for testing
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn create_in_memory() -> TieredStore {
        TieredStore::in_memory()
    }
}

