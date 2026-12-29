// Tests for defect analyzers
// Extracted to separate file for file health compliance (CB-040)

#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::models::complexity_bound::{BigOClass, ComplexityBound, InputVariable};
#[allow(unused_imports)]
use crate::models::defect_report::{DefectCategory, Severity};
#[allow(unused_imports)]
use crate::models::tdg::{TDGComponents, TDGScore, TDGSeverity};
#[allow(unused_imports)]
use crate::services::satd_detector::DebtCategory;
#[allow(unused_imports)]
use proptest::prelude::*;
#[allow(unused_imports)]
use std::path::PathBuf;

/// Regression tests: report/TDG churn must be rooted at the analysed path,
/// never at the process CWD.
mod cwd_independence {
    use super::super::enclosing_repo_root;
    use std::path::Path;
    use std::process::Command;

    fn init_repo(dir: &Path) {
        let ok = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["init", "-q"])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        assert!(ok, "git init must succeed");
    }

    #[test]
    fn test_enclosing_repo_root_walks_up_from_a_subdirectory() {
        let temp = tempfile::tempdir().expect("tempdir");
        let root = temp.path().canonicalize().expect("canonicalize");
        init_repo(&root);
        let nested = root.join("src").join("deep");
        std::fs::create_dir_all(&nested).expect("mkdir");

        // Pre-fix the calculator used ".", i.e. the caller's CWD.
        assert_eq!(enclosing_repo_root(&nested), root);
        assert_eq!(enclosing_repo_root(&root), root);
    }

    #[test]
    fn test_enclosing_repo_root_falls_back_to_the_path_itself() {
        let temp = tempfile::tempdir().expect("tempdir");
        let plain = temp.path().join("no_repo_here");
        std::fs::create_dir_all(&plain).expect("mkdir");
        // No repository anywhere above a tempdir: the analysed path is used,
        // and crucially NOT the process CWD (which IS a repository).
        let resolved = enclosing_repo_root(&plain);
        assert!(
            resolved.starts_with(temp.path().canonicalize().expect("canonicalize")),
            "resolved to {resolved:?}, which is outside the analysed path"
        );
    }
}

mod tests {
    use super::*;
    use crate::models::complexity_bound::{BigOClass, ComplexityBound, InputVariable};
    use crate::models::defect_report::{DefectCategory, Severity};
    use crate::models::tdg::{TDGComponents, TDGScore, TDGSeverity};
    use crate::services::satd_detector::DebtCategory;
    use std::path::PathBuf;

    // ==================== ComplexityConfig Tests ====================

    #[test]
    fn test_complexity_config_default() {
        let config = ComplexityConfig::default();
        assert_eq!(config.max_tdg_score, 2.0);
        assert_eq!(config.high_threshold, 1.5);
    }

    #[test]
    fn test_complexity_config_custom() {
        let config = ComplexityConfig {
            max_tdg_score: 3.5,
            high_threshold: 2.0,
        };
        assert_eq!(config.max_tdg_score, 3.5);
        assert_eq!(config.high_threshold, 2.0);
    }

    #[test]
    fn test_complexity_config_clone() {
        let config = ComplexityConfig {
            max_tdg_score: 1.5,
            high_threshold: 1.0,
        };
        let cloned = config.clone();
        assert_eq!(cloned.max_tdg_score, config.max_tdg_score);
        assert_eq!(cloned.high_threshold, config.high_threshold);
    }

    // ==================== ComplexityDefectAnalyzer Tests ====================

    #[test]
    fn test_generate_fix_suggestion_high_complexity() {
        let analyzer = ComplexityDefectAnalyzer;
        let score = TDGScore {
            value: 3.0,
            components: TDGComponents {
                complexity: 0.9,
                churn: 0.3,
                coupling: 0.2,
                domain_risk: 0.1,
                duplication: 0.2,
                dead_code: 0.0,
            },
            severity: TDGSeverity::Critical,
            percentile: 95.0,
            confidence: 0.9,
        };
        let suggestion = analyzer.generate_fix_suggestion(&score);
        assert!(suggestion.contains("complexity"));
    }

    #[test]
    fn test_generate_fix_suggestion_high_coupling() {
        let analyzer = ComplexityDefectAnalyzer;
        let score = TDGScore {
            value: 2.5,
            components: TDGComponents {
                complexity: 0.3,
                churn: 0.3,
                coupling: 0.8,
                domain_risk: 0.1,
                duplication: 0.2,
                dead_code: 0.0,
            },
            severity: TDGSeverity::Warning,
            percentile: 80.0,
            confidence: 0.85,
        };
        let suggestion = analyzer.generate_fix_suggestion(&score);
        assert!(suggestion.contains("coupling"));
    }

    #[test]
    fn test_generate_fix_suggestion_high_duplication() {
        let analyzer = ComplexityDefectAnalyzer;
        let score = TDGScore {
            value: 2.0,
            components: TDGComponents {
                complexity: 0.3,
                churn: 0.3,
                coupling: 0.3,
                domain_risk: 0.1,
                duplication: 0.6,
                dead_code: 0.0,
            },
            severity: TDGSeverity::Warning,
            percentile: 70.0,
            confidence: 0.8,
        };
        let suggestion = analyzer.generate_fix_suggestion(&score);
        assert!(suggestion.contains("duplication"));
    }

    #[test]
    fn test_generate_fix_suggestion_default() {
        let analyzer = ComplexityDefectAnalyzer;
        let score = TDGScore {
            value: 1.5,
            components: TDGComponents {
                complexity: 0.4,
                churn: 0.3,
                coupling: 0.3,
                domain_risk: 0.1,
                duplication: 0.2,
                dead_code: 0.0,
            },
            severity: TDGSeverity::Normal,
            percentile: 50.0,
            confidence: 0.75,
        };
        let suggestion = analyzer.generate_fix_suggestion(&score);
        assert!(suggestion.contains("refactoring"));
    }

    #[test]
    fn test_generate_fix_suggestion_multiple_issues() {
        let analyzer = ComplexityDefectAnalyzer;
        let score = TDGScore {
            value: 4.0,
            components: TDGComponents {
                complexity: 0.8,
                churn: 0.3,
                coupling: 0.9,
                domain_risk: 0.1,
                duplication: 0.7,
                dead_code: 0.0,
            },
            severity: TDGSeverity::Critical,
            percentile: 99.0,
            confidence: 0.95,
        };
        let suggestion = analyzer.generate_fix_suggestion(&score);
        assert!(suggestion.contains("complexity"));
        assert!(suggestion.contains("coupling"));
        assert!(suggestion.contains("duplication"));
    }

    #[test]
    fn test_tdg_score_to_defect_critical_severity() {
        let analyzer = ComplexityDefectAnalyzer;
        let config = ComplexityConfig::default();
        let score = TDGScore {
            value: 3.5,
            components: TDGComponents {
                complexity: 0.8,
                churn: 0.5,
                coupling: 0.6,
                domain_risk: 0.2,
                duplication: 0.4,
                dead_code: 0.0,
            },
            severity: TDGSeverity::Critical,
            percentile: 98.0,
            confidence: 0.92,
        };

        let defect = analyzer.tdg_score_to_defect(
            PathBuf::from("src/complex.rs"),
            score.clone(),
            1,
            &config,
        );

        assert_eq!(defect.id, "CPLX-0001");
        assert_eq!(defect.severity, Severity::Critical);
        assert_eq!(defect.category, DefectCategory::Complexity);
        assert_eq!(defect.file_path, PathBuf::from("src/complex.rs"));
        assert_eq!(defect.line_start, 1);
        assert!(defect.message.contains("TDG score"));
        assert_eq!(defect.rule_id, "tdg-complexity");
        assert!(defect.fix_suggestion.is_some());
        assert!(defect.metrics.contains_key("tdg_score"));
        assert!(defect.metrics.contains_key("complexity_factor"));
    }

    #[test]
    fn test_tdg_score_to_defect_warning_severity() {
        let analyzer = ComplexityDefectAnalyzer;
        let config = ComplexityConfig::default();
        let score = TDGScore {
            value: 2.0,
            components: TDGComponents {
                complexity: 0.5,
                churn: 0.3,
                coupling: 0.4,
                domain_risk: 0.1,
                duplication: 0.3,
                dead_code: 0.0,
            },
            severity: TDGSeverity::Warning,
            percentile: 75.0,
            confidence: 0.85,
        };

        let defect =
            analyzer.tdg_score_to_defect(PathBuf::from("src/moderate.rs"), score, 2, &config);

        assert_eq!(defect.severity, Severity::High);
    }

    #[test]
    fn test_tdg_score_to_defect_normal_severity_above_high_threshold() {
        let analyzer = ComplexityDefectAnalyzer;
        let config = ComplexityConfig {
            max_tdg_score: 2.0,
            high_threshold: 1.0,
        };
        let score = TDGScore {
            value: 1.2,
            components: TDGComponents {
                complexity: 0.3,
                churn: 0.2,
                coupling: 0.2,
                domain_risk: 0.1,
                duplication: 0.2,
                dead_code: 0.0,
            },
            severity: TDGSeverity::Normal,
            percentile: 50.0,
            confidence: 0.7,
        };

        let defect =
            analyzer.tdg_score_to_defect(PathBuf::from("src/normal.rs"), score, 3, &config);

        assert_eq!(defect.severity, Severity::Medium);
    }

    #[test]
    fn test_tdg_score_to_defect_normal_severity_below_high_threshold() {
        let analyzer = ComplexityDefectAnalyzer;
        let config = ComplexityConfig {
            max_tdg_score: 2.0,
            high_threshold: 1.5,
        };
        let score = TDGScore {
            value: 1.0,
            components: TDGComponents {
                complexity: 0.2,
                churn: 0.2,
                coupling: 0.2,
                domain_risk: 0.1,
                duplication: 0.1,
                dead_code: 0.0,
            },
            severity: TDGSeverity::Normal,
            percentile: 30.0,
            confidence: 0.6,
        };

        let defect =
            analyzer.tdg_score_to_defect(PathBuf::from("src/simple.rs"), score, 4, &config);

        assert_eq!(defect.severity, Severity::Low);
    }

    // ==================== SATDConfig Tests ====================

    #[test]
    fn test_satd_config_default() {
        let config = SATDConfig::default();
        assert!(!config.include_test_files);
    }

    #[test]
    fn test_satd_config_with_test_files() {
        let config = SATDConfig {
            include_test_files: true,
        };
        assert!(config.include_test_files);
    }

    // ==================== SATDDefectAnalyzer Tests ====================

    #[test]
    fn test_get_debt_fix_suggestion_design() {
        let analyzer = SATDDefectAnalyzer::new();
        let suggestion = analyzer.get_debt_fix_suggestion(&DebtCategory::Design);
        assert!(suggestion.contains("design") || suggestion.contains("architecture"));
    }

    #[test]
    fn test_get_debt_fix_suggestion_defect() {
        let analyzer = SATDDefectAnalyzer::new();
        let suggestion = analyzer.get_debt_fix_suggestion(&DebtCategory::Defect);
        assert!(suggestion.contains("defect") || suggestion.contains("bug"));
    }

    #[test]
    fn test_get_debt_fix_suggestion_requirement() {
        let analyzer = SATDDefectAnalyzer::new();
        let suggestion = analyzer.get_debt_fix_suggestion(&DebtCategory::Requirement);
        assert!(suggestion.contains("requirement") || suggestion.contains("implementation"));
    }

    #[test]
    fn test_get_debt_fix_suggestion_test() {
        let analyzer = SATDDefectAnalyzer::new();
        let suggestion = analyzer.get_debt_fix_suggestion(&DebtCategory::Test);
        assert!(suggestion.contains("test"));
    }

    #[test]
    fn test_get_debt_fix_suggestion_performance() {
        let analyzer = SATDDefectAnalyzer::new();
        let suggestion = analyzer.get_debt_fix_suggestion(&DebtCategory::Performance);
        assert!(suggestion.contains("performance") || suggestion.contains("ptimize"));
    }

    #[test]
    fn test_get_debt_fix_suggestion_security() {
        let analyzer = SATDDefectAnalyzer::new();
        let suggestion = analyzer.get_debt_fix_suggestion(&DebtCategory::Security);
        assert!(suggestion.contains("security") || suggestion.contains("vulnerability"));
    }

    // ==================== DuplicationConfig Tests ====================

    #[test]
    fn test_duplication_config_default() {
        let config = DuplicationConfig::default();
        assert_eq!(config.min_similarity, 0.8);
    }

    #[test]
    fn test_duplication_config_custom() {
        let config = DuplicationConfig {
            min_similarity: 0.9,
        };
        assert_eq!(config.min_similarity, 0.9);
    }

    // ==================== DuplicationDefectAnalyzer Tests ====================

    #[test]
    fn the_severity_of_a_copy_follows_its_kind_and_size() {
        for (clone_type, lines, severity, rule) in [
            (CloneType::Exact, 60, Severity::High, "duplication-exact"),
            (CloneType::Exact, 25, Severity::Medium, "duplication-exact"),
            (
                CloneType::Renamed,
                16,
                Severity::Medium,
                "duplication-renamed",
            ),
            (CloneType::Renamed, 15, Severity::Low, "duplication-renamed"),
            (
                CloneType::NearMiss,
                60,
                Severity::Low,
                "duplication-near-miss",
            ),
        ] {
            let place = |file: &str| DuplicateLocation {
                file: file.to_string(),
                name: "total".to_string(),
                start_line: 10,
                end_line: 9 + lines,
                content_preview: String::new(),
            };
            let block = DuplicateBlock {
                hash: "00ff".to_string(),
                locations: vec![place("src/a.rs"), place("src/b.rs")],
                lines,
                tokens: 80,
                similarity: 0.9,
                clone_type,
                in_tests: false,
            };
            let defect = clone_to_defect(&block, &block.locations[1], 7);
            assert_eq!(defect.id, "DUP-0007");
            assert_eq!(defect.severity, severity, "{clone_type:?}, {lines} lines");
            assert_eq!(defect.rule_id, rule);
            assert_eq!(defect.file_path, Path::new("src/b.rs"));
            assert_eq!(
                (defect.line_start, defect.line_end),
                (10, Some(9 + lines as u32))
            );
            assert_eq!(defect.metrics["group_size"], 2.0);
            assert_eq!(defect.metrics["total_lines"], 2.0 * lines as f64);
            assert!(
                defect.message.contains(&format!("{lines} lines, 90%")),
                "{}",
                defect.message
            );
        }
    }

    // ==================== PerformanceConfig Tests ====================

    #[test]
    fn test_performance_config_default() {
        let config = PerformanceConfig::default();
        assert!(!config.include_nlogn);
    }

    #[test]
    fn test_performance_config_with_nlogn() {
        let config = PerformanceConfig {
            include_nlogn: true,
        };
        assert!(config.include_nlogn);
    }

    // ==================== PerformanceDefectAnalyzer Tests ====================

    #[test]
    fn test_is_problematic_complexity_quadratic() {
        let analyzer = PerformanceDefectAnalyzer::new();
        let config = PerformanceConfig::default();
        let bound = ComplexityBound::new(BigOClass::Quadratic, 1, InputVariable::N);

        assert!(analyzer.is_problematic_complexity(&bound, &config));
    }

    #[test]
    fn test_is_problematic_complexity_cubic() {
        let analyzer = PerformanceDefectAnalyzer::new();
        let config = PerformanceConfig::default();
        let bound = ComplexityBound::new(BigOClass::Cubic, 1, InputVariable::N);

        assert!(analyzer.is_problematic_complexity(&bound, &config));
    }

    #[test]
    fn test_is_problematic_complexity_exponential() {
        let analyzer = PerformanceDefectAnalyzer::new();
        let config = PerformanceConfig::default();
        let bound = ComplexityBound::new(BigOClass::Exponential, 1, InputVariable::N);

        assert!(analyzer.is_problematic_complexity(&bound, &config));
    }

    #[test]
    fn test_is_problematic_complexity_factorial() {
        let analyzer = PerformanceDefectAnalyzer::new();
        let config = PerformanceConfig::default();
        let bound = ComplexityBound::new(BigOClass::Factorial, 1, InputVariable::N);

        assert!(analyzer.is_problematic_complexity(&bound, &config));
    }

    #[test]
    fn test_is_problematic_complexity_linearithmic_without_config() {
        let analyzer = PerformanceDefectAnalyzer::new();
        let config = PerformanceConfig {
            include_nlogn: false,
        };
        let bound = ComplexityBound::new(BigOClass::Linearithmic, 1, InputVariable::N);

        assert!(!analyzer.is_problematic_complexity(&bound, &config));
    }

    #[test]
    fn test_is_problematic_complexity_linearithmic_with_config() {
        let analyzer = PerformanceDefectAnalyzer::new();
        let config = PerformanceConfig {
            include_nlogn: true,
        };
        let bound = ComplexityBound::new(BigOClass::Linearithmic, 1, InputVariable::N);

        assert!(analyzer.is_problematic_complexity(&bound, &config));
    }

    #[test]
    fn test_is_problematic_complexity_linear() {
        let analyzer = PerformanceDefectAnalyzer::new();
        let config = PerformanceConfig::default();
        let bound = ComplexityBound::new(BigOClass::Linear, 1, InputVariable::N);

        assert!(!analyzer.is_problematic_complexity(&bound, &config));
    }

    #[test]
    fn test_is_problematic_complexity_constant() {
        let analyzer = PerformanceDefectAnalyzer::new();
        let config = PerformanceConfig::default();
        let bound = ComplexityBound::new(BigOClass::Constant, 1, InputVariable::N);

        assert!(!analyzer.is_problematic_complexity(&bound, &config));
    }

    #[test]
    fn test_function_complexity_to_defect_exponential() {
        let analyzer = PerformanceDefectAnalyzer::new();
        let func = FunctionComplexity {
            file_path: PathBuf::from("src/algorithm.rs"),
            function_name: "recursive_solve".to_string(),
            line_number: 42,
            time_complexity: ComplexityBound::new(BigOClass::Exponential, 2, InputVariable::N),
            space_complexity: ComplexityBound::new(BigOClass::Linear, 1, InputVariable::N),
            confidence: 85,
            notes: vec!["Recursive backtracking".to_string()],
        };

        let defect = analyzer.function_complexity_to_defect(&func, 1);

        assert_eq!(defect.id, "PERF-0001");
        assert_eq!(defect.severity, Severity::Critical);
        assert_eq!(defect.category, DefectCategory::Performance);
        assert!(defect.message.contains("recursive_solve"));
        assert!(defect.message.contains("O(2^n)"));
        assert!(defect.fix_suggestion.is_some());
        let suggestion = defect.fix_suggestion.unwrap();
        assert!(suggestion.contains("dynamic programming") || suggestion.contains("approximation"));
    }

    #[test]
    fn test_function_complexity_to_defect_factorial() {
        let analyzer = PerformanceDefectAnalyzer::new();
        let func = FunctionComplexity {
            file_path: PathBuf::from("src/permutations.rs"),
            function_name: "generate_permutations".to_string(),
            line_number: 100,
            time_complexity: ComplexityBound::new(BigOClass::Factorial, 1, InputVariable::N),
            space_complexity: ComplexityBound::new(BigOClass::Factorial, 1, InputVariable::N),
            confidence: 90,
            notes: vec!["Generates all permutations".to_string()],
        };

        let defect = analyzer.function_complexity_to_defect(&func, 2);

        assert_eq!(defect.severity, Severity::Critical);
        let suggestion = defect.fix_suggestion.unwrap();
        assert!(suggestion.contains("redesign") || suggestion.contains("unacceptable"));
    }

    #[test]
    fn test_function_complexity_to_defect_cubic() {
        let analyzer = PerformanceDefectAnalyzer::new();
        let func = FunctionComplexity {
            file_path: PathBuf::from("src/matrix.rs"),
            function_name: "matrix_multiply".to_string(),
            line_number: 50,
            time_complexity: ComplexityBound::new(BigOClass::Cubic, 1, InputVariable::N),
            space_complexity: ComplexityBound::new(BigOClass::Quadratic, 1, InputVariable::N),
            confidence: 95,
            notes: vec!["Naive matrix multiplication".to_string()],
        };

        let defect = analyzer.function_complexity_to_defect(&func, 3);

        assert_eq!(defect.severity, Severity::High);
        let suggestion = defect.fix_suggestion.unwrap();
        assert!(suggestion.contains("rarely") || suggestion.contains("algorithmic"));
    }

    #[test]
    fn test_function_complexity_to_defect_quadratic() {
        let analyzer = PerformanceDefectAnalyzer::new();
        let func = FunctionComplexity {
            file_path: PathBuf::from("src/sort.rs"),
            function_name: "bubble_sort".to_string(),
            line_number: 20,
            time_complexity: ComplexityBound::new(BigOClass::Quadratic, 1, InputVariable::N),
            space_complexity: ComplexityBound::new(BigOClass::Constant, 1, InputVariable::N),
            confidence: 100,
            notes: vec!["Simple bubble sort".to_string()],
        };

        let defect = analyzer.function_complexity_to_defect(&func, 4);

        assert_eq!(defect.severity, Severity::Medium);
        let suggestion = defect.fix_suggestion.unwrap();
        assert!(suggestion.contains("algorithm") || suggestion.contains("data structure"));
    }

    #[test]
    fn test_function_complexity_to_defect_metrics() {
        let analyzer = PerformanceDefectAnalyzer::new();
        let func = FunctionComplexity {
            file_path: PathBuf::from("src/algo.rs"),
            function_name: "test_func".to_string(),
            line_number: 10,
            time_complexity: ComplexityBound::new(BigOClass::Quadratic, 2, InputVariable::N),
            space_complexity: ComplexityBound::new(BigOClass::Linear, 1, InputVariable::N),
            confidence: 75,
            notes: vec![],
        };

        let defect = analyzer.function_complexity_to_defect(&func, 5);

        assert!(defect.metrics.contains_key("time_complexity_class"));
        assert!(defect.metrics.contains_key("space_complexity_class"));
        assert!(defect.metrics.contains_key("confidence"));
        assert_eq!(defect.metrics["confidence"], 75.0);
    }

    #[test]
    fn test_generate_performance_suggestion_default() {
        let analyzer = PerformanceDefectAnalyzer::new();
        let bound = ComplexityBound::new(BigOClass::Linear, 1, InputVariable::N);
        let suggestion = analyzer.generate_performance_suggestion(&bound);
        assert!(suggestion.contains("efficiency") || suggestion.contains("optimization"));
    }

    // ==================== ArchitectureDefectAnalyzer Tests ====================

    /// GH-2720: it got an empty graph, so no project had dead code.
    #[tokio::test]
    async fn dead_code_is_found() {
        let dir = tempfile::tempdir().expect("test");
        let code = "def used():\n    return 1\n\n\ndef never_called():\n    return 2\n\n\nused()\n";
        std::fs::write(dir.path().join("main.py"), code).expect("test");
        let analyzer = DeadCodeDefectAnalyzer::new();
        let found = analyzer
            .analyze(dir.path(), DeadCodeConfig::default())
            .await
            .expect("test");
        let found: Vec<_> = found
            .iter()
            .map(|d| (d.line_start, d.message.as_str()))
            .collect();
        let message = "Dead function 'never_called': No code uses it";
        assert_eq!(found, [(5, message)]);
    }

    // ==================== Edge Cases and Error Handling ====================

    #[test]
    fn test_complexity_config_edge_case_zero() {
        let config = ComplexityConfig {
            max_tdg_score: 0.0,
            high_threshold: 0.0,
        };
        assert_eq!(config.max_tdg_score, 0.0);
        assert_eq!(config.high_threshold, 0.0);
    }

    #[test]
    fn test_duplication_config_edge_case_zero() {
        let config = DuplicationConfig {
            min_similarity: 0.0,
        };
        assert_eq!(config.min_similarity, 0.0);
    }

    #[test]
    fn test_duplication_config_edge_case_one() {
        let config = DuplicationConfig {
            min_similarity: 1.0,
        };
        assert_eq!(config.min_similarity, 1.0);
    }

    #[test]
    fn test_tdg_score_with_all_components_high() {
        let analyzer = ComplexityDefectAnalyzer;
        let score = TDGScore {
            value: 5.0,
            components: TDGComponents {
                complexity: 1.0,
                churn: 1.0,
                coupling: 1.0,
                domain_risk: 1.0,
                duplication: 1.0,
                dead_code: 0.0,
            },
            severity: TDGSeverity::Critical,
            percentile: 100.0,
            confidence: 1.0,
        };
        let suggestion = analyzer.generate_fix_suggestion(&score);
        // All components > threshold, so all should be mentioned
        assert!(suggestion.contains("complexity"));
        assert!(suggestion.contains("coupling"));
        assert!(suggestion.contains("duplication"));
    }

    #[test]
    fn test_tdg_score_with_all_components_low() {
        let analyzer = ComplexityDefectAnalyzer;
        let score = TDGScore {
            value: 0.5,
            components: TDGComponents {
                complexity: 0.1,
                churn: 0.1,
                coupling: 0.1,
                domain_risk: 0.1,
                duplication: 0.1,
                dead_code: 0.0,
            },
            severity: TDGSeverity::Normal,
            percentile: 10.0,
            confidence: 0.5,
        };
        let suggestion = analyzer.generate_fix_suggestion(&score);
        // No component > threshold, so default message
        assert!(suggestion.contains("refactoring"));
    }
}
