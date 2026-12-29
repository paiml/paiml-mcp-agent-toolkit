//! Fully implemented CLI handlers for analysis and quality checking
//!
//! All handlers provide complete functionality with proper AST-based analysis.
#![cfg_attr(coverage_nightly, coverage(off))]

// `ProofAnnotationOutputFormat`, `PropertyTypeFilter` and `VerificationMethodFilter`
// were imported for a second `handle_analyze_proof_annotations` that lived in
// `proof_coverage.rs` and that nothing dispatched to; it is gone (see the
// re-export there), and so are its imports.
use crate::cli::{MakefileOutputFormat, QualityCheckType, QualityGateOutputFormat};
use crate::services::makefile_linter;
use anyhow::Result;
use serde_json::json;
use std::path::{Path, PathBuf};

// REMOVED: SATD_PATTERN regex - violates Toyota Way (duplicate implementation)
// Now using proper SATDDetector service for all SATD detection

// Makefile handlers - extracted for file health (CB-040)
include!("makefile.rs");

// Proof annotations and incremental coverage handlers - extracted for file health (CB-040)
include!("proof_coverage.rs");

// Churn handlers - extracted for file health (CB-040)
include!("churn.rs");

// THE pass/fail rule, one implementation, called by every gate surface.
include!("quality_gate_verdict.rs");

// CLI-vs-MCP verdict parity + the single SATD severity scale.
#[cfg(test)]
#[path = "quality_gate_verdict_parity_tests.rs"]
mod quality_gate_verdict_parity_tests;

include!("quality_gate_entry.rs");
include!("quality_gate_panic.rs");
include!("quality_gate_single_file.rs");

#[cfg(test)]
#[path = "quality_gate_parse_guard_tests.rs"]
mod quality_gate_parse_guard_tests;

// The gate's EXIT CODE, pinned in the target CI actually runs. The end-to-end
// version of this lives in `tests/modules/quality_gate_exit_status.rs`, which
// belongs to the `all` integration target — and CI's only test commands are
// `cargo test --lib` and `cargo llvm-cov test --lib`, neither of which builds a
// `tests/*.rs` target. See the module docs for how a lib test observes a
// process exit code.
#[cfg(test)]
#[path = "quality_gate_exit_status_guard_tests.rs"]
mod quality_gate_exit_status_guard_tests;

// `--color never` reaching the printers that interpolate raw ANSI constants.
#[cfg(test)]
#[path = "color_never_printer_tests.rs"]
mod color_never_printer_tests;
include!("quality_gate_project.rs");
include!("quality_gate_execute.rs");
include!("quality_gate_config.rs");
include!("quality_gate_part2a.rs");
include!("quality_gate_part2b.rs");
include!("quality_gate_part2c.rs");
include!("quality_gate_part2d.rs");
include!("quality_gate_part2e.rs");
include!("quality_gate_part2f.rs");

// THE `--checks all` suite, one implementation, shared with the MCP
// `quality_gate` tool — which used to advertise nine checks, run two, and
// report `not_measured: []`.
include!("quality_gate_suite.rs");

// Comprehensive and serve handlers - extracted for file health (CB-040)
include!("comprehensive.rs");

// Quality check functions - extracted for file health (CB-040)
include!("quality_checks.rs");

// String utilities - extracted for file health (CB-040)
include!("string_utils.rs");

// Entropy quality-gate regression tests (#683 + determinism).
#[cfg(test)]
#[path = "entropy_gate_tests.rs"]
mod entropy_gate_tests;

#[cfg(test)]
mod churn_tests {
    //! PMAT-650: cover churn.rs pure formatting helpers.
    use super::*;
    use crate::models::churn::{ChurnSummary, CodeChurnAnalysis, FileChurnMetrics};
    use jiff::Timestamp;

    fn empty_summary() -> ChurnSummary {
        ChurnSummary {
            total_commits: 0,
            total_files_changed: 0,
            hotspot_files: Vec::new(),
            stable_files: Vec::new(),
            author_contributions: std::collections::BTreeMap::new(),
            mean_churn_score: 0.0,
            variance_churn_score: 0.0,
            stddev_churn_score: 0.0,
        }
    }

    fn empty_analysis() -> CodeChurnAnalysis {
        CodeChurnAnalysis {
            generated_at: Timestamp::now(),
            period_days: 30,
            repository_root: PathBuf::from("/tmp/repo"),
            files: Vec::new(),
            summary: empty_summary(),
        }
    }

    fn metric(rel_path: &str, commits: usize, score: f32) -> FileChurnMetrics {
        FileChurnMetrics {
            path: PathBuf::from(rel_path),
            relative_path: rel_path.to_string(),
            commit_count: commits,
            unique_authors: vec!["alice".to_string()],
            additions: 10,
            deletions: 5,
            churn_score: score,
            last_modified: Timestamp::now(),
            first_seen: Timestamp::now(),
        }
    }

    // --- format_churn_as_json ---

    // --- format_churn_as_csv ---

    #[test]
    fn test_format_churn_as_csv_emits_header_and_rows() {
        let mut a = empty_analysis();
        a.files.push(metric("src/a.rs", 5, 0.7));
        a.files.push(metric("src/b.rs", 3, 0.3));
        let csv = format_churn_as_csv(&a).unwrap();
        assert!(csv.starts_with("file_path,relative_path,commit_count"));
        assert!(csv.contains("src/a.rs,src/a.rs,5,1,10,5,0.700"));
        assert!(csv.contains("src/b.rs,src/b.rs,3,1,10,5,0.300"));
    }

    #[test]
    fn test_format_churn_as_csv_empty_only_header() {
        let a = empty_analysis();
        let csv = format_churn_as_csv(&a).unwrap();
        assert_eq!(csv.lines().count(), 1);
    }

    // --- format_churn_as_summary integration ---

    #[test]
    fn test_format_churn_as_summary_empty_only_header() {
        let a = empty_analysis();
        let s = format_churn_as_summary(&a).unwrap();
        assert!(s.contains("Code Churn Analysis Summary"));
        assert!(s.contains("Period:"));
        assert!(s.contains("Total commits:"));
        assert!(!s.contains("Top Files by Churn"));
        assert!(!s.contains("Hotspot Files"));
        assert!(!s.contains("Stable Files"));
        assert!(!s.contains("Top Contributors"));
    }

    #[test]
    fn test_format_churn_as_summary_with_files_includes_top_files_section() {
        let mut a = empty_analysis();
        a.files.push(metric("src/a.rs", 10, 0.6));
        a.files.push(metric("src/b.rs", 8, 0.4));
        a.files.push(metric("src/c.rs", 5, 0.1));
        let s = format_churn_as_summary(&a).unwrap();
        assert!(s.contains("Top Files by Churn"));
        assert!(s.contains("a.rs"));
        assert!(s.contains("b.rs"));
        assert!(s.contains("c.rs"));
    }

    #[test]
    fn test_format_churn_as_summary_top_files_sorts_by_commit_count_desc() {
        let mut a = empty_analysis();
        a.files.push(metric("src/low.rs", 1, 0.1));
        a.files.push(metric("src/high.rs", 99, 0.9));
        let s = format_churn_as_summary(&a).unwrap();
        let high_pos = s.find("high.rs").unwrap();
        let low_pos = s.find("low.rs").unwrap();
        assert!(
            high_pos < low_pos,
            "high commit count should appear before low"
        );
    }

    #[test]
    fn test_format_churn_as_summary_emits_hotspot_section_when_present() {
        let mut a = empty_analysis();
        a.summary.hotspot_files = vec![PathBuf::from("src/hot.rs")];
        let s = format_churn_as_summary(&a).unwrap();
        assert!(s.contains("Hotspot Files (High Churn)"));
        assert!(s.contains("src/hot.rs"));
    }

    #[test]
    fn test_format_churn_as_summary_emits_stable_section_when_present() {
        let mut a = empty_analysis();
        a.summary.stable_files = vec![PathBuf::from("src/cold.rs")];
        let s = format_churn_as_summary(&a).unwrap();
        assert!(s.contains("Stable Files (Low Churn)"));
        assert!(s.contains("src/cold.rs"));
    }

    #[test]
    fn test_format_churn_as_summary_emits_top_contributors_section() {
        let mut a = empty_analysis();
        a.summary.author_contributions =
            std::collections::BTreeMap::from([("alice".to_string(), 10), ("bob".to_string(), 3)]);
        let s = format_churn_as_summary(&a).unwrap();
        assert!(s.contains("Top Contributors"));
        assert!(s.contains("alice"));
        let alice = s.find("alice").unwrap();
        let bob = s.find("bob").unwrap();
        assert!(alice < bob);
    }

    // --- format_churn_as_markdown integration ---

    #[test]
    fn test_format_churn_as_markdown_full_pipeline() {
        let mut a = empty_analysis();
        a.summary.total_commits = 10;
        a.summary.total_files_changed = 5;
        a.summary.hotspot_files = vec![PathBuf::from("src/hot.rs")];
        a.summary.stable_files = vec![PathBuf::from("src/stable.rs")];
        a.summary
            .author_contributions
            .insert("alice".to_string(), 5);
        a.files.push(metric("src/x.rs", 3, 0.4));
        let md = format_churn_as_markdown(&a).unwrap();
        assert!(md.starts_with("# Code Churn Analysis Report"));
        assert!(md.contains("## Summary Statistics"));
        assert!(md.contains("| Total Commits | 10 |"));
        assert!(md.contains("| Files Changed | 5 |"));
        assert!(md.contains("| Hotspot Files | 1 |"));
        assert!(md.contains("| Stable Files | 1 |"));
        assert!(md.contains("| Contributing Authors | 1 |"));
        assert!(md.contains("## File Churn Details"));
        assert!(md.contains("src/x.rs"));
        assert!(md.contains("## Author Contributions"));
        assert!(md.contains("| alice |"));
        assert!(md.contains("## Recommendations"));
        assert!(md.contains("Review Hotspot Files"));
    }

    #[test]
    fn test_format_churn_as_markdown_empty_skips_optional_sections() {
        let a = empty_analysis();
        let md = format_churn_as_markdown(&a).unwrap();
        assert!(md.contains("## Summary Statistics"));
        assert!(!md.contains("## File Churn Details"));
        assert!(!md.contains("## Author Contributions"));
        assert!(md.contains("## Recommendations"));
    }

    /// CRUX-07 leg c: authors with equal counts rank by name, so the printed
    /// table (and the `take(15)` cut it feeds) is the same on every run.
    #[test]
    fn test_markdown_author_ranking_breaks_ties_on_the_author_name() {
        let mut a = empty_analysis();
        a.summary.author_contributions = std::collections::BTreeMap::from([
            ("zoe".to_string(), 3),
            ("ann".to_string(), 3),
            ("mel".to_string(), 9),
        ]);
        let md = format_churn_as_markdown(&a).expect("markdown rendering must succeed");
        let pos = |name: &str| md.find(name).expect("every author must be listed");
        assert!(pos("mel") < pos("ann"), "a higher count still ranks first");
        assert!(
            pos("ann") < pos("zoe"),
            "equal counts rank by author name, not by hash order"
        );
    }

    // --- format_churn_content dispatcher ---

    // --- apply_churn_file_filtering ---

    // --- write_*_row helpers ---

    #[test]
    fn test_write_commits_row_format() {
        let mut out = String::new();
        write_commits_row(&mut out, 42).unwrap();
        assert_eq!(out.trim(), "| Total Commits | 42 |");
    }

    #[test]
    fn test_write_files_changed_row_format() {
        let mut out = String::new();
        write_files_changed_row(&mut out, 7).unwrap();
        assert_eq!(out.trim(), "| Files Changed | 7 |");
    }

    #[test]
    fn test_write_hotspot_files_row_format() {
        let mut out = String::new();
        write_hotspot_files_row(&mut out, 3).unwrap();
        assert_eq!(out.trim(), "| Hotspot Files | 3 |");
    }

    #[test]
    fn test_write_stable_files_row_format() {
        let mut out = String::new();
        write_stable_files_row(&mut out, 2).unwrap();
        assert_eq!(out.trim(), "| Stable Files | 2 |");
    }

    #[test]
    fn test_write_authors_row_format() {
        let mut out = String::new();
        write_authors_row(&mut out, 5).unwrap();
        assert_eq!(out.trim(), "| Contributing Authors | 5 |");
    }
}
