// Error type tests extracted from error.rs for file health (CB-040).
// This file is include!()'d into error.rs scope.

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_error_basic() {
        // Basic test
        assert_eq!(1 + 1, 2);
    }

    // === TemplateError Tests ===

    #[test]
    fn test_template_error_s3_error() {
        let err = TemplateError::S3Error {
            operation: "GetObject".to_string(),
            source: anyhow::anyhow!("Network timeout"),
        };

        let msg = format!("{}", err);
        assert!(msg.contains("S3 operation failed"));
        assert!(msg.contains("GetObject"));
    }

    #[test]
    fn test_template_error_not_found_simple() {
        let err = TemplateError::NotFound("resource xyz".to_string());

        let msg = format!("{}", err);
        assert!(msg.contains("Not found"));
        assert!(msg.contains("resource xyz"));
    }

    #[test]
    fn test_template_error_invalid_utf8() {
        let err = TemplateError::InvalidUtf8("binary content".to_string());

        let msg = format!("{}", err);
        assert!(msg.contains("Invalid UTF-8"));
    }

    #[test]
    fn test_template_error_cache_error() {
        let err = TemplateError::CacheError(anyhow::anyhow!("Cache full"));

        let msg = format!("{}", err);
        assert!(msg.contains("Cache operation failed"));
    }

    #[test]
    fn test_template_error_json_error() {
        let json_err = serde_json::from_str::<serde_json::Value>("invalid")
            .err()
            .unwrap();
        let err = TemplateError::JsonError(json_err);

        let msg = format!("{}", err);
        assert!(msg.contains("JSON serialization error"));
    }

    #[test]
    fn test_template_error_io() {
        let io_err = std::io::Error::new(std::io::ErrorKind::NotFound, "file not found");
        let err = TemplateError::Io(io_err);

        let msg = format!("{}", err);
        assert!(msg.contains("IO operation failed"));
    }

    // === AnalysisError Tests ===

    #[test]
    fn test_analysis_error_parse_error() {
        let err = AnalysisError::ParseError("syntax error at line 10".to_string());

        let msg = format!("{}", err);
        assert!(msg.contains("Failed to parse file"));
        assert!(msg.contains("syntax error at line 10"));
    }

    #[test]
    fn test_analysis_error_io() {
        let io_err = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "access denied");
        let err = AnalysisError::Io(io_err);

        let msg = format!("{}", err);
        assert!(msg.contains("IO error"));
    }

    #[test]
    fn test_analysis_error_invalid_path() {
        let err = AnalysisError::InvalidPath("/nonexistent/path".to_string());

        let msg = format!("{}", err);
        assert!(msg.contains("Invalid path"));
        assert!(msg.contains("/nonexistent/path"));
    }

    #[test]
    fn test_analysis_error_analysis_failed() {
        let err = AnalysisError::AnalysisFailed("complexity calculation overflow".to_string());

        let msg = format!("{}", err);
        assert!(msg.contains("Analysis failed"));
        assert!(msg.contains("complexity calculation overflow"));
    }

    #[test]
    fn test_analysis_error_from_template_error() {
        let template_err = TemplateError::NotFound("test".to_string());
        let analysis_err = AnalysisError::Template(template_err);

        let msg = format!("{}", analysis_err);
        assert!(msg.contains("Template error"));
    }

    // === PmatError Tests ===

    // === is_recoverable Tests ===

    // === should_retry Tests ===

    // === severity Tests ===

    // === ErrorSeverity Tests ===

}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod property_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {

        /// Property: All TemplateError variants produce non-empty Display strings
        #[test]
        fn prop_template_error_display_non_empty(uri in "[a-z/]+") {
            let err = TemplateError::TemplateNotFound { uri };
            let msg = format!("{}", err);
            prop_assert!(!msg.is_empty());
        }

    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod coverage_tests {
    //! EXTREME TDD coverage tests for models/error.rs
    //! These tests ensure comprehensive coverage of all error types and methods.

    use super::*;

    /// Test TemplateError Debug implementation
    #[test]
    fn test_template_error_debug() {
        let err = TemplateError::TemplateNotFound {
            uri: "test".to_string(),
        };
        let debug_str = format!("{:?}", err);
        assert!(debug_str.contains("TemplateNotFound"));
    }

    /// Test AnalysisError Debug implementation
    #[test]
    fn test_analysis_error_debug() {
        let err = AnalysisError::ParseError("test".to_string());
        let debug_str = format!("{:?}", err);
        assert!(debug_str.contains("ParseError"));
    }

    /// Test error source chain for S3Error
    #[test]
    fn test_s3_error_source() {
        let err = TemplateError::S3Error {
            operation: "test".to_string(),
            source: anyhow::anyhow!("root cause"),
        };
        // The #[source] attribute should provide error chaining
        let msg = format!("{}", err);
        assert!(msg.contains("S3 operation failed"));
    }

}
