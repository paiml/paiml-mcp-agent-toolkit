// Property-based tests for CacheConfig: TTL conversions, memory calculation, serialization, clone, relationships

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod property_tests {
    use super::*;
    use proptest::prelude::*;

    // =========================================================================
    // Property-Based Tests for TTL Conversions
    // =========================================================================

    // =========================================================================
    // Property-Based Tests for Memory Calculation
    // =========================================================================

    proptest! {
        #[test]
        fn memory_bytes_calculation_correct(mb in 0usize..65536) {
            let config = CacheConfig {
                max_memory_mb: mb,
                ..Default::default()
            };

            let expected = mb.saturating_mul(1024).saturating_mul(1024);
            prop_assert_eq!(config.max_memory_bytes(), expected);
        }

        #[test]
        fn memory_bytes_never_overflows_for_reasonable_values(mb in 0usize..1048576) {
            let config = CacheConfig {
                max_memory_mb: mb,
                ..Default::default()
            };

            // Should not panic
            let _ = config.max_memory_bytes();
        }
    }

    // =========================================================================
    // Property-Based Tests for Serialization
    // =========================================================================

    proptest! {
        #[test]
        fn serialization_preserves_memory(mb in 0usize..65536) {
            let config = CacheConfig {
                max_memory_mb: mb,
                ..Default::default()
            };

            let json = serde_json::to_string(&config).unwrap();
            let restored: CacheConfig = serde_json::from_str(&json).unwrap();

            prop_assert_eq!(restored.max_memory_mb, mb);
        }

        #[test]
        fn serialization_preserves_ttls(
            ast in 0u64..1_000_000,
            template in 0u64..1_000_000,
            dag in 0u64..1_000_000
        ) {
            let config = CacheConfig {
                ast_ttl_secs: ast,
                template_ttl_secs: template,
                dag_ttl_secs: dag,
                ..Default::default()
            };

            let json = serde_json::to_string(&config).unwrap();
            let restored: CacheConfig = serde_json::from_str(&json).unwrap();

            prop_assert_eq!(restored.ast_ttl_secs, ast);
            prop_assert_eq!(restored.template_ttl_secs, template);
            prop_assert_eq!(restored.dag_ttl_secs, dag);
        }

        #[test]
        fn serialization_preserves_booleans(
            enable_watch in proptest::bool::ANY,
            warmup_on_startup in proptest::bool::ANY,
            git_cache_by_branch in proptest::bool::ANY,
            cache_compression in proptest::bool::ANY
        ) {
            let config = CacheConfig {
                enable_watch,
                warmup_on_startup,
                git_cache_by_branch,
                cache_compression,
                ..Default::default()
            };

            let json = serde_json::to_string(&config).unwrap();
            let restored: CacheConfig = serde_json::from_str(&json).unwrap();

            prop_assert_eq!(restored.enable_watch, enable_watch);
            prop_assert_eq!(restored.warmup_on_startup, warmup_on_startup);
            prop_assert_eq!(restored.git_cache_by_branch, git_cache_by_branch);
            prop_assert_eq!(restored.cache_compression, cache_compression);
        }
    }

    // =========================================================================
    // Property-Based Tests for Clone
    // =========================================================================

    proptest! {
        #[test]
        fn clone_produces_equal_config(
            mb in 0usize..65536,
            enable_watch in proptest::bool::ANY,
            threads in 1usize..128
        ) {
            let config = CacheConfig {
                max_memory_mb: mb,
                enable_watch,
                parallel_warmup_threads: threads,
                ..Default::default()
            };

            let cloned = config.clone();

            prop_assert_eq!(cloned.max_memory_mb, config.max_memory_mb);
            prop_assert_eq!(cloned.enable_watch, config.enable_watch);
            prop_assert_eq!(cloned.parallel_warmup_threads, config.parallel_warmup_threads);
        }
    }

    // =========================================================================
    // Property-Based Tests for Configuration Relationships
    // =========================================================================

    proptest! {

        #[test]
        fn warmup_patterns_preserved(count in 0usize..10) {
            let patterns: Vec<String> = (0..count)
                .map(|i| format!("pattern_{}", i))
                .collect();
            let config = CacheConfig {
                warmup_patterns: patterns.clone(),
                ..Default::default()
            };

            let json = serde_json::to_string(&config).unwrap();
            let restored: CacheConfig = serde_json::from_str(&json).unwrap();

            prop_assert_eq!(restored.warmup_patterns.len(), count);
            for (i, pattern) in restored.warmup_patterns.iter().enumerate() {
                prop_assert_eq!(pattern, &format!("pattern_{}", i));
            }
        }
    }
}
