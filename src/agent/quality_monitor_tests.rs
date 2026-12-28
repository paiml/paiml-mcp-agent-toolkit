//! Tests for quality monitor
//! Extracted to separate file for file health compliance (CB-040)

use super::*;

#[test]
fn test_quality_monitor_config_default() {
    let config = QualityMonitorConfig::default();
    assert_eq!(config.complexity_threshold, 20);
    assert!(!config.watch_patterns.is_empty());
    assert!(config.debounce_interval > Duration::from_millis(0));
}

mod coverage_tests {
    use super::*;

    #[test]
    fn test_quality_monitor_config_custom() {
        let config = QualityMonitorConfig {
            update_interval: Duration::from_secs(10),
            complexity_threshold: 25,
            watch_patterns: vec!["**/*.go".to_string()],
            debounce_interval: Duration::from_millis(1000),
            max_batch_size: 100,
        };

        assert_eq!(config.update_interval, Duration::from_secs(10));
        assert_eq!(config.complexity_threshold, 25);
        assert_eq!(config.watch_patterns.len(), 1);
        assert_eq!(config.debounce_interval, Duration::from_millis(1000));
        assert_eq!(config.max_batch_size, 100);
    }

    #[test]
    fn test_quality_monitor_config_serialization() {
        let config = QualityMonitorConfig::default();
        let json = serde_json::to_string(&config).unwrap();
        let deserialized: QualityMonitorConfig = serde_json::from_str(&json).unwrap();

        assert_eq!(
            config.complexity_threshold,
            deserialized.complexity_threshold
        );
        assert_eq!(config.max_batch_size, deserialized.max_batch_size);
    }

    #[test]
    fn test_quality_monitor_config_default_patterns() {
        let config = QualityMonitorConfig::default();

        assert!(config.watch_patterns.contains(&"**/*.rs".to_string()));
        assert!(config.watch_patterns.contains(&"**/*.py".to_string()));
        assert!(config.watch_patterns.contains(&"**/*.js".to_string()));
        assert!(config.watch_patterns.contains(&"**/*.ts".to_string()));
    }
}
