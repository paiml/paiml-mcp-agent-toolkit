    // Tests for generate_metric_recommendations()

    fn check_generate_metric_recommendations(metric: &str, parts: [&str; 2]) {
        let recs = CommandDispatcher::generate_metric_recommendations(metric);
        for part in parts {
            assert!(recs.iter().any(|r| r.contains(part)));
        }
    }

    #[test]
    fn test_generate_metric_recommendations_lint() {
        // Should include lint-specific recommendations
        check_generate_metric_recommendations("lint", ["unused dependencies", "incremental clippy"]);
    }

    #[test]
    fn test_generate_metric_recommendations_test_fast() {
        let recs = CommandDispatcher::generate_metric_recommendations("test-fast");
        // Should include test-specific recommendations
        assert!(recs.iter().any(|r| r.contains("#[ignore]")));
        assert!(recs.iter().any(|r| r.contains("proptest")));
        assert!(recs.iter().any(|r| r.contains("nextest")));
    }

    #[test]
    fn test_generate_metric_recommendations_coverage() {
        // Should include coverage-specific recommendations
        check_generate_metric_recommendations("coverage", ["Exclude slow tests", "llvm-cov"]);
    }

    #[test]
    fn test_generate_metric_recommendations_build_release() {
        let recs = CommandDispatcher::generate_metric_recommendations("build-release");
        // Should include build-specific recommendations
        assert!(recs.iter().any(|r| r.contains("sccache")));
        assert!(recs.iter().any(|r| r.contains("mold") || r.contains("lld")));
    }

    #[test]
    fn test_generate_metric_recommendations_unknown_metric() {
        let recs = CommandDispatcher::generate_metric_recommendations("unknown");
        // Should return empty recommendations for unknown metrics
        assert!(recs.is_empty());
    }
