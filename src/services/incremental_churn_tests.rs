// Tests for incremental churn analysis
// Included from incremental_churn.rs - do NOT add `use` imports or `#!` attributes here.

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[tokio::test]
    async fn test_generate_summary() {
        let analyzer = IncrementalChurnAnalyzer::new(PathBuf::from("."));

        let mut metrics = vec![];

        // Add some test metrics
        for i in 0..5 {
            let mut m = FileChurnMetrics {
                path: PathBuf::from(format!("file{}.rs", i)),
                relative_path: format!("file{}.rs", i),
                commit_count: 10 - i * 2,
                unique_authors: vec![format!("Author{}", i)],
                additions: 100,
                deletions: 50,
                churn_score: (0.9 - (i as f64 * 0.2)) as f32,
                last_modified: Timestamp::now(),
                first_seen: Timestamp::now(),
            };
            m.calculate_churn_score(10, 150);
            metrics.push(m);
        }

        let summary = analyzer.generate_summary(&metrics);

        assert_eq!(summary.total_files_changed, 5);
        assert_eq!(summary.total_commits, 30); // 10 + 8 + 6 + 4 + 2
        assert_eq!(summary.author_contributions.len(), 5);
        assert!(summary.hotspot_files.len() <= 10);
        assert!(summary.stable_files.len() <= 10);
    }

    #[tokio::test]
    async fn test_analyze_incremental_empty() {
        let temp_dir = TempDir::new().unwrap();
        let analyzer = IncrementalChurnAnalyzer::new(temp_dir.path().to_path_buf());

        let result = analyzer.analyze_incremental(vec![], 30).await;

        // Should succeed with empty results
        assert!(result.is_ok());
        let analysis = result.unwrap();
        assert_eq!(analysis.files.len(), 0);
        assert_eq!(analysis.period_days, 30);
    }

    #[tokio::test]
    async fn test_batch_compute_churn_no_git() {
        let temp_dir = TempDir::new().unwrap();
        let analyzer = IncrementalChurnAnalyzer::new(temp_dir.path().to_path_buf());

        let files = vec![
            temp_dir.path().join("file1.rs"),
            temp_dir.path().join("file2.rs"),
        ];

        let result = analyzer.batch_compute_churn(&files, 30).await;

        // Should fail because there's no git repo
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_get_current_commit_hash_no_git() {
        let temp_dir = TempDir::new().unwrap();
        let analyzer = IncrementalChurnAnalyzer::new(temp_dir.path().to_path_buf());

        let result = analyzer.get_current_commit_hash().await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_get_file_last_commit_hash_no_git() {
        let temp_dir = TempDir::new().unwrap();
        let test_file = temp_dir.path().join("test.rs");
        fs::write(&test_file, "test content").unwrap();

        let analyzer = IncrementalChurnAnalyzer::new(temp_dir.path().to_path_buf());
        let result = analyzer.get_file_last_commit_hash(&test_file).await;

        // Should return empty string for non-git files
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), "");
    }

    #[tokio::test]
    async fn test_is_cache_valid() {
        let temp_dir = TempDir::new().unwrap();
        let analyzer = IncrementalChurnAnalyzer::new(temp_dir.path().to_path_buf());

        let entry = ChurnCacheEntry {
            metrics: FileChurnMetrics {
                path: temp_dir.path().join("test.rs"),
                relative_path: "test.rs".to_string(),
                commit_count: 5,
                unique_authors: vec!["Test Author".to_string()],
                additions: 100,
                deletions: 50,
                churn_score: 0.5,
                last_modified: Timestamp::now(),
                first_seen: Timestamp::now(),
            },
            last_modified: Timestamp::now(),
            git_commit_hash: "abc123".to_string(),
        };

        // In a non-git directory, cache should be invalid
        let result = analyzer.is_cache_valid(&entry, &entry.metrics.path).await;
        assert!(result.is_ok());
        assert!(!result.unwrap()); // Cache invalid because no git
    }

}

