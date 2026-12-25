// ==================== Severity Tests ====================

#[test]
fn test_severity_ordering() {
    assert!(Severity::Low < Severity::Medium);
    assert!(Severity::Medium < Severity::High);
    assert!(Severity::High < Severity::Critical);
}

#[test]
fn test_severity_equality() {
    assert_eq!(Severity::Low, Severity::Low);
    assert_ne!(Severity::Low, Severity::Critical);
}

#[test]
fn test_severity_serialization() {
    for severity in [
        Severity::Low,
        Severity::Medium,
        Severity::High,
        Severity::Critical,
    ] {
        let json = serde_json::to_string(&severity).unwrap();
        let parsed: Severity = serde_json::from_str(&json).unwrap();
        assert_eq!(severity, parsed);
    }
}

// ==================== AndonStatus Tests ====================

// ==================== TrendDirection Tests ====================

// ==================== SourceLocation Tests ====================

// ==================== FixSuggestion Tests ====================

// ==================== Finding Tests ====================

// ==================== FindingCluster Tests ====================

// ==================== CodeCommunity Tests ====================

// ==================== AnomalyPoint Tests ====================

// ==================== MetricTrend Tests ====================

// ==================== OutputFormat Tests ====================

#[test]
fn test_output_format_default() {
    let format = OutputFormat::default();
    assert_eq!(format, OutputFormat::Table);
}

#[test]
fn test_output_format_serialization() {
    for format in [
        OutputFormat::Text,
        OutputFormat::Json,
        OutputFormat::Markdown,
    ] {
        let json = serde_json::to_string(&format).unwrap();
        let parsed: OutputFormat = serde_json::from_str(&json).unwrap();
        assert_eq!(format, parsed);
    }
}

// ==================== ColorMode Tests ====================

// ==================== ReportConfig Tests ====================

// ==================== RichReport Tests ====================
