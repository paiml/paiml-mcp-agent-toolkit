// Toyota Way: Comprehensive Integration Tests for Unified Detection Framework
//
// This test suite validates the end-to-end functionality of our unified detection
// framework, ensuring all detectors work correctly through the common interface.

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod unified_detection_integration_tests {
    use super::super::{
        duplicates::DuplicateDetector, polyglot::PolyglotDetector, satd::SATDDetector,
        DetectionConfig, DetectionInput, DetectionOutput, Detector, UnifiedDetectionProcessor,
    };
    use std::fs;
    use tempfile::TempDir;

    /// Type alias for boxed detector trait objects
    type BoxedDetector = Box<
        dyn Detector<Input = DetectionInput, Output = DetectionOutput, Config = DetectionConfig>,
    >;

    /// Test that all unified detectors can be created successfully
    #[test]
    fn test_all_detectors_creation() {
        let _duplicate = DuplicateDetector::new();
        let _satd = SATDDetector::new();
        let _polyglot = PolyglotDetector::new();
        let _processor = UnifiedDetectionProcessor::new();

        // All unified detectors created successfully
    }

    /// Test error handling with invalid inputs
    #[tokio::test]
    async fn test_error_handling() {
        let processor = UnifiedDetectionProcessor::new();

        // Test with non-existent directory
        let non_existent = std::path::PathBuf::from("/this/does/not/exist");

        let result = processor.detect_satd(&non_existent).await;

        // Should either succeed (with empty results) or fail gracefully
        match result {
            Ok(report) => {
                println!(
                    "Graceful handling of non-existent directory: {} files",
                    report.total_files_analyzed
                );
                assert_eq!(
                    report.total_files_analyzed, 0,
                    "Should analyze 0 files for non-existent directory"
                );
            }
            Err(e) => {
                println!("Graceful error for non-existent directory: {}", e);
                assert!(!e.to_string().is_empty(), "Error should have description");
            }
        }
    }

    /// Test detection consistency - same input should produce same output
    #[tokio::test]
    async fn test_detection_consistency() {
        let temp_dir = TempDir::new().unwrap();
        let test_file = temp_dir.path().join("consistency_test.rs");

        fs::write(
            &test_file,
            r#"
            fn consistent_function() -> i32 {
                // TODO: Make this more efficient
                let mut sum = 0;
                for i in 0..100 {
                    sum += i;
                }
                sum
            }
        "#,
        )
        .unwrap();

        let processor = UnifiedDetectionProcessor::new();

        // Run SATD detection twice
        let result1 = processor.detect_satd(temp_dir.path()).await;
        let result2 = processor.detect_satd(temp_dir.path()).await;

        // Results should be consistent (both succeed or both fail)
        match (result1, result2) {
            (Ok(r1), Ok(r2)) => {
                assert_eq!(
                    r1.total_files_analyzed, r2.total_files_analyzed,
                    "File count should be consistent"
                );
                // Consistent successful results
            }
            (Err(_), Err(_)) => {
                // Consistent error results
            }
            _ => panic!("Inconsistent results between detection runs"),
        }
    }
}
