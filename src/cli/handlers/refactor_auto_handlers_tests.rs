// Tests for refactor auto handlers
// Extracted for file health compliance (CB-040)

use super::*;
// CB-040 (1008e33ec) moved these markdown helpers out of refactor_auto_handlers
// into refactor_auto_types and imported only two of them back, so `use super::*`
// stopped reaching the rest. This module was already unbuildable by then and was
// formally quarantined three days later, so nothing ever reported it. Imported
// explicitly on revival (#1023).
use crate::cli::handlers::refactor_auto_types::{has_proper_headers, has_unspecified_code_blocks};

mod tests {
    use super::*;

    #[test]
    fn test_refactor_auto_config_creation() {
        use std::path::PathBuf;

        let config = RefactorAutoConfig {
            project_path: PathBuf::from("/test/project"),
            single_file_mode: true,
            file: Some(PathBuf::from("test.rs")),
            format: RefactorAutoOutputFormat::Json,
            max_iterations: 5,
            cache_dir: Some(PathBuf::from("/tmp/cache")),
            dry_run: true,
            ci_mode: false,
            exclude_patterns: vec!["*.tmp".to_string()],
            include_patterns: vec!["*.rs".to_string()],
            ignore_file: Some(PathBuf::from(".gitignore")),
            test_file: None,
            test_name: None,
            github_issue_url: None,
            bug_report_path: None,
        };

        assert_eq!(config.project_path, PathBuf::from("/test/project"));
        assert!(config.single_file_mode);
        assert_eq!(config.file, Some(PathBuf::from("test.rs")));
        assert_eq!(config.max_iterations, 5);
        assert!(config.dry_run);
        assert!(!config.ci_mode);
        assert_eq!(config.exclude_patterns.len(), 1);
        assert_eq!(config.include_patterns.len(), 1);
    }

    #[test]
    fn test_refactor_auto_config_default_values() {
        use std::path::PathBuf;

        let config = RefactorAutoConfig {
            project_path: PathBuf::from("."),
            single_file_mode: false,
            file: None,
            format: RefactorAutoOutputFormat::Summary,
            max_iterations: 1,
            cache_dir: None,
            dry_run: false,
            ci_mode: false,
            exclude_patterns: Vec::new(),
            include_patterns: Vec::new(),
            ignore_file: None,
            test_file: None,
            test_name: None,
            github_issue_url: None,
            bug_report_path: None,
        };

        assert_eq!(config.project_path, PathBuf::from("."));
        assert!(!config.single_file_mode);
        assert!(config.file.is_none());
        assert_eq!(config.max_iterations, 1);
        assert!(!config.dry_run);
        assert!(config.exclude_patterns.is_empty());
        assert!(config.include_patterns.is_empty());
    }

    #[test]
    fn test_refactor_auto_config_clone() {
        use std::path::PathBuf;

        let original = RefactorAutoConfig {
            project_path: PathBuf::from("/original"),
            single_file_mode: true,
            file: Some(PathBuf::from("original.rs")),
            format: RefactorAutoOutputFormat::Detailed,
            max_iterations: 10,
            cache_dir: Some(PathBuf::from("/cache")),
            dry_run: true,
            ci_mode: true,
            exclude_patterns: vec!["exclude".to_string()],
            include_patterns: vec!["include".to_string()],
            ignore_file: Some(PathBuf::from(".ignore")),
            test_file: Some(PathBuf::from("test.rs")),
            test_name: Some("test_name".to_string()),
            github_issue_url: Some("https://github.com/test".to_string()),
            bug_report_path: Some(PathBuf::from("bug.md")),
        };

        let cloned = original.clone();

        assert_eq!(cloned.project_path, original.project_path);
        assert_eq!(cloned.single_file_mode, original.single_file_mode);
        assert_eq!(cloned.file, original.file);
        assert_eq!(cloned.max_iterations, original.max_iterations);
        assert_eq!(cloned.dry_run, original.dry_run);
        assert_eq!(cloned.ci_mode, original.ci_mode);
        assert_eq!(cloned.exclude_patterns, original.exclude_patterns);
        assert_eq!(cloned.include_patterns, original.include_patterns);
        assert_eq!(cloned.test_name, original.test_name);
    }
}

mod coverage_tests {
    use super::*;
    use crate::cli::RefactorMode;
    use std::path::PathBuf;

    // RefactorPhase Tests

    // RefactorMode Tests

    // RefactoringType Tests

    // RefactoringPriority Tests

    // RefactoringEffort Tests

    // VerificationStatus Tests

    // FixStrategy Tests

    // parse_github_issue_url Tests

    // parse_coverage_from_output Tests

    // should_retry_refactoring Tests

    // Markdown Helper Tests

    #[test]
    fn test_is_markdown_file_true() {
        assert!(is_markdown_file(Path::new("README.md")));
        assert!(is_markdown_file(Path::new("/path/to/doc.md")));
    }

    #[test]
    fn test_is_markdown_file_false() {
        assert!(!is_markdown_file(Path::new("main.rs")));
        assert!(!is_markdown_file(Path::new("Cargo.toml")));
        assert!(!is_markdown_file(Path::new("no_extension")));
    }

    #[test]
    fn test_has_proper_headers_true() {
        assert!(has_proper_headers("# Main Header\n\nContent"));
        assert!(has_proper_headers("## Sub Header\n\nContent"));
    }

    #[test]
    fn test_has_proper_headers_false() {
        assert!(!has_proper_headers("No headers here, just content."));
        assert!(!has_proper_headers("###Not a header (no space)"));
    }

    #[test]
    fn test_has_unspecified_code_blocks_true() {
        let content = "```\ncode here\n```";
        assert!(has_unspecified_code_blocks(content));
    }

    #[test]
    fn test_has_unspecified_code_blocks_false_rust() {
        let content = "```rust\nfn main() {}\n```";
        assert!(!has_unspecified_code_blocks(content));
    }

    #[test]
    fn test_has_unspecified_code_blocks_false_bash() {
        let content = "```bash\necho hello\n```";
        assert!(!has_unspecified_code_blocks(content));
    }

    // extract_target_files_from_issue Tests

    // GitHubIssueRef Tests

    // GitHubIssueContent Tests

    // FunctionInfo Tests

    // AstMetadata Tests

    // Async Helper Functions Tests

    // RefactoringSummary Tests
}

mod extended_property_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {



        #[test]
        fn test_is_markdown_file_deterministic(path in "[a-z./]+") {
            let p = std::path::Path::new(&path);
            let result1 = is_markdown_file(p);
            let result2 = is_markdown_file(p);
            prop_assert_eq!(result1, result2);
        }

        #[test]
        fn test_has_proper_headers_deterministic(content in ".*") {
            let result1 = has_proper_headers(&content);
            let result2 = has_proper_headers(&content);
            prop_assert_eq!(result1, result2);
        }

    }
}

/// Comprehensive coverage tests for refactor_auto_handlers
/// Tests all async functions and edge cases
/// Comprehensive coverage tests for refactor_auto_handlers
#[path = "refactor_auto_comprehensive_tests.rs"]
mod comprehensive_coverage_tests;
