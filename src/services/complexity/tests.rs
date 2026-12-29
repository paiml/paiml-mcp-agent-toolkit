#![cfg_attr(coverage_nightly, coverage(off))]
use super::*;

// ===================
// ComplexityMetrics Tests
// ===================

#[test]
fn test_complexity_metrics_new() {
    let metrics = ComplexityMetrics::new(5, 8, 3, 42);
    assert_eq!(metrics.cyclomatic, 5);
    assert_eq!(metrics.cognitive, 8);
    assert_eq!(metrics.nesting_max, 3);
    assert_eq!(metrics.lines, 42);
    assert!(metrics.halstead.is_none());
}

#[test]
fn test_complexity_metrics_default() {
    let default = ComplexityMetrics::default();
    assert_eq!(default.cyclomatic, 0);
    assert_eq!(default.cognitive, 0);
    assert_eq!(default.nesting_max, 0);
    assert_eq!(default.lines, 0);
    assert!(default.halstead.is_none());
}

// ===================
// HalsteadMetrics Tests
// ===================

#[test]
fn test_halstead_metrics_default() {
    let default = HalsteadMetrics::default();
    assert_eq!(default.operators_unique, 0);
    assert_eq!(default.operands_unique, 0);
    assert_eq!(default.volume, 0.0);
}

// ===================
// ComplexityThresholds Tests
// ===================

#[test]
fn test_complexity_thresholds_default() {
    let thresholds = ComplexityThresholds::default();
    assert_eq!(thresholds.cyclomatic_warn, 10);
    assert_eq!(thresholds.cyclomatic_error, 20);
    assert_eq!(thresholds.cognitive_warn, 15);
    assert_eq!(thresholds.cognitive_error, 30);
    assert_eq!(thresholds.nesting_max, 5);
    assert_eq!(thresholds.method_length, 50);
}

// ===================
// ComplexityVisitor Tests
// ===================

// ===================
// compute_complexity_cache_key Tests
// ===================

// ===================
// CyclomaticComplexityRule Tests
// ===================

#[test]
fn test_cyclomatic_complexity_rule_new() {
    let thresholds = ComplexityThresholds::default();
    let rule = CyclomaticComplexityRule::new(&thresholds);

    assert_eq!(rule.warn_threshold, 10);
    assert_eq!(rule.error_threshold, 20);
}

#[test]
fn test_cyclomatic_complexity_rule_evaluate_ok() {
    let thresholds = ComplexityThresholds::default();
    let rule = CyclomaticComplexityRule::new(&thresholds);
    let metrics = ComplexityMetrics::new(5, 5, 2, 20);

    let violation = rule.evaluate(&metrics, "test.rs", 1, Some("test_fn"));
    assert!(violation.is_none());
}

#[test]
fn test_cyclomatic_complexity_rule_evaluate_warning() {
    let thresholds = ComplexityThresholds::default();
    let rule = CyclomaticComplexityRule::new(&thresholds);
    let metrics = ComplexityMetrics::new(15, 5, 2, 20);

    let violation = rule.evaluate(&metrics, "test.rs", 10, Some("complex_fn"));
    assert!(violation.is_some());

    if let Some(Violation::Warning {
        rule: r,
        value,
        threshold,
        ..
    }) = violation
    {
        assert_eq!(r, "cyclomatic-complexity");
        assert_eq!(value, 15);
        assert_eq!(threshold, 10);
    } else {
        panic!("Expected Warning violation");
    }
}

#[test]
fn test_cyclomatic_complexity_rule_evaluate_error() {
    let thresholds = ComplexityThresholds::default();
    let rule = CyclomaticComplexityRule::new(&thresholds);
    let metrics = ComplexityMetrics::new(25, 5, 2, 20);

    let violation = rule.evaluate(&metrics, "test.rs", 10, None);
    assert!(violation.is_some());

    if let Some(Violation::Error {
        rule: r,
        value,
        threshold,
        function,
        ..
    }) = violation
    {
        assert_eq!(r, "cyclomatic-complexity");
        assert_eq!(value, 25);
        assert_eq!(threshold, 20);
        assert!(function.is_none());
    } else {
        panic!("Expected Error violation");
    }
}

// ===================
// CognitiveComplexityRule Tests
// ===================

#[test]
fn test_cognitive_complexity_rule_new() {
    let thresholds = ComplexityThresholds::default();
    let rule = CognitiveComplexityRule::new(&thresholds);

    assert_eq!(rule.warn_threshold, 15);
    assert_eq!(rule.error_threshold, 30);
}

#[test]
fn test_cognitive_complexity_rule_evaluate_ok() {
    let thresholds = ComplexityThresholds::default();
    let rule = CognitiveComplexityRule::new(&thresholds);
    let metrics = ComplexityMetrics::new(5, 10, 2, 20);

    let violation = rule.evaluate(&metrics, "test.rs", 1, Some("simple_fn"));
    assert!(violation.is_none());
}

#[test]
fn test_cognitive_complexity_rule_evaluate_warning() {
    let thresholds = ComplexityThresholds::default();
    let rule = CognitiveComplexityRule::new(&thresholds);
    let metrics = ComplexityMetrics::new(5, 20, 2, 20);

    let violation = rule.evaluate(&metrics, "test.rs", 10, Some("complex_fn"));
    assert!(violation.is_some());

    if let Some(Violation::Warning {
        rule: r,
        value,
        threshold,
        ..
    }) = violation
    {
        assert_eq!(r, "cognitive-complexity");
        assert_eq!(value, 20);
        assert_eq!(threshold, 15);
    } else {
        panic!("Expected Warning violation");
    }
}

#[test]
fn test_cognitive_complexity_rule_evaluate_error() {
    let thresholds = ComplexityThresholds::default();
    let rule = CognitiveComplexityRule::new(&thresholds);
    let metrics = ComplexityMetrics::new(5, 35, 2, 20);

    let violation = rule.evaluate(&metrics, "test.rs", 10, None);
    assert!(violation.is_some());

    if let Some(Violation::Error {
        rule: r,
        value,
        threshold,
        ..
    }) = violation
    {
        assert_eq!(r, "cognitive-complexity");
        assert_eq!(value, 35);
        assert_eq!(threshold, 30);
    } else {
        panic!("Expected Error violation");
    }
}

// ===================
// Struct Construction Tests
// ===================

fn check_function_complexity(name: &str, line_end: u32, text: u16, expected_line_end: u32) {
    let fc = FunctionComplexity {
        name: name.to_string(),
        line_start: 10,
        line_end,
        metrics: ComplexityMetrics::new(3, 4, 2, text),
    };

    assert_eq!(fc.name, name);
    assert_eq!(fc.line_start, 10);
    assert_eq!(fc.line_end, expected_line_end);
    assert_eq!(fc.metrics.cyclomatic, 3);
}

#[test]
fn test_function_complexity_struct() {
    check_function_complexity("test_fn", 25, 15, 25);
}

#[test]
fn test_function_complexity_creation() {
    check_function_complexity("test_function", 20, 11, 20);
}

#[test]
fn test_class_complexity_struct() {
    let cc = ClassComplexity {
        name: "TestClass".to_string(),
        line_start: 1,
        line_end: 100,
        metrics: ComplexityMetrics::new(10, 15, 4, 80),
        methods: vec![],
    };

    assert_eq!(cc.name, "TestClass");
    assert!(cc.methods.is_empty());
}

#[test]
fn test_file_complexity_metrics_struct() {
    let fcm = FileComplexityMetrics {
        path: "src/test.rs".to_string(),
        total_complexity: ComplexityMetrics::new(5, 8, 3, 50),
        functions: vec![],
        classes: vec![],
    };

    assert_eq!(fcm.path, "src/test.rs");
    assert_eq!(fcm.total_complexity.cyclomatic, 5);
}

#[test]
fn test_complexity_hotspot_struct() {
    let hotspot = ComplexityHotspot {
        file: "src/complex.rs".to_string(),
        function: Some("complex_fn".to_string()),
        line: 42,
        complexity: 25,
        complexity_type: "cyclomatic".to_string(),
    };

    assert_eq!(hotspot.file, "src/complex.rs");
    assert_eq!(hotspot.complexity, 25);
}

#[test]
fn test_complexity_summary_default() {
    let summary = ComplexitySummary::default();
    assert_eq!(summary.total_files, 0);
    assert_eq!(summary.total_functions, 0);
    assert_eq!(summary.median_cyclomatic, 0.0);
}

#[test]
fn test_complexity_report_struct() {
    let report = ComplexityReport {
        summary: ComplexitySummary::default(),
        violations: vec![],
        hotspots: vec![],
        files: vec![],
    };

    assert!(report.violations.is_empty());
    assert!(report.hotspots.is_empty());
}

// ===================
// format_as_sarif Tests
// ===================

#[test]
fn test_format_as_sarif_empty_report() {
    let report = ComplexityReport {
        summary: ComplexitySummary::default(),
        violations: vec![],
        hotspots: vec![],
        files: vec![],
    };

    let sarif = format_as_sarif(&report).unwrap();
    assert!(sarif.contains("\"version\": \"2.1.0\""));
    assert!(sarif.contains("pmat"));
}

#[test]
fn test_format_as_sarif_with_warning() {
    let report = ComplexityReport {
        summary: ComplexitySummary::default(),
        violations: vec![Violation::Warning {
            rule: "cyclomatic-complexity".to_string(),
            message: "Too complex".to_string(),
            value: 15,
            threshold: 10,
            file: "test.rs".to_string(),
            line: 42,
            function: Some("complex_fn".to_string()),
        }],
        hotspots: vec![],
        files: vec![],
    };

    let sarif = format_as_sarif(&report).unwrap();
    assert!(sarif.contains("cyclomatic-complexity"));
    assert!(sarif.contains("warning"));
    assert!(sarif.contains("test.rs"));
}

#[test]
fn test_format_as_sarif_with_error() {
    let report = ComplexityReport {
        summary: ComplexitySummary::default(),
        violations: vec![Violation::Error {
            rule: "cognitive-complexity".to_string(),
            message: "Very complex".to_string(),
            value: 35,
            threshold: 30,
            file: "complex.rs".to_string(),
            line: 100,
            function: None,
        }],
        hotspots: vec![],
        files: vec![],
    };

    let sarif = format_as_sarif(&report).unwrap();
    assert!(sarif.contains("cognitive-complexity"));
    assert!(sarif.contains("error"));
    assert!(sarif.contains("complex.rs"));
}

// ===================
// technical_debt_hours sign (#719)
// ===================

/// A project with no complexity violations has *zero* debt, not negative debt.
///
/// `Iterator::sum::<f32>()` seeds with `-0.0`, so the previous implementation
/// serialized `"technical_debt_hours": -0.0` for every clean project — including
/// an empty directory. This asserts the sign, which is what the JSON consumer
/// and the `{:.1} hours` renderer actually see.
#[test]
fn test_technical_debt_is_positive_zero_when_there_are_no_violations() {
    let debt = analysis::calculate_technical_debt(&[]);

    assert_eq!(debt, 0.0);
    assert!(
        !debt.is_sign_negative(),
        "no violations must yield +0.0, got {debt:?} (renders as -0.0 in JSON)"
    );
    assert_eq!(format!("{:?}", f64::from(debt)), "0.0");
}

/// The seed change must not perturb a real, non-empty sum.
#[test]
fn test_technical_debt_still_sums_violations() {
    let violations = vec![
        Violation::Error {
            rule: "cyclomatic-complexity".to_string(),
            message: "too complex".to_string(),
            value: 30,
            threshold: 20,
            file: "a.rs".to_string(),
            line: 1,
            function: None,
        },
        Violation::Warning {
            rule: "cognitive-complexity".to_string(),
            message: "getting complex".to_string(),
            value: 14,
            threshold: 10,
            file: "b.rs".to_string(),
            line: 2,
            function: None,
        },
    ];

    // (30-20)*30 + (14-10)*15 = 300 + 60 = 360 minutes = 6 hours
    assert!((analysis::calculate_technical_debt(&violations) - 6.0).abs() < f32::EPSILON);
}
