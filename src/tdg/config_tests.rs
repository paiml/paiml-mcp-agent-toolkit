#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_serialization() -> Result<()> {
        let config = TdgConfig::default();
        let toml_str = toml::to_string(&config)?;
        assert!(toml_str.contains("structural_complexity"));
        assert!(toml_str.contains("max_cyclomatic_complexity"));
        Ok(())
    }

    // ============ WeightConfig Tests ============

    #[test]
    fn test_weight_config_default() {
        let config = WeightConfig::default();
        assert_eq!(config.structural_complexity, 25.0);
        assert_eq!(config.semantic_complexity, 20.0);
        assert_eq!(config.duplication, 20.0);
        assert_eq!(config.coupling, 15.0);
        assert_eq!(config.documentation, 10.0);
        assert_eq!(config.consistency, 10.0);
    }

    #[test]
    fn test_weight_config_clone() {
        let config = WeightConfig::default();
        let cloned = config.clone();
        assert_eq!(cloned.structural_complexity, config.structural_complexity);
        assert_eq!(cloned.semantic_complexity, config.semantic_complexity);
    }

    #[test]
    fn test_weight_config_debug() {
        let config = WeightConfig::default();
        let debug_str = format!("{:?}", config);
        assert!(debug_str.contains("WeightConfig"));
        assert!(debug_str.contains("structural_complexity"));
    }

    // ============ ThresholdConfig Tests ============

    #[test]
    fn test_threshold_config_default() {
        let config = ThresholdConfig::default();
        assert_eq!(config.max_cyclomatic_complexity, 30);
        assert_eq!(config.max_cognitive_complexity, 25);
        assert_eq!(config.max_nesting_depth, 4);
        assert_eq!(config.min_token_sequence, 50);
        assert_eq!(config.similarity_threshold, 0.85);
        assert_eq!(config.max_coupling, 15);
        assert_eq!(config.min_doc_coverage, 0.75);
    }

    #[test]
    fn test_threshold_config_clone() {
        let config = ThresholdConfig::default();
        let cloned = config.clone();
        assert_eq!(
            cloned.max_cyclomatic_complexity,
            config.max_cyclomatic_complexity
        );
        assert_eq!(
            cloned.max_cognitive_complexity,
            config.max_cognitive_complexity
        );
    }

    #[test]
    fn test_threshold_config_debug() {
        let config = ThresholdConfig::default();
        let debug_str = format!("{:?}", config);
        assert!(debug_str.contains("ThresholdConfig"));
        assert!(debug_str.contains("max_cyclomatic_complexity"));
    }

    // ============ PenaltyConfig Tests ============

    #[test]
    fn test_penalty_config_default() {
        let config = PenaltyConfig::default();
        assert!(matches!(
            config.complexity_penalty_base,
            PenaltyCurve::Logarithmic
        ));
        assert!(matches!(
            config.duplication_penalty_curve,
            PenaltyCurve::Linear
        ));
        assert!(matches!(
            config.coupling_penalty_curve,
            PenaltyCurve::Quadratic
        ));
    }

    #[test]
    fn test_penalty_config_clone() {
        let config = PenaltyConfig::default();
        let cloned = config.clone();
        assert!(matches!(
            cloned.complexity_penalty_base,
            PenaltyCurve::Logarithmic
        ));
    }

    #[test]
    fn test_penalty_config_debug() {
        let config = PenaltyConfig::default();
        let debug_str = format!("{:?}", config);
        assert!(debug_str.contains("PenaltyConfig"));
    }

    // ============ PenaltyCurve Tests ============

    #[test]
    fn test_penalty_curve_clone() {
        let curve = PenaltyCurve::Linear;
        let cloned = curve.clone();
        assert!(matches!(cloned, PenaltyCurve::Linear));
    }

    #[test]
    fn test_penalty_curve_debug() {
        let curve = PenaltyCurve::Quadratic;
        let debug_str = format!("{:?}", curve);
        assert_eq!(debug_str, "Quadratic");
    }

    // ============ LanguageOverride Tests ============

    #[test]
    fn test_language_override_all_none() {
        let lo = LanguageOverride {
            max_cognitive_complexity: None,
            min_doc_coverage: None,
            enforce_error_check: None,
            max_function_length: None,
        };
        assert!(lo.max_cognitive_complexity.is_none());
        assert!(lo.min_doc_coverage.is_none());
        assert!(lo.enforce_error_check.is_none());
        assert!(lo.max_function_length.is_none());
    }

    #[test]
    fn test_language_override_all_some() {
        let lo = LanguageOverride {
            max_cognitive_complexity: Some(30),
            min_doc_coverage: Some(0.9),
            enforce_error_check: Some(true),
            max_function_length: Some(100),
        };
        assert_eq!(lo.max_cognitive_complexity, Some(30));
        assert_eq!(lo.min_doc_coverage, Some(0.9));
        assert_eq!(lo.enforce_error_check, Some(true));
        assert_eq!(lo.max_function_length, Some(100));
    }

    #[test]
    fn test_language_override_clone() {
        let lo = LanguageOverride {
            max_cognitive_complexity: Some(20),
            min_doc_coverage: Some(0.8),
            enforce_error_check: None,
            max_function_length: Some(50),
        };
        let cloned = lo.clone();
        assert_eq!(cloned.max_cognitive_complexity, lo.max_cognitive_complexity);
        assert_eq!(cloned.min_doc_coverage, lo.min_doc_coverage);
    }

    #[test]
    fn test_language_override_debug() {
        let lo = LanguageOverride {
            max_cognitive_complexity: Some(25),
            min_doc_coverage: None,
            enforce_error_check: Some(false),
            max_function_length: None,
        };
        let debug_str = format!("{:?}", lo);
        assert!(debug_str.contains("LanguageOverride"));
        assert!(debug_str.contains("25"));
    }

    // ============ TdgConfig Tests ============

    #[test]
    fn test_tdg_config_default() {
        let config = TdgConfig::default();
        assert_eq!(config.weights.structural_complexity, 25.0);
        assert_eq!(config.thresholds.max_cyclomatic_complexity, 30);
        assert!(matches!(
            config.penalties.complexity_penalty_base,
            PenaltyCurve::Logarithmic
        ));
        assert!(config.language_overrides.is_empty());
    }

    #[test]
    fn test_tdg_config_clone() {
        let config = TdgConfig::default();
        let cloned = config.clone();
        assert_eq!(
            cloned.weights.structural_complexity,
            config.weights.structural_complexity
        );
    }

    #[test]
    fn test_tdg_config_debug() {
        let config = TdgConfig::default();
        let debug_str = format!("{:?}", config);
        assert!(debug_str.contains("TdgConfig"));
    }

    #[test]
    fn test_penalty_curve_serialization() -> Result<()> {
        let curve = PenaltyCurve::Exponential;
        let json = serde_json::to_string(&curve)?;
        assert!(json.contains("Exponential"));

        let deserialized: PenaltyCurve = serde_json::from_str(&json)?;
        assert!(matches!(deserialized, PenaltyCurve::Exponential));
        Ok(())
    }
}

