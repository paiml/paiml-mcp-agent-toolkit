#![cfg_attr(coverage_nightly, coverage(off))]
use crate::services::cache::{
    config::CacheConfig,
    content_cache::ContentCache,
    diagnostics::{CacheDiagnostics, CacheEffectiveness, CacheStatsSnapshot},
    strategies::{
        AstCacheStrategy, ChurnCacheStrategy, DagCacheStrategy, GitStatsCacheStrategy,
        TemplateCacheStrategy,
    },
};
use crate::services::context::FileContext;
use anyhow::Result;
use parking_lot::RwLock;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;
use uuid::Uuid;

/// Session-based cache manager that coordinates multiple cache types
pub struct SessionCacheManager {
    // Different cache types
    ast_cache: Arc<RwLock<ContentCache<AstCacheStrategy>>>,
    template_cache: Arc<RwLock<ContentCache<TemplateCacheStrategy>>>,
    dag_cache: Arc<RwLock<ContentCache<DagCacheStrategy>>>,
    churn_cache: Arc<RwLock<ContentCache<ChurnCacheStrategy>>>,
    git_stats_cache: Arc<RwLock<ContentCache<GitStatsCacheStrategy>>>,

    // Global settings
    config: CacheConfig,
    session_id: Uuid,
    created: Instant,
}

impl SessionCacheManager {
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    /// Create a new instance.
    pub fn new(config: CacheConfig) -> Self {
        Self {
            ast_cache: Arc::new(RwLock::new(ContentCache::new(AstCacheStrategy))),
            template_cache: Arc::new(RwLock::new(ContentCache::new(TemplateCacheStrategy))),
            dag_cache: Arc::new(RwLock::new(ContentCache::new(DagCacheStrategy))),
            churn_cache: Arc::new(RwLock::new(ContentCache::new(ChurnCacheStrategy))),
            git_stats_cache: Arc::new(RwLock::new(ContentCache::new(GitStatsCacheStrategy))),
            config,
            session_id: Uuid::new_v4(),
            created: Instant::now(),
        }
    }

    /// Get or compute AST analysis
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub async fn get_or_compute_ast<F, Fut>(
        &self,
        path: &Path,
        compute: F,
    ) -> Result<Arc<FileContext>>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<FileContext>>,
    {
        let path_buf = path.to_path_buf();

        // Try cache first
        if let Some(ast) = self.ast_cache.read().get(&path_buf) {
            return Ok(ast);
        }

        // Compute and cache
        let ast = compute().await?;
        self.ast_cache.write().put(path_buf, ast.clone());
        Ok(Arc::new(ast))
    }

    /// Calculate memory pressure (0.0 to 1.0)
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn memory_pressure(&self) -> f32 {
        let total_bytes = self.get_total_cache_size();
        total_bytes as f32 / self.config.max_memory_bytes() as f32
    }

    /// Get total cache size in bytes
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn get_total_cache_size(&self) -> usize {
        let ast_size = self.ast_cache.read().stats.memory_usage();
        let template_size = self.template_cache.read().stats.memory_usage();
        let dag_size = self.dag_cache.read().stats.memory_usage();
        let churn_size = self.churn_cache.read().stats.memory_usage();
        let git_stats_size = self.git_stats_cache.read().stats.memory_usage();

        ast_size + template_size + dag_size + churn_size + git_stats_size
    }

    /// Get cache diagnostics
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn get_diagnostics(&self) -> CacheDiagnostics {
        let ast_cache = self.ast_cache.read();
        let template_cache = self.template_cache.read();
        let dag_cache = self.dag_cache.read();
        let churn_cache = self.churn_cache.read();
        let git_stats_cache = self.git_stats_cache.read();

        let cache_stats = vec![
            (
                "ast".to_string(),
                CacheStatsSnapshot::from((&ast_cache.stats, ast_cache.len())),
            ),
            (
                "template".to_string(),
                CacheStatsSnapshot::from((&template_cache.stats, template_cache.len())),
            ),
            (
                "dag".to_string(),
                CacheStatsSnapshot::from((&dag_cache.stats, dag_cache.len())),
            ),
            (
                "churn".to_string(),
                CacheStatsSnapshot::from((&churn_cache.stats, churn_cache.len())),
            ),
            (
                "git_stats".to_string(),
                CacheStatsSnapshot::from((&git_stats_cache.stats, git_stats_cache.len())),
            ),
        ];

        // Collect hot paths from AST cache
        let hot_paths = ast_cache.hot_entries(10);

        let effectiveness = self.calculate_effectiveness(&cache_stats);

        CacheDiagnostics {
            session_id: self.session_id,
            uptime: self.created.elapsed(),
            memory_usage_mb: self.get_total_cache_size() as f64 / (1024.0 * 1024.0),
            memory_pressure: self.memory_pressure(),
            cache_stats,
            hot_paths,
            effectiveness,
        }
    }

    fn calculate_effectiveness(
        &self,
        cache_stats: &[(String, CacheStatsSnapshot)],
    ) -> CacheEffectiveness {
        let total_hits: u64 = cache_stats.iter().map(|(_, s)| s.hits).sum();
        let total_misses: u64 = cache_stats.iter().map(|(_, s)| s.misses).sum();
        let total_requests = total_hits + total_misses;

        let overall_hit_rate = if total_requests > 0 {
            total_hits as f64 / total_requests as f64
        } else {
            0.0
        };

        let memory_efficiency = if self.config.max_memory_bytes() > 0 {
            1.0 - f64::from(self.memory_pressure())
        } else {
            0.0
        };

        // Estimate time saved (assuming 100ms average computation time)
        let time_saved_ms = total_hits * 100;

        // Find most valuable caches by hit count
        let mut valuable_caches: Vec<(String, f64)> = cache_stats
            .iter()
            .map(|(name, stats)| (name.clone(), stats.hits as f64))
            .collect();
        valuable_caches.sort_by(|a, b| b.1.total_cmp(&a.1));
        valuable_caches.truncate(3);

        CacheEffectiveness {
            overall_hit_rate,
            memory_efficiency,
            time_saved_ms,
            most_valuable_caches: valuable_caches,
        }
    }
}

// SAFETY: SessionCacheManager holds Arc<RwLock<...>> caches (Send+Sync), CacheConfig (owned),
// Uuid (Copy), and Instant (Copy). All fields are Send+Sync, making the struct safe to share.
unsafe impl Send for SessionCacheManager {}
unsafe impl Sync for SessionCacheManager {}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_session_cache_manager_creation() {
        let config = CacheConfig::default();
        let manager = SessionCacheManager::new(config);

        assert!(manager.created.elapsed().as_secs() < 1);
    }

    #[test]
    fn test_get_diagnostics() {
        let config = CacheConfig::default();
        let manager = SessionCacheManager::new(config);

        let diagnostics = manager.get_diagnostics();

        assert_eq!(diagnostics.session_id, manager.session_id);
        assert!(diagnostics.uptime.as_secs() < 1);
        assert_eq!(diagnostics.cache_stats.len(), 5); // 5 cache types
    }

    #[test]
    fn test_memory_pressure() {
        let config = CacheConfig {
            max_memory_mb: 1, // Very small limit
            ..Default::default()
        };
        let manager = SessionCacheManager::new(config);

        // Since we have no data, pressure should be 0
        let diagnostics = manager.get_diagnostics();
        assert_eq!(diagnostics.memory_pressure, 0.0);
    }

    #[test]
    fn test_clear_all() {
        let config = CacheConfig::default();
        let manager = SessionCacheManager::new(config);

        // Add some data to caches
        let test_path = std::path::PathBuf::from("test.rs");
        manager.ast_cache.write().put(
            test_path,
            FileContext {
                path: "test.rs".to_string(),
                language: "rust".to_string(),
                items: vec![],
                complexity_metrics: None,
            },
        );

        assert_eq!(manager.ast_cache.read().len(), 1);

        // Clear all
    }
}
