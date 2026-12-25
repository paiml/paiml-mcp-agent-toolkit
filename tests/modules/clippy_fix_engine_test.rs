//! TDD Tests for Automated Clippy Fix Engine
//!
//! Following A+ code standards: ALL functions ≤10 complexity
//! Test-first development per Toyota Way principles

use pmat::services::clippy_fix::{
    ClippyDiagnostic, ClippyFixEngine, ConfidenceLevel, DiagnosticLevel,
};
use std::path::PathBuf;

#[tokio::test]
async fn test_parse_clippy_json_output() {
    // Given: Raw clippy JSON output
    let clippy_json = r#"{
        "reason": "compiler-message",
        "message": {
            "code": {"code": "clippy::needless_return"},
            "level": "warning",
            "message": "unneeded `return` statement",
            "spans": [{
                "file_name": "src/main.rs",
                "line_start": 10,
                "line_end": 10,
                "column_start": 5,
                "column_end": 15
            }]
        }
    }"#;

    // When: Parsing the diagnostic
    let diagnostic = ClippyDiagnostic::from_json(clippy_json).unwrap();

    // Then: Diagnostic is correctly parsed
    assert_eq!(diagnostic.code, "clippy::needless_return");
    assert_eq!(diagnostic.level, DiagnosticLevel::Warning);
    assert_eq!(diagnostic.line_start, 10);
}

#[tokio::test]
async fn test_confidence_scoring_for_safe_fixes() {
    // Given: A simple needless_return diagnostic
    let diagnostic = ClippyDiagnostic {
        code: "clippy::needless_return".to_string(),
        level: DiagnosticLevel::Warning,
        message: "unneeded `return` statement".to_string(),
        file: PathBuf::from("src/main.rs"),
        line_start: 10,
        line_end: 10,
        column_start: 5,
        column_end: 15,
        suggestion: Some("remove `return`".to_string()),
    };

    // When: Calculating confidence score
    let engine = ClippyFixEngine::new();
    let confidence = engine.calculate_confidence(&diagnostic);

    // Then: High confidence for safe fix
    assert_eq!(confidence, ConfidenceLevel::High);
}

#[tokio::test]
async fn test_confidence_scoring_for_risky_fixes() {
    // Given: A complex lifetime-related diagnostic
    let diagnostic = ClippyDiagnostic {
        code: "clippy::needless_lifetimes".to_string(),
        level: DiagnosticLevel::Warning,
        message: "explicit lifetimes given in parameter types".to_string(),
        file: PathBuf::from("src/lib.rs"),
        line_start: 50,
        line_end: 55,
        column_start: 1,
        column_end: 80,
        suggestion: None,
    };

    // When: Calculating confidence score
    let engine = ClippyFixEngine::new();
    let confidence = engine.calculate_confidence(&diagnostic);

    // Then: Low confidence for risky fix
    assert_eq!(confidence, ConfidenceLevel::Low);
}
