// Tests for proof_annotator
// Included from proof_annotator.rs - do NOT add `use` imports or `#!` attributes here.

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use tempfile::TempDir;

    #[test]
    fn test_proof_cache_new_is_empty() {
        let cache = ProofCache::new();
        assert_eq!(cache.size(), 0);
        assert!(cache.file_times.is_empty());
    }

    #[test]
    fn test_proof_cache_get_missing() {
        let cache = ProofCache::new();
        assert!(cache.get("nonexistent").is_none());
    }

    #[test]
    fn test_proof_cache_is_file_cached_nonexistent() {
        let cache = ProofCache::new();
        assert!(!cache.is_file_cached(Path::new("/nonexistent/file.rs")));
    }

    #[test]
    fn test_proof_cache_is_file_cached_real_file() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("test.rs");
        std::fs::write(&file_path, "fn main() {}").unwrap();

        let mut cache = ProofCache::new();
        // Not cached initially
        assert!(!cache.is_file_cached(&file_path));

        // Update file time
        cache.update_file_time(file_path.clone());

        // Now it should be cached
        assert!(cache.is_file_cached(&file_path));
    }

    #[test]
    fn test_proof_cache_update_file_time_nonexistent() {
        let mut cache = ProofCache::new();
        // Should not panic on nonexistent file
        cache.update_file_time(PathBuf::from("/nonexistent/file.rs"));
        assert!(cache.file_times.is_empty());
    }

    #[test]
    fn test_collection_metrics_default() {
        let metrics = CollectionMetrics::default();
        assert_eq!(metrics.files_processed, 0);
        assert_eq!(metrics.annotations_found, 0);
        assert_eq!(metrics.cache_hits, 0);
        assert_eq!(metrics.duration_ms, 0);
    }

    #[test]
    fn test_proof_annotator_new() {
        let symbol_table = Arc::new(SymbolTable::new());
        let annotator = ProofAnnotator::new(symbol_table);
        assert_eq!(annotator.sources.len(), 0);
        assert_eq!(annotator.cache_stats().size, 0);
    }

    #[test]
    fn test_proof_annotator_cache_stats() {
        let symbol_table = Arc::new(SymbolTable::new());
        let annotator = ProofAnnotator::new(symbol_table);
        let stats = annotator.cache_stats();
        assert_eq!(stats.size, 0);
        assert_eq!(stats.files_tracked, 0);
    }

    #[test]
    fn test_proof_annotator_debug() {
        let symbol_table = Arc::new(SymbolTable::new());
        let annotator = ProofAnnotator::new(symbol_table);
        let debug_str = format!("{:?}", annotator);
        assert!(debug_str.contains("ProofAnnotator"));
        assert!(debug_str.contains("sources_count"));
    }

    #[test]
    fn test_cache_stats_debug() {
        let stats = CacheStats {
            size: 10,
            files_tracked: 5,
        };
        let debug_str = format!("{:?}", stats);
        assert!(debug_str.contains("CacheStats"));
        assert!(debug_str.contains("10"));
        assert!(debug_str.contains("5"));
    }

    #[test]
    fn test_proof_collection_result_debug() {
        let result = ProofCollectionResult {
            annotations: vec![],
            errors: vec![],
            metrics: CollectionMetrics::default(),
        };
        let debug_str = format!("{:?}", result);
        assert!(debug_str.contains("ProofCollectionResult"));
    }

    #[test]
    fn test_proof_collection_error_io() {
        let io_err = std::io::Error::new(std::io::ErrorKind::NotFound, "file not found");
        let err: ProofCollectionError = io_err.into();
        assert!(err.to_string().contains("IO error"));
    }

    #[test]
    fn test_proof_collection_error_parse() {
        let err = ProofCollectionError::Parse {
            path: PathBuf::from("test.rs"),
            message: "syntax error".to_string(),
        };
        assert!(err.to_string().contains("Parse error"));
        assert!(err.to_string().contains("test.rs"));
    }

    #[test]
    fn test_proof_collection_error_invalid_metadata() {
        let err = ProofCollectionError::InvalidMetadata("bad data".to_string());
        assert!(err.to_string().contains("Invalid metadata"));
    }

    #[test]
    fn test_proof_collection_error_proof_source() {
        let err = ProofCollectionError::ProofSource("source failed".to_string());
        assert!(err.to_string().contains("Proof source error"));
    }

    #[tokio::test]
    async fn test_proof_annotator_no_sources() {
        let symbol_table = Arc::new(SymbolTable::new());
        let annotator = ProofAnnotator::new(symbol_table);

        let proof_map = annotator.collect_proofs(Path::new(".")).await;
        assert!(proof_map.is_empty());
    }

}

