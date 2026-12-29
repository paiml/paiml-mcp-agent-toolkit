// Tests for TestingScorer - Part 1: Creation, coverage, integration, and doc tests
// Included from testing_scorer.rs - shares parent module scope

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn test_scorer_creation() {
        let scorer = TestingScorer::new();
        assert_eq!(scorer.name(), "Testing Excellence");
        assert_eq!(scorer.max_points(), 20.0);
    }

    #[test]
    fn test_scorer_implements_trait() {
        let scorer = TestingScorer::new();
        let _trait_obj: &dyn Scorer = &scorer;
    }

    #[test]
    fn test_default_trait() {
        let scorer = TestingScorer::default();
        assert_eq!(scorer.name(), "Testing Excellence");
        assert_eq!(scorer.max_points(), 20.0);
    }

    #[test]
    fn test_invalid_project_no_cargo_toml() {
        let temp_dir = TempDir::new().unwrap();
        let scorer = TestingScorer::new();

        let result = scorer.score(temp_dir.path());
        assert!(result.is_err());
        match result {
            Err(ScorerError::InvalidProject(msg)) => {
                assert!(msg.contains("No Cargo.toml found"));
            }
            _ => panic!("Expected InvalidProject error"),
        }
    }

    #[test]
    fn test_integration_tests_no_directory() {
        let temp_dir = TempDir::new().unwrap();
        fs::write(
            temp_dir.path().join("Cargo.toml"),
            "[package]\nname = \"test\"",
        )
        .unwrap();

        let scorer = TestingScorer::new();
        let result = scorer.score_integration_tests(temp_dir.path()).unwrap();

        // No tests/ = 0 points
        assert_eq!(result, 0.0);
    }

    #[test]
    fn test_integration_tests_empty_directory() {
        let temp_dir = TempDir::new().unwrap();
        fs::create_dir_all(temp_dir.path().join("tests")).unwrap();
        fs::write(
            temp_dir.path().join("Cargo.toml"),
            "[package]\nname = \"test\"",
        )
        .unwrap();

        let scorer = TestingScorer::new();
        let result = scorer.score_integration_tests(temp_dir.path()).unwrap();

        // Empty tests/ = 0 points
        assert_eq!(result, 0.0);
    }

    #[test]
    fn test_integration_tests_one_file() {
        let temp_dir = TempDir::new().unwrap();
        fs::create_dir_all(temp_dir.path().join("tests")).unwrap();
        fs::write(
            temp_dir.path().join("Cargo.toml"),
            "[package]\nname = \"test\"",
        )
        .unwrap();
        fs::write(
            temp_dir.path().join("tests/integration.rs"),
            "#[test]\nfn test() {}",
        )
        .unwrap();

        let scorer = TestingScorer::new();
        let result = scorer.score_integration_tests(temp_dir.path()).unwrap();

        // 1 test file = 3 points
        assert_eq!(result, 3.0);
    }

    #[test]
    fn test_integration_tests_multiple_files() {
        let temp_dir = TempDir::new().unwrap();
        fs::create_dir_all(temp_dir.path().join("tests")).unwrap();
        fs::write(
            temp_dir.path().join("Cargo.toml"),
            "[package]\nname = \"test\"",
        )
        .unwrap();
        fs::write(
            temp_dir.path().join("tests/test1.rs"),
            "#[test]\nfn t1() {}",
        )
        .unwrap();
        fs::write(
            temp_dir.path().join("tests/test2.rs"),
            "#[test]\nfn t2() {}",
        )
        .unwrap();
        fs::write(
            temp_dir.path().join("tests/test3.rs"),
            "#[test]\nfn t3() {}",
        )
        .unwrap();

        let scorer = TestingScorer::new();
        let result = scorer.score_integration_tests(temp_dir.path()).unwrap();

        // 3+ test files = full points
        assert_eq!(result, 4.0);
    }

    #[test]
    fn test_doc_tests_no_src() {
        let temp_dir = TempDir::new().unwrap();
        fs::write(
            temp_dir.path().join("Cargo.toml"),
            "[package]\nname = \"test\"",
        )
        .unwrap();

        let scorer = TestingScorer::new();
        let result = scorer.score_doc_tests(temp_dir.path(), None).unwrap();

        // No src = 0 points
        assert_eq!(result, 0.0);
    }

    fn check_doc_examples(content: &str, expected_result: f64) {
        let temp_dir = TempDir::new().unwrap();
        fs::create_dir_all(temp_dir.path().join("src")).unwrap();
        fs::write(
            temp_dir.path().join("Cargo.toml"),
            "[package]\nname = \"test\"",
        )
        .unwrap();
        fs::write(
            temp_dir.path().join("src/lib.rs"),
            content,
        )
        .unwrap();

        let scorer = TestingScorer::new();
        let result = scorer.score_doc_tests(temp_dir.path(), None).unwrap();

        assert_eq!(result, expected_result);
    }

    #[test]
    fn test_doc_tests_no_examples() {
        // No doc tests = 0 points
        check_doc_examples("/// Documentation without examples\npub fn foo() {}", 0.0);
    }

    fn check_doc_tests_with_examples(content: &str) {
        let temp_dir = TempDir::new().unwrap();
        fs::create_dir_all(temp_dir.path().join("src")).unwrap();
        fs::write(
            temp_dir.path().join("Cargo.toml"),
            "[package]\nname = \"test\"",
        )
        .unwrap();
        fs::write(
            temp_dir.path().join("src/lib.rs"),
            content,
        )
        .unwrap();

        let scorer = TestingScorer::new();
        let result = scorer.score_doc_tests(temp_dir.path(), None).unwrap();

        assert!(result >= 1.0);
    }

    #[test]
    fn test_doc_tests_with_examples() {
        // 2 doc tests = 1 point (need 3+ for 2 pts, 5+ for full)
        check_doc_tests_with_examples(r#"
/// Documentation with example
/// ```
/// let x = 1;
/// ```
pub fn foo() {}

/// Another example
/// ```
/// let y = 2;
/// ```
pub fn bar() {}
"#);
    }

    #[test]
    fn test_module_doc_comments() {
        // Should count both //! and /// doc tests
        check_doc_tests_with_examples(r#"
//! Module documentation
//! ```
//! let module_example = 1;
//! ```

/// Function doc
/// ```
/// let func_example = 2;
/// ```
pub fn foo() {}
"#);
    }

    #[test]
    fn test_doc_tests_many_examples() {
        // 5+ doc tests = full points
        check_doc_examples(r#"
/// ```
/// let a = 1;
/// ```
pub fn a() {}
/// ```
/// let b = 2;
/// ```
pub fn b() {}
/// ```
/// let c = 3;
/// ```
pub fn c() {}
/// ```
/// let d = 4;
/// ```
pub fn d() {}
/// ```
/// let e = 5;
/// ```
pub fn e() {}
"#, 3.0);
    }

    #[test]
    fn a_doc_test_counts_once_and_text_does_not() {
        let docs = "/// ```\n/// add(1, 2);\n/// ```\n/// ```text\n/// a -> b\n/// ```\n\
                    //! ```rust,no_run\n//! serve();\n//! ```\n/// ```ignore\n/// ```\n";
        assert_eq!(TestingScorer::count_doc_test_markers(docs), 2);
    }

    /// The share of lines, not the share of regions that stands first in the text report.
    #[test]
    fn coverage_is_the_share_of_lines() {
        let json = r#"{"data": [{"totals": {
            "regions": {"percent": 40.0}, "lines": {"percent": 85.5}}}]}"#;
        assert_eq!(TestingScorer::parse_coverage(json), Some(85.5));
        assert_eq!(TestingScorer::parse_coverage("TOTAL 85.0%"), None);
        assert_eq!(TestingScorer::parse_coverage(""), None);
    }

    /// The word "coverage" in the Makefile, a `mutants.toml` and an empty `lcov.info` gave
    /// 9.5 of 13 points to a project without a single measurement (GH-2725).
    #[test]
    fn names_and_words_are_no_result() {
        let dir = TempDir::new().expect("tempdir");
        fs::create_dir(dir.path().join("src")).expect("src");
        for (file, text) in [
            ("Cargo.toml", "[package]\nname = \"test\"\n"),
            ("Makefile", "coverage:\n\tcargo llvm-cov\nmutants:\n\tcargo mutants\n"),
            ("mutants.toml", ""),
            ("lcov.info", ""),
            ("src/lib.rs", "#[cfg(test)]\nmod tests { #[test] fn t() {} }\n"),
        ] {
            fs::write(dir.path().join(file), text).expect("write");
        }
        let scorer = TestingScorer::new();
        let score = scorer.score(dir.path()).expect("score");
        assert_eq!((score.earned, score.max), (0.0, 7.0));
        let named = ["coverage (8 points)", "mutation testing (5 points)"];
        assert_eq!(score.not_measured, named);

        // A saved result is one.
        let saved = dir.path().join(".pmat-metrics");
        fs::create_dir(&saved).expect("mkdir");
        fs::write(saved.join("coverage.result"), r#"{"coverage_pct": 90.0}"#).expect("write");
        let score = scorer.score(dir.path()).expect("score");
        assert_eq!((score.earned, score.max), (8.0, 15.0));
    }
}
