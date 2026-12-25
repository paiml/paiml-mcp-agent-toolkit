#![cfg_attr(coverage_nightly, coverage(off))]
pub mod base;
#[cfg(test)]
pub mod cache_property_tests;
#[cfg(test)]
pub mod cache_property_tests_fast;
pub mod config;
pub mod content_cache;
pub mod diagnostics;
pub mod manager;
pub mod orchestrator;
pub mod strategies;

pub use base::{CacheEntry, CacheStats, CacheStrategy};
pub use config::CacheConfig;
pub use content_cache::ContentCache;
pub use diagnostics::{CacheDiagnostics, CacheEffectiveness};
pub use manager::SessionCacheManager;
pub use orchestrator::{
    CacheOrchestrator, OrchestratorConfig, OrchestratorStats, PerformanceMetrics, WorkloadProfile,
};
pub use strategies::{
    AstCacheStrategy, ChurnCacheStrategy, DagCacheStrategy, GitStats, GitStatsCacheStrategy,
    TemplateCacheStrategy,
};

include!("cache_mod_coverage_tests.rs");
include!("cache_mod_property_tests.rs");
