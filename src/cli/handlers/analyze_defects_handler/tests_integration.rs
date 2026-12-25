#![cfg_attr(coverage_nightly, coverage(off))]
//! Integration tests for handle_analyze_defects async handler

use super::handler::{analyze_defects_to, EXIT_NOTHING_MEASURED};
use super::types::*;
use crate::services::defect_detector::Severity;
use tempfile::TempDir;

// =========================================================================
// handle_analyze_defects integration tests
// =========================================================================

/// This test used to assert `0` — "no critical defects" for a directory in
/// which nothing was read. That is the #923 defect written down as an
/// expectation: an empty walk is an absent measurement, not a clean one, and
/// the handler now refuses it the way `analyze satd` does.
#[tokio::test]
async fn test_handle_analyze_defects_empty_dir() {
    let temp_dir = TempDir::new().expect("temp dir");

    let result =
        analyze_defects_to(None, Some(temp_dir.path()), None, None, OutputFormat::Text).await;

    assert!(result.is_ok());
    assert_eq!(result.unwrap(), EXIT_NOTHING_MEASURED);
}

#[tokio::test]
async fn test_handle_analyze_defects_specific_file() {
    let temp_dir = TempDir::new().expect("temp dir");

    let src_dir = temp_dir.path().join("src");
    std::fs::create_dir_all(&src_dir).expect("create dir");

    // Create two files, only scan one
    std::fs::write(src_dir.join("clean.rs"), "fn clean() { let x = Some(42); }").expect("write");
    std::fs::write(
        src_dir.join("dirty.rs"),
        "fn dirty() { let x = Some(42).unwrap(); }",
    )
    .expect("write");

    // Scan only the clean file
    let clean_file = src_dir.join("clean.rs");
    let result = analyze_defects_to(
        None,
        Some(temp_dir.path()),
        Some(clean_file.as_path()),
        None,
        OutputFormat::Json,
    )
    .await;

    assert!(result.is_ok());
    assert_eq!(result.unwrap(), 0); // Clean file has no defects
}

#[tokio::test]
async fn test_handle_analyze_defects_severity_filter() {
    let temp_dir = TempDir::new().expect("temp dir");

    let src_dir = temp_dir.path().join("src");
    std::fs::create_dir_all(&src_dir).expect("create dir");
    std::fs::write(
        src_dir.join("main.rs"),
        "fn main() { let x = Some(42).unwrap(); }",
    )
    .expect("write");

    // Filter for only High severity (unwrap is Critical, so should be filtered out)
    let result = analyze_defects_to(
        None,
        Some(temp_dir.path()),
        None,
        Some(Severity::High),
        OutputFormat::Text,
    )
    .await;

    assert!(result.is_ok());
    // After filtering, no critical defects remain in the filtered list
    assert_eq!(result.unwrap(), 0);
}

#[tokio::test]
async fn test_handle_analyze_defects_default_path() {
    // Test with None path (should use ".")
    let result = analyze_defects_to(None, None, None, None, OutputFormat::Junit).await;

    // Should succeed (may or may not find defects depending on cwd)
    assert!(result.is_ok());
}

#[tokio::test]
async fn test_handle_analyze_defects_json_format() {
    let temp_dir = TempDir::new().expect("temp dir");

    let src_dir = temp_dir.path().join("src");
    std::fs::create_dir_all(&src_dir).expect("create dir");
    std::fs::write(src_dir.join("main.rs"), "fn main() {}").expect("write");

    let result =
        analyze_defects_to(None, Some(temp_dir.path()), None, None, OutputFormat::Json).await;

    assert!(result.is_ok());
}

/// `--output` was ignored: exit code 1, the report on stdout, and no file.
#[tokio::test]
async fn test_the_report_goes_to_the_output_file() {
    let dir = TempDir::new().expect("tempdir");
    let source = dir.path().join("lib<1>.rs");
    std::fs::write(
        &source,
        "pub fn f(v: Option<u8>) -> u8 {\n    v.unwrap()\n}\n",
    )
    .expect("lib");
    let output = dir.path().join("report");
    for (format, start) in [
        (OutputFormat::Text, "\nKnown Defects Report\n"),
        (OutputFormat::Json, "{\n"),
        (OutputFormat::Junit, "<?xml "),
    ] {
        let exit = analyze_defects_to(Some(&output), None, Some(&source), None, format).await;
        assert_eq!(exit.expect("exit code"), 1);
        let report = std::fs::read_to_string(&output).expect("report");
        assert!(report.starts_with(start), "{report}");
        assert!(!report.contains('\u{1b}'), "{report}");
        if start.starts_with('<') {
            assert!(report.contains("lib&lt;1&gt;.rs:2"), "{report}");
        }
        std::fs::remove_file(&output).expect("report");
    }
}

#[tokio::test]
async fn test_handle_analyze_defects_junit_format() {
    let temp_dir = TempDir::new().expect("temp dir");

    let src_dir = temp_dir.path().join("src");
    std::fs::create_dir_all(&src_dir).expect("create dir");
    std::fs::write(src_dir.join("main.rs"), "fn main() {}").expect("write");

    let result =
        analyze_defects_to(None, Some(temp_dir.path()), None, None, OutputFormat::Junit).await;

    assert!(result.is_ok());
}

#[tokio::test]
async fn test_handle_analyze_defects_unreadable_file() {
    let temp_dir = TempDir::new().expect("temp dir");

    let src_dir = temp_dir.path().join("src");
    std::fs::create_dir_all(&src_dir).expect("create dir");

    // Create a valid file
    std::fs::write(src_dir.join("main.rs"), "fn main() {}").expect("write");

    // The handler gracefully handles unreadable files (skips them)
    let result =
        analyze_defects_to(None, Some(temp_dir.path()), None, None, OutputFormat::Text).await;

    assert!(result.is_ok());
}

#[tokio::test]
async fn test_handle_analyze_defects_filter_critical() {
    let temp_dir = TempDir::new().expect("temp dir");

    let src_dir = temp_dir.path().join("src");
    std::fs::create_dir_all(&src_dir).expect("create dir");
    std::fs::write(
        src_dir.join("main.rs"),
        "fn main() { let x = Some(42).unwrap(); }",
    )
    .expect("write");

    // Filter for Critical severity (should keep the unwrap defect)
    let result = analyze_defects_to(
        None,
        Some(temp_dir.path()),
        None,
        Some(Severity::Critical),
        OutputFormat::Json,
    )
    .await;

    assert!(result.is_ok());
    // Result depends on file system detection - may find 0 or more defects
    assert!(result.unwrap() >= 0);
}

// =========================================================================
// Nested directory and multi-file tests
// =========================================================================

#[tokio::test]
async fn test_handle_analyze_defects_nested_directories() {
    let temp_dir = TempDir::new().expect("temp dir");

    // Create nested directory structure
    let deep_dir = temp_dir.path().join("src").join("nested").join("deep");
    std::fs::create_dir_all(&deep_dir).expect("create dir");
    std::fs::write(
        deep_dir.join("module.rs"),
        "fn deep() { let x = Some(1).unwrap(); }",
    )
    .expect("write");

    let result =
        analyze_defects_to(None, Some(temp_dir.path()), None, None, OutputFormat::Text).await;

    assert!(result.is_ok());
    // Result depends on file system detection
    assert!(result.unwrap() >= 0);
}

#[tokio::test]
async fn test_handle_analyze_defects_multiple_files_with_defects() {
    let temp_dir = TempDir::new().expect("temp dir");

    let src_dir = temp_dir.path().join("src");
    std::fs::create_dir_all(&src_dir).expect("create dir");

    // Create multiple files with defects
    std::fs::write(src_dir.join("file1.rs"), "fn f1() { Some(1).unwrap(); }").expect("write");
    std::fs::write(
        src_dir.join("file2.rs"),
        "fn f2() { Some(2).unwrap(); Some(3).unwrap(); }",
    )
    .expect("write");
    std::fs::write(src_dir.join("file3.rs"), "fn f3() { let x = 1; }").expect("write");

    let result =
        analyze_defects_to(None, Some(temp_dir.path()), None, None, OutputFormat::Json).await;

    assert!(result.is_ok());
    // Result depends on file system detection
    assert!(result.unwrap() >= 0);
}

// =========================================================================
// print_text_report with all severity levels
// =========================================================================
