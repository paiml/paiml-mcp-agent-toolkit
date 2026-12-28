#![cfg_attr(coverage_nightly, coverage(off))]
use crate::services::cache::base::CacheStats;
use serde::{Deserialize, Serialize};
use std::time::Duration;
use uuid::Uuid;

/// Cache diagnostics information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CacheDiagnostics {
    pub session_id: Uuid,
    pub uptime: Duration,
    pub memory_usage_mb: f64,
    pub memory_pressure: f32,
    pub cache_stats: Vec<(String, CacheStatsSnapshot)>,
    pub hot_paths: Vec<(String, u32)>,
    pub effectiveness: CacheEffectiveness,
}

/// Snapshot of cache statistics
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CacheStatsSnapshot {
    pub hits: u64,
    pub misses: u64,
    pub evictions: u64,
    pub total_bytes: usize,
    pub hit_rate: f64,
    pub entries: usize,
}

impl From<(&CacheStats, usize)> for CacheStatsSnapshot {
    fn from((stats, entries): (&CacheStats, usize)) -> Self {
        Self {
            hits: stats.hits.load(std::sync::atomic::Ordering::Relaxed),
            misses: stats.misses.load(std::sync::atomic::Ordering::Relaxed),
            evictions: stats.evictions.load(std::sync::atomic::Ordering::Relaxed),
            total_bytes: stats.total_bytes.load(std::sync::atomic::Ordering::Relaxed),
            hit_rate: stats.hit_rate(),
            entries,
        }
    }
}

/// Cache effectiveness metrics
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CacheEffectiveness {
    pub overall_hit_rate: f64,
    pub memory_efficiency: f64,
    pub time_saved_ms: u64,
    pub most_valuable_caches: Vec<(String, f64)>,
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cache_stats_snapshot() {
        let stats = CacheStats::new();
        stats.hits.store(100, std::sync::atomic::Ordering::Relaxed);
        stats.misses.store(50, std::sync::atomic::Ordering::Relaxed);
        stats
            .evictions
            .store(10, std::sync::atomic::Ordering::Relaxed);
        stats
            .total_bytes
            .store(1024, std::sync::atomic::Ordering::Relaxed);

        let snapshot = CacheStatsSnapshot::from((&stats, 150));
        assert_eq!(snapshot.hits, 100);
        assert_eq!(snapshot.misses, 50);
        assert_eq!(snapshot.evictions, 10);
        assert_eq!(snapshot.total_bytes, 1024);
        assert_eq!(snapshot.entries, 150);
    }

    #[test]
    fn test_cache_effectiveness() {
        let effectiveness = CacheEffectiveness {
            overall_hit_rate: 0.85,
            memory_efficiency: 0.75,
            time_saved_ms: 5000,
            most_valuable_caches: vec![
                ("ast_cache".to_string(), 0.9),
                ("content_cache".to_string(), 0.8),
            ],
        };

        assert_eq!(effectiveness.overall_hit_rate, 0.85);
        assert_eq!(effectiveness.memory_efficiency, 0.75);
        assert_eq!(effectiveness.time_saved_ms, 5000);
        assert_eq!(effectiveness.most_valuable_caches.len(), 2);
    }
}
