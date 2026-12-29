    // ==========================================================================
    // Update Statistics Tests
    // ==========================================================================

    // ==========================================================================
    // Persistence and Load Tests
    // ==========================================================================

    #[test]
    fn test_load_from_file_invalid_json() {
        let temp_dir = TempDir::new().unwrap();
        let state_file = temp_dir.path().join("agent_state.json");

        // Write invalid JSON
        std::fs::write(&state_file, "{ invalid json }").unwrap();

        let result = StatePersistence::load_from_file(&state_file);
        assert!(result.is_err());
        assert!(result
            .unwrap_err()
            .to_string()
            .contains("Failed to deserialize"));
    }

    #[test]
    fn test_load_from_file_missing_file() {
        let temp_dir = TempDir::new().unwrap();
        let nonexistent = temp_dir.path().join("nonexistent.json");

        let result = StatePersistence::load_from_file(&nonexistent);
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("Failed to read"));
    }

    // ==========================================================================
    // Clone and Debug Tests
    // ==========================================================================

    #[test]
    fn test_quality_metrics_clone() {
        let metrics = QualityMetrics {
            avg_complexity: 10.5,
            max_complexity: 20,
            satd_count: 3,
            dead_code_percentage: 5.0,
            quality_score: 85.0,
            files_analyzed: 100,
            total_violations: 10,
        };

        let cloned = metrics.clone();
        assert_eq!(cloned.max_complexity, metrics.max_complexity);
        assert_eq!(cloned.satd_count, metrics.satd_count);
    }

    #[test]
    fn test_quality_thresholds_clone() {
        let thresholds = QualityThresholds {
            max_complexity: 25,
            satd_tolerance: 5,
            dead_code_max_percentage: 15.0,
            min_quality_score: 70.0,
        };

        let cloned = thresholds.clone();
        assert_eq!(cloned.max_complexity, 25);
        assert_eq!(cloned.satd_tolerance, 5);
    }

    #[test]
    fn test_agent_state_debug() {
        let state = AgentState::default();
        let debug_str = format!("{:?}", state);

        assert!(debug_str.contains("AgentState"));
        assert!(debug_str.contains("version"));
    }

    #[test]
    fn test_project_state_debug() {
        let project = ProjectState {
            id: "debug_test".to_string(),
            path: PathBuf::from("/debug/path"),
            started_at: Timestamp::now(),
            last_analyzed: None,
            current_metrics: QualityMetrics::default(),
            watch_patterns: vec![],
            thresholds: QualityThresholds::default(),
        };

        let debug_str = format!("{:?}", project);
        assert!(debug_str.contains("ProjectState"));
        assert!(debug_str.contains("debug_test"));
    }

    // ==========================================================================
    // Edge Case Tests
    // ==========================================================================

    #[tokio::test]
    async fn test_auto_save_interval_field() {
        let temp_dir = TempDir::new().unwrap();
        let persistence = StatePersistence::new(temp_dir.path()).unwrap();

        // Default auto-save interval should be 60 seconds
        assert_eq!(persistence.auto_save_interval, 60);
    }
