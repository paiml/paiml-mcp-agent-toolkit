use super::*;
use crate::modules::analyzer::Metrics;
use crate::modules::validator::{Severity, Thresholds, Violation};

// ========================================
// Thresholds Tests (imported from validator)
// ========================================

#[test]
fn test_thresholds_default() {
    let thresholds = Thresholds::default();
    assert_eq!(thresholds.max_complexity, 10);
    assert_eq!(thresholds.max_functions, 50);
    assert_eq!(thresholds.max_lines, 500);
    assert!((thresholds.min_test_coverage - 0.8).abs() < f64::EPSILON);
}

fn check_thresholds(
    max_complexity: u32,
    max_functions: usize,
    max_lines: usize,
    min_test_coverage: f64,
) {
    let thresholds = Thresholds {
        max_complexity,
        max_functions,
        max_lines,
        min_test_coverage,
    };
    assert_eq!(thresholds.max_complexity, max_complexity);
    assert_eq!(thresholds.max_functions, max_functions);
    assert_eq!(thresholds.max_lines, max_lines);
    assert!((thresholds.min_test_coverage - min_test_coverage).abs() < f64::EPSILON);
}

#[test]
fn test_thresholds_custom() {
    check_thresholds(20, 100, 1000, 0.9);
}

#[test]
fn test_thresholds_zero_values() {
    check_thresholds(0, 0, 0, 0.0);
}

#[test]
fn test_thresholds_max_values() {
    let thresholds = Thresholds {
        max_complexity: u32::MAX,
        max_functions: usize::MAX,
        max_lines: usize::MAX,
        min_test_coverage: 1.0,
    };
    assert_eq!(thresholds.max_complexity, u32::MAX);
    assert_eq!(thresholds.max_functions, usize::MAX);
    assert_eq!(thresholds.max_lines, usize::MAX);
    assert!((thresholds.min_test_coverage - 1.0).abs() < f64::EPSILON);
}

#[test]
fn test_thresholds_serialization_roundtrip() {
    let thresholds = Thresholds {
        max_complexity: 15,
        max_functions: 30,
        max_lines: 300,
        min_test_coverage: 0.85,
    };
    let serialized = serde_json::to_string(&thresholds).expect("serialization should succeed");
    let deserialized: Thresholds =
        serde_json::from_str(&serialized).expect("deserialization should succeed");
    assert_eq!(thresholds.max_complexity, deserialized.max_complexity);
    assert_eq!(thresholds.max_functions, deserialized.max_functions);
    assert_eq!(thresholds.max_lines, deserialized.max_lines);
    assert!((thresholds.min_test_coverage - deserialized.min_test_coverage).abs() < f64::EPSILON);
}

#[test]
fn test_thresholds_clone() {
    let thresholds = Thresholds {
        max_complexity: 25,
        max_functions: 75,
        max_lines: 750,
        min_test_coverage: 0.7,
    };
    let cloned = thresholds.clone();
    assert_eq!(thresholds.max_complexity, cloned.max_complexity);
    assert_eq!(thresholds.max_functions, cloned.max_functions);
    assert_eq!(thresholds.max_lines, cloned.max_lines);
    assert!((thresholds.min_test_coverage - cloned.min_test_coverage).abs() < f64::EPSILON);
}

// ========================================
// Metrics Tests
// ========================================

#[test]
fn test_metrics_clone() {
    let metrics = Metrics {
        complexity: 10,
        lines_of_code: 200,
        functions: 5,
        classes: 3,
        imports: 8,
    };
    let cloned = metrics.clone();
    assert_eq!(metrics.complexity, cloned.complexity);
    assert_eq!(metrics.lines_of_code, cloned.lines_of_code);
    assert_eq!(metrics.functions, cloned.functions);
    assert_eq!(metrics.classes, cloned.classes);
    assert_eq!(metrics.imports, cloned.imports);
}

#[test]
fn test_metrics_serialization_roundtrip() {
    let metrics = Metrics {
        complexity: 12,
        lines_of_code: 350,
        functions: 20,
        classes: 5,
        imports: 15,
    };
    let serialized = serde_json::to_string(&metrics).expect("serialization should succeed");
    let deserialized: Metrics =
        serde_json::from_str(&serialized).expect("deserialization should succeed");
    assert_eq!(metrics.complexity, deserialized.complexity);
    assert_eq!(metrics.lines_of_code, deserialized.lines_of_code);
    assert_eq!(metrics.functions, deserialized.functions);
    assert_eq!(metrics.classes, deserialized.classes);
    assert_eq!(metrics.imports, deserialized.imports);
}

#[test]
fn test_agent_error_processing_failed() {
    let error = AgentError::ProcessingFailed("syntax error".to_string());
    let error_string = format!("{}", error);
    assert!(error_string.contains("processing"));
    assert!(error_string.contains("syntax error"));
}

// ========================================
// Violation Tests
// ========================================

#[test]
fn test_violation_with_location() {
    let violation = Violation {
        rule: "complexity".to_string(),
        severity: Severity::Error,
        message: "Function too complex".to_string(),
        location: Some("src/lib.rs:42".to_string()),
    };
    assert_eq!(violation.rule, "complexity");
    assert_eq!(violation.severity, Severity::Error);
    assert!(violation.location.is_some());
    assert_eq!(violation.location.as_ref().unwrap(), "src/lib.rs:42");
}

#[test]
fn test_violation_without_location() {
    let violation = Violation {
        rule: "lines".to_string(),
        severity: Severity::Info,
        message: "File has many lines".to_string(),
        location: None,
    };
    assert_eq!(violation.rule, "lines");
    assert_eq!(violation.severity, Severity::Info);
    assert!(violation.location.is_none());
}

#[test]
fn test_severity_equality() {
    assert_eq!(Severity::Error, Severity::Error);
    assert_eq!(Severity::Warning, Severity::Warning);
    assert_eq!(Severity::Info, Severity::Info);
    assert_ne!(Severity::Error, Severity::Warning);
    assert_ne!(Severity::Warning, Severity::Info);
}
