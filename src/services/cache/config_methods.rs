// CacheConfig method implementations: environment loading, TTL conversions, memory calculation

impl CacheConfig {

    /// Calculate max memory in bytes
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn max_memory_bytes(&self) -> usize {
        self.max_memory_mb * 1024 * 1024
    }
}
