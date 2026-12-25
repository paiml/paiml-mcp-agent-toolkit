    struct MockRanker;

    impl FileRanker for MockRanker {
        type Metric = f64;


        fn format_ranking_entry(&self, file: &str, metric: &Self::Metric, rank: usize) -> String {
            format!("| {rank:>4} | {file} | {metric:.1} |")
        }

        fn ranking_type(&self) -> &'static str {
            "Mock"
        }
    }

    fn create_test_file_metrics() -> FileComplexityMetrics {
        FileComplexityMetrics {
            path: "test.rs".to_string(),
            total_complexity: ComplexityMetrics::new(23, 37, 4, 50),
            functions: vec![
                FunctionComplexity {
                    name: "test_func".to_string(),
                    line_start: 1,
                    line_end: 10,
                    metrics: ComplexityMetrics::new(5, 8, 2, 10),
                },
                FunctionComplexity {
                    name: "complex_func".to_string(),
                    line_start: 20,
                    line_end: 50,
                    metrics: ComplexityMetrics::new(15, 25, 4, 30),
                },
            ],
            classes: vec![ClassComplexity {
                name: "TestClass".to_string(),
                line_start: 60,
                line_end: 100,
                metrics: ComplexityMetrics::new(3, 4, 1, 10),
                methods: vec![FunctionComplexity {
                    name: "method".to_string(),
                    line_start: 65,
                    line_end: 75,
                    metrics: ComplexityMetrics::new(3, 4, 1, 10),
                }],
            }],
        }
    }




    #[test]
    fn test_composite_complexity_score_ordering() {
        let score1 = CompositeComplexityScore {
            total_score: 10.0,
            ..Default::default()
        };
        let score2 = CompositeComplexityScore {
            total_score: 5.0,
            ..Default::default()
        };

        assert!(score1 > score2);
    }

    #[test]
    fn test_composite_complexity_score_default() {
        let score = CompositeComplexityScore::default();
        assert_eq!(score.cyclomatic_max, 0);
        assert_eq!(score.cognitive_avg, 0.0);
        assert_eq!(score.halstead_effort, 0.0);
        assert_eq!(score.function_count, 0);
        assert_eq!(score.total_score, 0.0);
    }

    #[test]
    fn test_composite_complexity_score_equality() {
        let score1 = CompositeComplexityScore {
            total_score: 10.0,
            ..Default::default()
        };
        let score2 = CompositeComplexityScore {
            total_score: 10.0,
            ..Default::default()
        };
        let score3 = CompositeComplexityScore {
            total_score: 15.0,
            ..Default::default()
        };

        assert_eq!(score1, score2);
        assert_ne!(score1, score3);
    }






    #[test]
    fn test_complexity_ranker_default() {
        let ranker = ComplexityRanker::default();
        assert_eq!(ranker.cyclomatic_weight, 0.4);
        assert_eq!(ranker.cognitive_weight, 0.4);
        assert_eq!(ranker.function_count_weight, 0.2);
        assert_eq!(ranker.ranking_type(), "Complexity");
    }


    #[test]
    fn test_complexity_ranker_calculate_composite_score() {
        let ranker = ComplexityRanker::default();
        let metrics = create_test_file_metrics();
        let score = ranker.calculate_composite_score(&metrics);

        assert_eq!(score.function_count, 3); // 2 functions + 1 method
        assert_eq!(score.cyclomatic_max, 15); // max from complex_func
        assert!((score.cognitive_avg - 12.333333333333334).abs() < 0.001); // (8+25+4)/3
        assert!(score.total_score > 0.0);
    }

    #[test]
    fn test_complexity_ranker_calculate_composite_score_empty() {
        let ranker = ComplexityRanker::default();
        let metrics = FileComplexityMetrics {
            path: "empty.rs".to_string(),
            total_complexity: ComplexityMetrics::default(),
            functions: vec![],
            classes: vec![],
        };
        let score = ranker.calculate_composite_score(&metrics);

        assert_eq!(score, CompositeComplexityScore::default());
    }



