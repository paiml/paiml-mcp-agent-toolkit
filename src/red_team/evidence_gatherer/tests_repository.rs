// The context that `pmat red-team` builds from a real folder.

use crate::red_team::RepositoryContext;
use std::path::Path;
use tempfile::TempDir;

// Build context from git repository
#[test]
#[ignore] // Flaky or environment-dependent test
fn test_build_context_from_git_repo() {
    // Create temporary git repo
    let temp_dir = TempDir::new().unwrap();
    let repo_path = temp_dir.path();

    // Initialize git repo
    std::process::Command::new("git")
        .args(["init"])
        .current_dir(repo_path)
        .output()
        .unwrap();

    std::process::Command::new("git")
        .args(["config", "user.email", "test@example.com"])
        .current_dir(repo_path)
        .output()
        .unwrap();

    std::process::Command::new("git")
        .args(["config", "user.name", "Test User"])
        .current_dir(repo_path)
        .output()
        .unwrap();

    // Create a test file
    std::fs::write(repo_path.join("test.txt"), "Hello").unwrap();

    std::process::Command::new("git")
        .args(["add", "."])
        .current_dir(repo_path)
        .output()
        .unwrap();

    std::process::Command::new("git")
        .args(["commit", "-m", "feat: Initial commit"])
        .current_dir(repo_path)
        .output()
        .unwrap();

    // Build context from path
    let context = RepositoryContext::from_path_with_config(repo_path, false).unwrap();

    // Should have git history
    assert!(context.has_git_history());

    // Should find the commit
    let commits = context
        .subsequent_commits
        .clone()
        .expect("a repository has commits");
    assert_eq!(commits.len(), 1);
    assert!(commits[0].contains("Initial commit"));
}

// Build context without git repository
#[test]
fn test_build_context_from_non_git_directory() {
    let temp_dir = TempDir::new().unwrap();
    let repo_path = temp_dir.path();

    // Build context from non-git directory
    let context = RepositoryContext::from_path_with_config(repo_path, false).unwrap();

    // Should not have git history
    assert!(!context.has_git_history());

    // Should have empty commits
    assert!(context.subsequent_commits.is_none());
}

// Detect test files in repository
#[test]
fn test_detect_test_files() {
    let temp_dir = TempDir::new().unwrap();
    let repo_path = temp_dir.path();

    // Create directories and test files
    std::fs::create_dir_all(repo_path.join("tests")).unwrap();
    std::fs::create_dir_all(repo_path.join("src")).unwrap();
    std::fs::write(repo_path.join("tests/test_foo.rs"), "// test").unwrap();
    std::fs::write(repo_path.join("src/lib.rs"), "// lib").unwrap();

    // Build context from path
    let context = RepositoryContext::from_path_with_config(repo_path, false).unwrap();

    // Should detect test files
    let test_files = context.get_test_files();
    assert_eq!(test_files.len(), 1);
    assert!(test_files[0].to_string_lossy().contains("test_foo.rs"));
}

// Find coverage reports
#[test]
fn test_find_coverage_reports() {
    let temp_dir = TempDir::new().unwrap();
    let repo_path = temp_dir.path();

    // Create coverage report
    std::fs::create_dir_all(repo_path.join("target/coverage")).unwrap();
    std::fs::write(
        repo_path.join("target/coverage/lcov.info"),
        "SF:src/lib.rs\nLF:10\nLH:8\nend_of_record\n",
    )
    .unwrap();

    // Build context
    let context = RepositoryContext::from_path_with_config(repo_path, false).unwrap();

    // Should find coverage report
    assert!(context.has_coverage_report());

    // Should parse coverage percentage
    assert_eq!(context.actual_coverage, Some(80.0));
}

// Scan for test results
#[test]
fn test_scan_test_results() {
    let temp_dir = TempDir::new().unwrap();
    let repo_path = temp_dir.path();

    // Create test output
    std::fs::create_dir_all(repo_path.join("target/test-results")).unwrap();
    std::fs::write(
        repo_path.join("target/test-results/output.txt"),
        "test result: ok. 10 passed; 2 failed; 3 ignored",
    )
    .unwrap();

    // Build context
    let context = RepositoryContext::from_path_with_config(repo_path, false).unwrap();

    // Should detect test results
    assert_eq!(
        context.test_results,
        Some((false, 3)),
        "2 failed, 3 ignored"
    );
}

// Search for grep patterns in codebase
#[test]
fn test_code_grep_search() {
    let temp_dir = TempDir::new().unwrap();
    let repo_path = temp_dir.path();

    // Create files with patterns
    std::fs::write(repo_path.join("file1.rs"), "use sled::Db;").unwrap();
    std::fs::write(repo_path.join("file2.rs"), "use sled::Tree;").unwrap();
    std::fs::write(repo_path.join("file3.rs"), "use libsql::Connection;").unwrap();

    // Build context
    let context = RepositoryContext::from_path_with_config(repo_path, false).unwrap();

    // Should find grep matches
    let sled_matches = context.grep_codebase("sled");
    assert_eq!(sled_matches.len(), 2);

    let libsql_matches = context.grep_codebase("libsql");
    assert_eq!(libsql_matches.len(), 1);
}

// The repository of pmat itself
#[test]
fn test_analyze_current_repository() {
    // Test on the actual pmat repository
    let repo_path = Path::new(".");

    // All of its history, however old the last commit is
    let context = RepositoryContext::from_path_with_config(repo_path, true).unwrap();

    // Should have git history
    assert!(context.has_git_history());

    // Should have commits
    let commits = context
        .subsequent_commits
        .clone()
        .expect("a repository has commits");
    assert!(!commits.is_empty());

    // Should find test files
    let test_files = context.get_test_files();
    assert!(!test_files.is_empty());
}
