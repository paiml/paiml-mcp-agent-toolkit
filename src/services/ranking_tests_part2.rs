







    #[test]
    fn test_complexity_ranker_format_ranking_entry() {
        let ranker = ComplexityRanker::default();
        let metric = CompositeComplexityScore {
            total_score: 42.5,
            function_count: 10,
            cyclomatic_max: 15,
            cognitive_avg: 8.7,
            halstead_effort: 123.4,
        };
        let output = ranker.format_ranking_entry("test.rs", &metric, 1);
        assert!(output.contains("1"));
        assert!(output.contains("test.rs"));
        assert!(output.contains("42.5"));
        assert!(output.contains("10"));
        assert!(output.contains("15"));
        assert!(output.contains("8.7"));
        assert!(output.contains("123.4"));
    }

    #[test]
    fn test_rank_files_by_complexity() {
        let metrics = vec![
            FileComplexityMetrics {
                path: "simple.rs".to_string(),
                total_complexity: ComplexityMetrics::new(1, 1, 0, 5),
                functions: vec![FunctionComplexity {
                    name: "simple".to_string(),
                    line_start: 1,
                    line_end: 5,
                    metrics: ComplexityMetrics::new(1, 1, 0, 5),
                }],
                classes: vec![],
            },
            create_test_file_metrics(), // More complex file
        ];

        let ranker = ComplexityRanker::default();
        let rankings = rank_files_by_complexity(&metrics, 2, &ranker);

        assert_eq!(rankings.len(), 2);
        // More complex file should be ranked first
        assert_eq!(rankings[0].0, "test.rs");
        assert_eq!(rankings[1].0, "simple.rs");
        assert!(rankings[0].1.total_score > rankings[1].1.total_score);
    }

    #[test]
    fn test_rank_files_by_complexity_with_limit() {
        let metrics = vec![create_test_file_metrics()];
        let ranker = ComplexityRanker::default();
        let rankings = rank_files_by_complexity(&metrics, 0, &ranker);
        assert_eq!(rankings.len(), 1); // limit 0 means no truncation

        let rankings_limited = rank_files_by_complexity(&metrics, 1, &ranker);
        assert_eq!(rankings_limited.len(), 1);
    }

    #[test]
    fn test_rank_files_by_complexity_empty() {
        let metrics = vec![];
        let ranker = ComplexityRanker::default();
        let rankings = rank_files_by_complexity(&metrics, 5, &ranker);
        assert_eq!(rankings.len(), 0);
    }



    // Test custom ranker functionality
    struct TestRanker {
        score_multiplier: f64,
    }

    impl FileRanker for TestRanker {
        type Metric = f64;


        fn format_ranking_entry(&self, file: &str, metric: &Self::Metric, rank: usize) -> String {
            format!("{rank}. {file} ({metric})")
        }

        fn ranking_type(&self) -> &'static str {
            "Test"
        }
    }


