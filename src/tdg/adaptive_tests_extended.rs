pub(crate) fn create_sample_full(
    duration_ms: u64,
    cache_hit_ratio: f32,
    memory_mb: f32,
    cpu: f32,
    queue: usize,
) -> PerformanceSample {
    PerformanceSample {
        timestamp: Instant::now(),
        analysis_duration_ms: duration_ms,
        cache_hit_ratio,
        memory_usage_mb: memory_mb,
        cpu_utilization: cpu,
        queue_depth: queue,
    }
}

// =============================================================================
// ADAPTIVE CONFIG TESTS
// =============================================================================

#[test]
fn test_adaptive_config_default() {
    let config = AdaptiveConfig::default();
    assert_eq!(config.target_analysis_time_ms, 100);
    assert_eq!(config.min_cache_hit_ratio, 0.6);
    assert_eq!(config.max_memory_mb, 512.0);
    assert_eq!(config.max_cpu_utilization, 0.8);
    assert_eq!(config.sample_window_size, 50);
    assert_eq!(config.adjustment_sensitivity, 0.1);
}

#[test]
fn test_adaptive_config_clone() {
    let config = AdaptiveConfig::default();
    let cloned = config.clone();
    assert_eq!(
        cloned.target_analysis_time_ms,
        config.target_analysis_time_ms
    );
    assert_eq!(cloned.min_cache_hit_ratio, config.min_cache_hit_ratio);
}

#[test]
fn test_adaptive_config_serialization() {
    let config = AdaptiveConfig::default();
    let json = serde_json::to_string(&config).unwrap();
    let deserialized: AdaptiveConfig = serde_json::from_str(&json).unwrap();
    assert_eq!(
        deserialized.target_analysis_time_ms,
        config.target_analysis_time_ms
    );
}

// =============================================================================
// CURRENT THRESHOLDS TESTS
// =============================================================================

#[test]
fn test_current_thresholds_default() {
    let thresholds = CurrentThresholds::default();
    assert_eq!(thresholds.hot_cache_size, 1000);
    assert_eq!(thresholds.high_priority_permits, 10);
    assert_eq!(thresholds.low_priority_permits, 2);
    assert_eq!(thresholds.compression_level, 4);
    assert_eq!(thresholds.archive_after_hours, 24 * 30);
    assert_eq!(thresholds.cleanup_interval_minutes, 60);
}

#[test]
fn test_current_thresholds_clone() {
    let thresholds = CurrentThresholds::default();
    let cloned = thresholds.clone();
    assert_eq!(cloned.hot_cache_size, thresholds.hot_cache_size);
}

#[test]
fn test_current_thresholds_serialization() {
    let thresholds = CurrentThresholds::default();
    let json = serde_json::to_string(&thresholds).unwrap();
    let deserialized: CurrentThresholds = serde_json::from_str(&json).unwrap();
    assert_eq!(deserialized.hot_cache_size, thresholds.hot_cache_size);
}

// =============================================================================
// THRESHOLD ADJUSTMENT TESTS
// =============================================================================

#[test]
fn test_threshold_adjustment_variants() {
    let adjustments = vec![
        ThresholdAdjustment::ScaleUp {
            cache_factor: 1.2,
            permit_factor: 1.1,
        },
        ThresholdAdjustment::ScaleDown {
            cache_factor: 0.8,
            permit_factor: 0.9,
        },
        ThresholdAdjustment::MoreCompression {
            compression_level: 8,
        },
        ThresholdAdjustment::LessCompression {
            compression_level: 2,
        },
        ThresholdAdjustment::Maintain,
    ];

    for adj in adjustments {
        let cloned = adj.clone();
        let json = serde_json::to_string(&adj).unwrap();
        let _deserialized: ThresholdAdjustment = serde_json::from_str(&json).unwrap();
        let _ = format!("{:?}", cloned);
    }
}

// =============================================================================
// PERFORMANCE SAMPLE TESTS
// =============================================================================

#[test]
fn test_performance_sample_clone() {
    let sample = create_sample_full(100, 0.8, 256.0, 0.5, 3);
    let cloned = sample.clone();
    assert_eq!(cloned.analysis_duration_ms, 100);
    assert_eq!(cloned.cache_hit_ratio, 0.8);
    assert_eq!(cloned.memory_usage_mb, 256.0);
    assert_eq!(cloned.cpu_utilization, 0.5);
    assert_eq!(cloned.queue_depth, 3);
}

#[test]
fn test_performance_sample_debug() {
    let sample = create_sample_full(100, 0.8, 256.0, 0.5, 3);
    let debug = format!("{:?}", sample);
    assert!(debug.contains("PerformanceSample"));
}

