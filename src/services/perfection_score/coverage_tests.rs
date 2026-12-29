#![cfg_attr(coverage_nightly, coverage(off))]
/// EXTREME TDD coverage tests for perfection_score module
#[cfg(test)]
mod coverage_tests {
    #[allow(unused_imports)]
    use super::super::calculator::PerfectionScoreCalculator;
    use super::super::types::{
        CategoryScore, CategoryWeights, PerfectionScoreResult, MAX_PERFECTION_SCORE,
    };
    #[allow(unused_imports)]
    use proptest::prelude::*;

    // ============================================================================
    // CategoryWeights Tests
    // ============================================================================

    #[test]
    fn test_category_weights_default_values() {
        let weights = CategoryWeights::default();
        assert_eq!(weights.tdg, 40);
        assert_eq!(weights.repo_score, 30);
        assert_eq!(weights.rust_score, 30);
        assert_eq!(weights.popper_score, 25);
        assert_eq!(weights.test_coverage, 25);
        assert_eq!(weights.mutation, 20);
        assert_eq!(weights.documentation, 15);
        assert_eq!(weights.performance, 15);
    }

    #[test]
    fn test_category_weights_clone() {
        let weights = CategoryWeights::default();
        let cloned = weights;
        assert_eq!(weights.tdg, cloned.tdg);
        assert_eq!(weights.repo_score, cloned.repo_score);
    }

    #[test]
    fn test_category_weights_debug() {
        let weights = CategoryWeights::default();
        let debug_str = format!("{:?}", weights);
        assert!(debug_str.contains("CategoryWeights"));
        assert!(debug_str.contains("40"));
    }

    // ============================================================================
    // CategoryScore Tests
    // ============================================================================

    #[test]
    fn test_category_score_new_zero_score() {
        let score = CategoryScore::new("Test", 0.0, 40);
        assert_eq!(score.name, "Test");
        assert_eq!(score.raw_score, 0.0);
        assert_eq!(score.max_points, 40);
        assert_eq!(score.earned_points, 0.0);
        assert_eq!(score.grade, "F");
        assert!(score.details.is_none());
    }

    #[test]
    fn test_category_score_new_fifty_percent() {
        let score = CategoryScore::new("Test", 50.0, 40);
        assert_eq!(score.earned_points, 20.0);
        assert_eq!(score.grade, "F");
    }

    #[test]
    fn test_category_score_new_hundred_percent() {
        let score = CategoryScore::new("Test", 100.0, 40);
        assert_eq!(score.earned_points, 40.0);
        assert_eq!(score.grade, "A+");
    }

    #[test]
    fn test_category_score_with_details() {
        let score = CategoryScore::new("Test", 75.0, 30).with_details("Some details");
        assert_eq!(score.details, Some("Some details".to_string()));
    }

    fn check_category_score_grade(text: f64, expected_grade: &str, text_2: f64) {
        let score = CategoryScore::new("Test", text, 10);
        assert_eq!(score.grade, expected_grade);
        let score = CategoryScore::new("Test", text_2, 10);
        assert_eq!(score.grade, expected_grade);
    }

    #[test]
    fn test_category_score_grade_a_plus() {
        check_category_score_grade(97.0, "A+", 100.0);
    }

    #[test]
    fn test_category_score_grade_a() {
        check_category_score_grade(93.0, "A", 96.0);
    }

    #[test]
    fn test_category_score_grade_a_minus() {
        check_category_score_grade(90.0, "A-", 92.0);
    }

    #[test]
    fn test_category_score_grade_b_plus() {
        check_category_score_grade(87.0, "B+", 89.0);
    }

    #[test]
    fn test_category_score_grade_b() {
        check_category_score_grade(83.0, "B", 86.0);
    }

    #[test]
    fn test_category_score_grade_b_minus() {
        check_category_score_grade(80.0, "B-", 82.0);
    }

    #[test]
    fn test_category_score_grade_c_plus() {
        check_category_score_grade(77.0, "C+", 79.0);
    }

    #[test]
    fn test_category_score_grade_c() {
        check_category_score_grade(73.0, "C", 76.0);
    }

    #[test]
    fn test_category_score_grade_c_minus() {
        check_category_score_grade(70.0, "C-", 72.0);
    }

    #[test]
    fn test_category_score_grade_d_plus() {
        check_category_score_grade(67.0, "D+", 69.0);
    }

    #[test]
    fn test_category_score_grade_d() {
        check_category_score_grade(63.0, "D", 66.0);
    }

    #[test]
    fn test_category_score_grade_d_minus() {
        check_category_score_grade(60.0, "D-", 62.0);
    }

    #[test]
    fn test_category_score_grade_f() {
        check_category_score_grade(59.0, "F", 0.0);
    }

    #[test]
    fn test_category_score_serialization() {
        let score = CategoryScore::new("Test", 85.0, 25);
        let json = serde_json::to_string(&score).unwrap();
        assert!(json.contains("\"name\":\"Test\""));
        assert!(json.contains("\"raw_score\":85.0"));
        assert!(json.contains("\"max_points\":25"));
    }

    #[test]
    fn test_category_score_deserialization() {
        let json = r#"{"name":"Test","raw_score":85.0,"max_points":25,"earned_points":21.25,"grade":"B","details":null}"#;
        let score: CategoryScore = serde_json::from_str(json).unwrap();
        assert_eq!(score.name, "Test");
        assert_eq!(score.raw_score, 85.0);
        assert_eq!(score.max_points, 25);
    }

    // ============================================================================
    // PerfectionScoreResult Tests
    // ============================================================================

    #[test]
    fn test_perfection_score_result_empty_categories() {
        let result = PerfectionScoreResult::new(vec![]);
        assert_eq!(result.total_score, 0.0);
        assert_eq!(result.max_score, MAX_PERFECTION_SCORE);
        assert_eq!(result.grade, "F");
        assert_eq!(result.recommendations.len(), 1);
        assert!(result.recommendations[0].contains("All categories are healthy"));
    }

    #[test]
    fn test_perfection_score_result_perfect_score() {
        let categories = vec![
            CategoryScore::new("TDG", 100.0, 40),
            CategoryScore::new("Repo", 100.0, 30),
            CategoryScore::new("Rust", 100.0, 30),
            CategoryScore::new("Popper", 100.0, 25),
            CategoryScore::new("Coverage", 100.0, 25),
            CategoryScore::new("Mutation", 100.0, 20),
            CategoryScore::new("Docs", 100.0, 15),
            CategoryScore::new("Performance", 100.0, 15),
        ];
        let result = PerfectionScoreResult::new(categories);
        assert_eq!(result.total_score, 200.0);
        assert_eq!(result.grade, "A+");
    }

    #[test]
    fn test_perfection_score_result_with_target() {
        let categories = vec![CategoryScore::new("TDG", 80.0, 40)];
        let result = PerfectionScoreResult::new(categories).with_target(100);
        assert!(result.target_gap.is_some());
        assert_eq!(result.target_gap.unwrap(), 100.0 - 32.0);
    }

    fn check_perfection_score_result_recommendations(text: f64, part: &str) {
        let categories = vec![CategoryScore::new("TDG", text, 40)];
        let result = PerfectionScoreResult::new(categories);
        assert!(result.recommendations.iter().any(|r| r.contains(part)));
    }

    #[test]
    fn test_perfection_score_result_recommendations_critical() {
        // 50% - critical
        check_perfection_score_result_recommendations(50.0, "critical");
    }

    #[test]
    fn test_perfection_score_result_recommendations_needs_attention() {
        // 70% - needs attention
        check_perfection_score_result_recommendations(70.0, "needs attention");
    }

    #[test]
    fn test_perfection_score_result_recommendations_healthy() {
        // 90% - healthy
        check_perfection_score_result_recommendations(90.0, "healthy");
    }

    #[test]
    fn test_overall_grade_boundary_a_plus() {
        // 95%+ = A+: 190/200=95%, 200/200=100%
        assert_eq!(PerfectionScoreResult::calculate_overall_grade(190.0), "A+");
        assert_eq!(PerfectionScoreResult::calculate_overall_grade(200.0), "A+");
    }

    #[test]
    fn test_overall_grade_boundary_a() {
        // 90-94% = A: 180/200=90%, 188/200=94%
        assert_eq!(PerfectionScoreResult::calculate_overall_grade(180.0), "A");
        assert_eq!(PerfectionScoreResult::calculate_overall_grade(188.0), "A");
    }

    #[test]
    fn test_overall_grade_boundary_f() {
        // <50% = F: 0/200=0%, 98/200=49%
        assert_eq!(PerfectionScoreResult::calculate_overall_grade(0.0), "F");
        assert_eq!(PerfectionScoreResult::calculate_overall_grade(98.0), "F");
    }

    #[test]
    fn test_perfection_score_result_serialization() {
        let categories = vec![CategoryScore::new("TDG", 80.0, 40)];
        let result = PerfectionScoreResult::new(categories);
        let json = serde_json::to_string(&result).unwrap();
        assert!(json.contains("\"total_score\""));
        assert!(json.contains("\"max_score\""));
        assert!(json.contains("\"grade\""));
    }
}
