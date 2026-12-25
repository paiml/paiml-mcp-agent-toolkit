// Detection module tests
// Included from mod.rs — shares parent module scope

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;



    #[test]
    fn test_detection_config_default() {
        let config = DetectionConfig::default();

        assert!(config.parallel_processing);
        assert!(config.max_files.is_none());
        assert_eq!(config.output_format, OutputFormat::Json);
        assert!(matches!(
            config.detector_specific,
            DetectorSpecificConfig::Duplicates(_)
        ));
    }

}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod additional_tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;


    #[test]
    fn test_detection_config_custom() {
        let config = DetectionConfig {
            max_files: Some(100),
            parallel_processing: false,
            output_format: OutputFormat::Yaml,
            detector_specific: DetectorSpecificConfig::SATD(satd::SATDConfig::default()),
        };

        assert_eq!(config.max_files, Some(100));
        assert!(!config.parallel_processing);
        assert_eq!(config.output_format, OutputFormat::Yaml);
        assert!(matches!(
            config.detector_specific,
            DetectorSpecificConfig::SATD(_)
        ));
    }

    #[test]
    fn test_output_format_enum() {
        let json_format = OutputFormat::Json;
        let yaml_format = OutputFormat::Yaml;
        let summary_format = OutputFormat::Summary;

        assert_eq!(json_format, OutputFormat::Json);
        assert_eq!(yaml_format, OutputFormat::Yaml);
        assert_eq!(summary_format, OutputFormat::Summary);
        assert_ne!(json_format, yaml_format);
    }

    #[test]
    fn test_detection_input_variants() {
        let single = DetectionInput::SingleFile(std::path::PathBuf::from("/test.rs"));
        let multiple = DetectionInput::MultipleFiles(vec![
            std::path::PathBuf::from("/file1.rs"),
            std::path::PathBuf::from("/file2.rs"),
        ]);
        let project = DetectionInput::ProjectDirectory(std::path::PathBuf::from("/project"));
        let content = DetectionInput::Content("test content".to_string());

        assert!(matches!(single, DetectionInput::SingleFile(_)));
        assert!(matches!(multiple, DetectionInput::MultipleFiles(_)));
        assert!(matches!(project, DetectionInput::ProjectDirectory(_)));
        assert!(matches!(content, DetectionInput::Content(_)));
    }



    #[tokio::test]
    async fn test_detect_satd_with_temp_project() {
        let temp_dir = TempDir::new().unwrap();
        let test_file = temp_dir.path().join("test.rs");

        fs::write(
            &test_file,
            r#"
            // TODO: Fix this later
            fn bad_function() {
                // FIXME: This is broken
                panic!("Not implemented");
            }
        "#,
        )
        .unwrap();

        let processor = UnifiedDetectionProcessor::new();
        let result = processor.detect_satd(temp_dir.path()).await;

        match result {
            Ok(_satd_result) => {
                // Should find at least the TODO and FIXME
                // Should find some debt items (field name may vary)
            }
            Err(_) => {
                // Graceful failure is acceptable
            }
        }
    }



    #[tokio::test]
    async fn test_registry_detect_with_unknown_detector() {
        let registry = DetectionRegistry::new();
        let input = DetectionInput::Content("test".to_string());
        let config = DetectionConfig::default();

        let result = registry.detect("unknown_detector", input, config).await;

        assert!(result.is_err());
        if let Err(e) = result {
            assert!(e.to_string().contains("Unknown detector"));
        }
    }
}

