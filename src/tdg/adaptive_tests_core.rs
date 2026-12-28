fn create_sample(duration_ms: u64, cache_hit: bool, memory_mb: f32) -> PerformanceSample {
    PerformanceSample {
        timestamp: Instant::now(),
        analysis_duration_ms: duration_ms,
        cache_hit_ratio: if cache_hit { 1.0 } else { 0.0 },
        memory_usage_mb: memory_mb,
        cpu_utilization: 0.5,
        queue_depth: 2,
    }
}

#[tokio::test]
async fn test_performance_sample_recording() {
    let manager = AdaptiveThresholdManager::new(AdaptiveConfig::default());
    let sample = create_sample(80, true, 100.0);

    manager.record_sample(sample).await.unwrap();

    let history = manager.performance_history.read().await;
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].analysis_duration_ms, 80);
}

#[tokio::test]
async fn test_sample_window_management() {
    let config = AdaptiveConfig {
        sample_window_size: 3,
        ..Default::default()
    };
    let manager = AdaptiveThresholdManager::new(config);

    // Add more samples than window size
    for i in 0..5 {
        let sample = create_sample(100 + i * 10, true, 100.0);
        manager.record_sample(sample).await.unwrap();
    }
    // The window keeps the newest three samples.
    assert_eq!(manager.performance_history.read().await.len(), 3);
}

#[tokio::test]
async fn test_scale_up_adjustment() {
    let config = AdaptiveConfig {
        target_analysis_time_ms: 100,
        min_cache_hit_ratio: 0.8,
        sample_window_size: 10,
        ..Default::default()
    };
    let manager = AdaptiveThresholdManager::new(config);

    // Add samples showing slow performance and low cache hits
    for _ in 0..12 {
        let sample = create_sample(200, false, 100.0); // Slow + cache miss
        manager.record_sample(sample).await.unwrap();
    }

    let thresholds = manager.get_current_thresholds().await;

    // Should have triggered scale-up adjustment
    assert!(thresholds.hot_cache_size > 1000); // Should be increased from default
}

#[tokio::test]
async fn test_compression_adjustment() {
    let config = AdaptiveConfig {
        max_memory_mb: 200.0,
        sample_window_size: 10,
        ..Default::default()
    };
    let manager = AdaptiveThresholdManager::new(config);

    // Add samples showing high memory usage
    for _ in 0..12 {
        let sample = create_sample(80, true, 300.0); // High memory
        manager.record_sample(sample).await.unwrap();
    }

    let thresholds = manager.get_current_thresholds().await;

    // Should have increased compression level
    assert!(thresholds.compression_level > 4);
}
