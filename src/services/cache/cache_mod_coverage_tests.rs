// Included from mod.rs — do NOT add `use` imports or `#!` inner attributes

#[cfg(test)]
mod coverage_tests {
    use super::*;
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    // =========================================================================
    // Module Re-export Tests
    // =========================================================================

    #[test]
    fn test_cache_config_reexport() {
        // Verify CacheConfig is re-exported and usable
        let config = CacheConfig::default();
        assert_eq!(config.max_memory_mb, 100);
    }

    #[test]
    fn test_cache_entry_reexport() {
        // Verify CacheEntry is re-exported
        let entry = CacheEntry::new("test_value".to_string(), 100);
        assert_eq!(entry.size_bytes, 100);
        assert_eq!(*entry.value, "test_value");
    }

    #[test]
    fn test_cache_stats_reexport() {
        // Verify CacheStats is re-exported
        let stats = CacheStats::new();
        assert_eq!(stats.hits.load(Ordering::Relaxed), 0);
        assert_eq!(stats.misses.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn test_cache_strategy_reexport() {
        // Verify CacheStrategy types are re-exported
        let ast_strategy = AstCacheStrategy;
        assert_eq!(ast_strategy.ttl(), Some(Duration::from_secs(300)));

        let template_strategy = TemplateCacheStrategy;
        assert_eq!(template_strategy.ttl(), Some(Duration::from_secs(600)));

        let dag_strategy = DagCacheStrategy;
        assert_eq!(dag_strategy.ttl(), Some(Duration::from_secs(180)));

        let churn_strategy = ChurnCacheStrategy;
        assert_eq!(churn_strategy.ttl(), Some(Duration::from_secs(1800)));

        let git_stats_strategy = GitStatsCacheStrategy;
        assert_eq!(git_stats_strategy.ttl(), Some(Duration::from_secs(900)));
    }

    #[test]
    fn test_git_stats_struct_creation() {
        let stats = GitStats {
            total_commits: 42,
            authors: vec!["alice".to_string(), "bob".to_string()],
            branch: "main".to_string(),
            head_commit: "abc123def456".to_string(),
        };

        assert_eq!(stats.total_commits, 42);
        assert_eq!(stats.authors.len(), 2);
        assert_eq!(stats.branch, "main");
        assert_eq!(stats.head_commit, "abc123def456");
    }

    // =========================================================================
    // Advanced Strategies Re-export Tests
    // =========================================================================

    // =========================================================================
    // Orchestrator Re-export Tests
    // =========================================================================

    #[test]
    fn test_orchestrator_config_reexport() {
        let config = OrchestratorConfig::default();
        // Just verify it can be created and has expected field
        assert!(
            config.evaluation_interval.as_secs() > 0 || config.evaluation_interval.as_millis() > 0
        );
    }

    #[test]
    fn test_workload_profile_reexport() {
        // WorkloadProfile is a struct with numeric fields
        let profile = WorkloadProfile {
            request_rate: 100.0,
            working_set_size: 1024,
            temporal_locality: 0.8,
            spatial_locality: 0.6,
            read_write_ratio: 0.9,
            target_hit_rate: 0.95,
            latency_sensitivity: 0.7,
        };

        assert_eq!(profile.request_rate, 100.0);
        assert_eq!(profile.working_set_size, 1024);
        assert_eq!(profile.read_write_ratio, 0.9);
    }

    // =========================================================================
    // Diagnostics Re-export Tests
    // =========================================================================

    #[test]
    fn test_cache_diagnostics_reexport() {
        // Create CacheDiagnostics with required fields
        let effectiveness = CacheEffectiveness {
            overall_hit_rate: 0.85,
            memory_efficiency: 0.9,
            time_saved_ms: 1000,
            most_valuable_caches: vec![("ast".to_string(), 0.95)],
        };
        let diagnostics = CacheDiagnostics {
            session_id: uuid::Uuid::new_v4(),
            uptime: Duration::from_secs(3600),
            memory_usage_mb: 256.0,
            memory_pressure: 0.3,
            cache_stats: vec![],
            hot_paths: vec![],
            effectiveness,
        };
        // Just verify it exists and can be created
        let _ = format!("{:?}", diagnostics);
    }

    #[test]
    fn test_cache_effectiveness_reexport() {
        let effectiveness = CacheEffectiveness {
            overall_hit_rate: 0.85,
            memory_efficiency: 0.9,
            time_saved_ms: 1000,
            most_valuable_caches: vec![],
        };
        // Verify it exists
        let _ = format!("{:?}", effectiveness);
        assert_eq!(effectiveness.overall_hit_rate, 0.85);
    }

    // =========================================================================
    // Content Cache Re-export Tests
    // =========================================================================

    #[test]
    fn test_content_cache_reexport() {
        // Verify ContentCache type is re-exported
        let _cache_type: std::any::TypeId =
            std::any::TypeId::of::<ContentCache<AstCacheStrategy>>();
    }

    // =========================================================================
    // Session Cache Manager Re-export Tests
    // =========================================================================

    #[test]
    fn test_session_cache_manager_reexport() {
        // Verify SessionCacheManager type is re-exported
        let _type_id = std::any::TypeId::of::<SessionCacheManager>();
    }

    // =========================================================================
    // Persistent Cache Manager Re-export Tests
    // =========================================================================

    // =========================================================================
    // Cache Entry Comprehensive Tests
    // =========================================================================

    #[test]
    fn test_cache_entry_access_increments_count() {
        let entry = CacheEntry::new("value".to_string(), 50);

        assert_eq!(entry.access_count.load(Ordering::Relaxed), 0);

        entry.access();
        assert_eq!(entry.access_count.load(Ordering::Relaxed), 1);

        entry.access();
        entry.access();
        assert_eq!(entry.access_count.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn test_cache_entry_age() {
        let entry = CacheEntry::new("value".to_string(), 50);

        let age = entry.age();
        // Age should be very small right after creation
        assert!(age < Duration::from_secs(1));
    }

    #[test]
    fn test_cache_entry_clone() {
        let entry = CacheEntry::new("value".to_string(), 50);
        entry.access();
        entry.access();

        let cloned = entry.clone();

        assert_eq!(*cloned.value, "value");
        assert_eq!(cloned.size_bytes, 50);
        // Access count is shared via Arc
        assert_eq!(cloned.access_count.load(Ordering::Relaxed), 2);
    }

    // =========================================================================
    // Cache Stats Comprehensive Tests
    // =========================================================================

    #[test]
    fn test_cache_stats_default() {
        let stats = CacheStats::default();
        assert_eq!(stats.hits.load(Ordering::Relaxed), 0);
        assert_eq!(stats.misses.load(Ordering::Relaxed), 0);
        assert_eq!(stats.evictions.load(Ordering::Relaxed), 0);
        assert_eq!(stats.total_bytes.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn test_cache_stats_hit_rate_empty() {
        let stats = CacheStats::new();
        // No hits or misses
        assert_eq!(stats.hit_rate(), 0.0);
    }

    #[test]
    fn test_cache_stats_hit_rate_all_hits() {
        let stats = CacheStats::new();
        stats.record_hit();
        stats.record_hit();
        stats.record_hit();

        assert_eq!(stats.hit_rate(), 1.0);
    }

    #[test]
    fn test_cache_stats_hit_rate_all_misses() {
        let stats = CacheStats::new();
        stats.record_miss();
        stats.record_miss();

        assert_eq!(stats.hit_rate(), 0.0);
    }

    #[test]
    fn test_cache_stats_hit_rate_mixed() {
        let stats = CacheStats::new();
        stats.record_hit();
        stats.record_hit();
        stats.record_miss();
        stats.record_miss();

        // 2 hits out of 4 total = 0.5
        assert!((stats.hit_rate() - 0.5).abs() < f64::EPSILON);

        #[test]
        fn test_cache_stats_total_requests() {
            let stats = CacheStats::new();
            assert_eq!(stats.total_requests(), 0);

            stats.record_hit();
            assert_eq!(stats.total_requests(), 1);

            stats.record_miss();
            assert_eq!(stats.total_requests(), 2);

            stats.record_hit();
            stats.record_miss();
            assert_eq!(stats.total_requests(), 4);
        }
    }

    #[test]
    fn test_cache_stats_memory_usage() {
        let stats = CacheStats::new();
        assert_eq!(stats.memory_usage(), 0);

        stats.add_bytes(100);
        assert_eq!(stats.memory_usage(), 100);

        stats.add_bytes(200);
        assert_eq!(stats.memory_usage(), 300);

        stats.remove_bytes(50);
        assert_eq!(stats.memory_usage(), 250);
    }

    #[test]
    fn test_cache_stats_eviction_tracking() {
        let stats = CacheStats::new();
        assert_eq!(stats.evictions.load(Ordering::Relaxed), 0);

        stats.record_eviction();
        assert_eq!(stats.evictions.load(Ordering::Relaxed), 1);

        stats.record_eviction();
        stats.record_eviction();
        assert_eq!(stats.evictions.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn test_cache_stats_clone() {
        let stats = CacheStats::new();
        stats.record_hit();
        stats.add_bytes(100);

        let cloned = stats.clone();

        // Both share the same underlying atomics via Arc
        assert_eq!(cloned.hits.load(Ordering::Relaxed), 1);
        assert_eq!(cloned.total_bytes.load(Ordering::Relaxed), 100);

        // Modifying one affects the other
        stats.record_hit();
        assert_eq!(cloned.hits.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn test_cache_stats_debug() {
        let stats = CacheStats::new();
        let debug_str = format!("{:?}", stats);

        assert!(debug_str.contains("CacheStats"));
        assert!(debug_str.contains("hits"));
        assert!(debug_str.contains("misses"));
    }

    // =========================================================================
    // Strategy Max Size Tests
    // =========================================================================

    #[test]
    fn test_all_strategies_have_positive_max_size() {
        assert!(AstCacheStrategy.max_size() > 0);
        assert!(TemplateCacheStrategy.max_size() > 0);
        assert!(DagCacheStrategy.max_size() > 0);
        assert!(ChurnCacheStrategy.max_size() > 0);
        assert!(GitStatsCacheStrategy.max_size() > 0);
    }

    #[test]
    fn test_all_strategies_have_ttl() {
        assert!(AstCacheStrategy.ttl().is_some());
        assert!(TemplateCacheStrategy.ttl().is_some());
        assert!(DagCacheStrategy.ttl().is_some());
        assert!(ChurnCacheStrategy.ttl().is_some());
        assert!(GitStatsCacheStrategy.ttl().is_some());
    }

    // =========================================================================
    // AstCacheManager Trait Tests
    // =========================================================================
}
