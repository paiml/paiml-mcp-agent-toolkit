#![cfg_attr(coverage_nightly, coverage(off))]
//! Tests for output formatting (text, JSON, JUnit) and calculate_summary with defects

use super::handler::calculate_summary;
use super::output::text_report;
use super::types::DefectReport;
use crate::services::defect_detector::{DefectInstance, DefectPattern, Severity};
use std::path::PathBuf;

// =========================================================================
// calculate_summary with defects
// =========================================================================

#[test]
fn test_calculate_summary_with_defects() {
    let files = [
        PathBuf::from("a.rs"),
        PathBuf::from("b.rs"),
        PathBuf::from("c.rs"),
    ];

    let defects = vec![
        DefectPattern {
            id: "CRIT-001".to_string(),
            name: "Critical defect".to_string(),
            severity: Severity::Critical,
            fix_recommendation: "Fix".to_string(),
            bad_example: "bad".to_string(),
            good_example: "good".to_string(),
            evidence_description: "Evidence".to_string(),
            evidence_url: None,
            instances: vec![
                DefectInstance {
                    file: "a.rs".to_string(),
                    line: 1,
                    column: 1,
                    code_snippet: "bad".to_string(),
                },
                DefectInstance {
                    file: "a.rs".to_string(),
                    line: 2,
                    column: 1,
                    code_snippet: "bad".to_string(),
                },
            ],
        },
        DefectPattern {
            id: "HIGH-001".to_string(),
            name: "High defect".to_string(),
            severity: Severity::High,
            fix_recommendation: "Fix".to_string(),
            bad_example: "bad".to_string(),
            good_example: "good".to_string(),
            evidence_description: "Evidence".to_string(),
            evidence_url: None,
            instances: vec![DefectInstance {
                file: "b.rs".to_string(),
                line: 1,
                column: 1,
                code_snippet: "bad".to_string(),
            }],
        },
        DefectPattern {
            id: "MED-001".to_string(),
            name: "Medium defect".to_string(),
            severity: Severity::Medium,
            fix_recommendation: "Fix".to_string(),
            bad_example: "bad".to_string(),
            good_example: "good".to_string(),
            evidence_description: "Evidence".to_string(),
            evidence_url: None,
            instances: vec![
                DefectInstance {
                    file: "c.rs".to_string(),
                    line: 1,
                    column: 1,
                    code_snippet: "bad".to_string(),
                },
                DefectInstance {
                    file: "c.rs".to_string(),
                    line: 2,
                    column: 1,
                    code_snippet: "bad".to_string(),
                },
                DefectInstance {
                    file: "c.rs".to_string(),
                    line: 3,
                    column: 1,
                    code_snippet: "bad".to_string(),
                },
            ],
        },
        DefectPattern {
            id: "LOW-001".to_string(),
            name: "Low defect".to_string(),
            severity: Severity::Low,
            fix_recommendation: "Fix".to_string(),
            bad_example: "bad".to_string(),
            good_example: "good".to_string(),
            evidence_description: "Evidence".to_string(),
            evidence_url: None,
            instances: vec![DefectInstance {
                file: "a.rs".to_string(),
                line: 10,
                column: 1,
                code_snippet: "bad".to_string(),
            }],
        },
    ];

    let summary = calculate_summary(files.len(), &defects);

    assert_eq!(summary.total_files_scanned, 3);
    assert_eq!(summary.files_with_defects, 3);
    assert_eq!(summary.total_defects, 7); // 2 + 1 + 3 + 1
    assert_eq!(summary.by_severity.critical, 2);
    assert_eq!(summary.by_severity.high, 1);
    assert_eq!(summary.by_severity.medium, 3);
    assert_eq!(summary.by_severity.low, 1);
}

// =========================================================================
// print_text_report tests
// =========================================================================

// =========================================================================
// print_json_report tests
// =========================================================================

// =========================================================================
// print_junit_report tests
// =========================================================================

// =========================================================================
// print_defect_pattern boundary tests (via print_text_report)
// =========================================================================

// =========================================================================
// Round-5 dogfood regression: the summary must describe the list it heads
// =========================================================================

fn one_defect(severity: Severity, file: &str) -> DefectPattern {
    DefectPattern {
        id: format!("X-{file}"),
        name: "defect".to_string(),
        severity,
        fix_recommendation: "Fix".to_string(),
        bad_example: "bad".to_string(),
        good_example: "good".to_string(),
        evidence_description: "Evidence".to_string(),
        evidence_url: None,
        instances: vec![DefectInstance {
            file: file.to_string(),
            line: 1,
            column: 1,
            code_snippet: "bad".to_string(),
        }],
    }
}

/// `analyze defects --severity low --format json` on this repo printed
/// `files_with_defects: 22` next to `total_defects: 0` and an empty `defects`
/// array: the count was tallied while scanning, BEFORE the severity filter ran,
/// and nothing recomputed it afterwards. `calculate_summary` now derives the
/// count from the defects it is given, so a summary cannot outlive its list.
#[test]
fn files_with_defects_is_zero_once_the_severity_filter_empties_the_list() {
    let files = [PathBuf::from("a.rs"), PathBuf::from("b.rs")];
    let scanned = vec![
        one_defect(Severity::Critical, "a.rs"),
        one_defect(Severity::High, "b.rs"),
    ];

    // What `--severity low` does to the scan results.
    let reported: Vec<DefectPattern> = scanned
        .into_iter()
        .filter(|d| d.severity == Severity::Low)
        .collect();

    let summary = calculate_summary(files.len(), &reported);

    assert_eq!(summary.total_defects, 0);
    assert_eq!(
        summary.files_with_defects, 0,
        "no defect is reported, so no file can have one"
    );
    assert_eq!(summary.total_files_scanned, 2, "the scan still happened");
}

/// The same derivation must not double-count a file that several patterns hit.
#[test]
fn files_with_defects_counts_distinct_files_not_patterns() {
    let files = [PathBuf::from("a.rs")];
    let reported = vec![
        one_defect(Severity::Critical, "a.rs"),
        one_defect(Severity::Low, "a.rs"),
    ];

    let summary = calculate_summary(files.len(), &reported);

    assert_eq!(summary.total_defects, 2);
    assert_eq!(summary.files_with_defects, 1);
}

// =========================================================================
// text_report
// =========================================================================

/// The text report on one defect of `severity` with `places` places.
fn text_of(severity: Severity, places: usize) -> String {
    let defects = vec![DefectPattern {
        id: "D-001".to_string(),
        name: "A defect".to_string(),
        severity,
        fix_recommendation: "Fix it".to_string(),
        bad_example: "bad()".to_string(),
        good_example: "good()".to_string(),
        evidence_description: "Seen in production".to_string(),
        evidence_url: None,
        instances: (0..places)
            .map(|i| DefectInstance {
                file: format!("src/file{i}.rs"),
                line: i + 1,
                column: 1,
                code_snippet: "bad()".to_string(),
            })
            .collect(),
    }];
    text_report(&DefectReport {
        summary: calculate_summary(places, &defects),
        defects,
        exit_code: 0,
        has_critical_defects: false,
    })
}

#[test]
fn the_text_report_lists_ten_places_and_counts_the_rest() {
    let ten = text_of(Severity::Critical, 10);
    assert!(ten.contains("src/file9.rs"), "{ten}");
    assert!(!ten.contains("more)"), "{ten}");
    let fifteen = text_of(Severity::Critical, 15);
    assert!(fifteen.contains("src/file9.rs"), "{fifteen}");
    assert!(!fifteen.contains("src/file10.rs"), "{fifteen}");
    assert!(fifteen.contains("(5 more)"), "{fifteen}");
}

#[test]
fn the_text_report_names_the_fix_and_the_evidence_of_each_severity() {
    for severity in [Severity::Critical, Severity::High, Severity::Medium] {
        let text = text_of(severity, 1);
        for part in ["D-001", "A defect", "Fix it", "Seen in production"] {
            assert!(text.contains(part), "{part} is missing: {text}");
        }
    }
}
