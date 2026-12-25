// Unit tests and property tests for DeepContextConfig

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {     use super::*;

    // === DeepContextConfig Default Tests ===

    #[test]
    fn test_default_config() {
        let config = DeepContextConfig::default();

        assert!(config.entry_points.is_empty());
        assert!((config.dead_code_threshold - 0.15).abs() < f64::EPSILON);
        assert!(!config.include_tests);
        assert!(!config.include_benches);
        assert!(config.cross_language_detection);
    }


    // === ComplexityThresholds Tests ===

    #[test]
    fn test_complexity_thresholds_default() {
        let thresholds = ComplexityThresholds::default();

        assert_eq!(thresholds.cyclomatic_warning, 10);
        assert_eq!(thresholds.cyclomatic_error, 20);
        assert_eq!(thresholds.cognitive_warning, 15);
        assert_eq!(thresholds.cognitive_error, 30);
    }

    #[test]
    fn test_complexity_thresholds_custom() {
        let thresholds = ComplexityThresholds {
            cyclomatic_warning: 5,
            cyclomatic_error: 15,
            cognitive_warning: 8,
            cognitive_error: 20,
        };

        assert_eq!(thresholds.cyclomatic_warning, 5);
        assert_eq!(thresholds.cyclomatic_error, 15);
        assert_eq!(thresholds.cognitive_warning, 8);
        assert_eq!(thresholds.cognitive_error, 20);
    }

    #[test]
    fn test_complexity_thresholds_clone() {
        let thresholds = ComplexityThresholds::default();
        let cloned = thresholds.clone();

        assert_eq!(cloned.cyclomatic_warning, thresholds.cyclomatic_warning);
        assert_eq!(cloned.cyclomatic_error, thresholds.cyclomatic_error);
    }

    #[test]
    fn test_complexity_thresholds_debug() {
        let thresholds = ComplexityThresholds::default();
        let debug = format!("{:?}", thresholds);

        assert!(debug.contains("ComplexityThresholds"));
        assert!(debug.contains("cyclomatic_warning: 10"));
    }

    // === Entry Point Validation Tests ===





    // === Threshold Validation Tests ===





    // === Entry Point Detection Tests ===



    // === Merge With Detected Tests ===



    // === Serialization Tests ===

    #[test]
    fn test_config_serialization() {
        let config = DeepContextConfig {
            entry_points: vec!["main".to_string(), "lib".to_string()],
            dead_code_threshold: 0.1,
            complexity_thresholds: ComplexityThresholds {
                cyclomatic_warning: 8,
                cyclomatic_error: 15,
                cognitive_warning: 12,
                cognitive_error: 25,
            },
            include_tests: true,
            include_benches: false,
            cross_language_detection: true,
        };

        let toml_str = toml::to_string(&config).unwrap();
        let deserialized: DeepContextConfig = toml::from_str(&toml_str).unwrap();

        assert_eq!(config.entry_points, deserialized.entry_points);
        assert_eq!(config.dead_code_threshold, deserialized.dead_code_threshold);
        assert_eq!(config.include_tests, deserialized.include_tests);
    }

    #[test]
    fn test_config_deserialization_with_defaults() {
        let toml_str = r#"
entry_points = ["main"]
"#;
        let config: DeepContextConfig = toml::from_str(toml_str).unwrap();

        assert_eq!(config.entry_points, vec!["main"]);
        assert!((config.dead_code_threshold - 0.15).abs() < f64::EPSILON);
        assert_eq!(config.complexity_thresholds.cyclomatic_warning, 10);
        assert_eq!(config.complexity_thresholds.cyclomatic_error, 20);
    }

    #[test]
    fn test_config_json_serialization() {
        let config = DeepContextConfig::default();
        let json = serde_json::to_string(&config).unwrap();
        let deserialized: DeepContextConfig = serde_json::from_str(&json).unwrap();

        assert_eq!(config.dead_code_threshold, deserialized.dead_code_threshold);
    }

    // === File Operations Tests ===





    // === Clone and Debug Tests ===

    #[test]
    fn test_deep_context_config_clone() {
        let config = DeepContextConfig {
            entry_points: vec!["main".to_string()],
            dead_code_threshold: 0.3,
            include_tests: true,
            ..Default::default()
        };
        let cloned = config.clone();

        assert_eq!(cloned.entry_points, config.entry_points);
        assert_eq!(cloned.dead_code_threshold, config.dead_code_threshold);
        assert_eq!(cloned.include_tests, config.include_tests);
    }

    #[test]
    fn test_deep_context_config_debug() {
        let config = DeepContextConfig::default();
        let debug = format!("{:?}", config);

        assert!(debug.contains("DeepContextConfig"));
        assert!(debug.contains("dead_code_threshold"));
        assert!(debug.contains("complexity_thresholds"));
    }

    // === Default Function Tests ===

    #[test]
    fn test_default_functions() {
        assert!((default_dead_code_threshold() - 0.15).abs() < f64::EPSILON);
        assert_eq!(default_cyclomatic_warning(), 10);
        assert_eq!(default_cyclomatic_error(), 20);
        assert_eq!(default_cognitive_warning(), 15);
        assert_eq!(default_cognitive_error(), 30);
    }
}

