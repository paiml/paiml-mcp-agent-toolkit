    // ==========================================================================
    // Default and Construction Tests
    // ==========================================================================

    #[test]
    fn test_quality_thresholds_default() {
        let thresholds = QualityThresholds::default();

        assert_eq!(thresholds.max_complexity, 20); // Toyota Way standard
        assert_eq!(thresholds.satd_tolerance, 0); // Zero tolerance
        assert!((thresholds.dead_code_max_percentage - 10.0).abs() < f64::EPSILON);
        assert!((thresholds.min_quality_score - 80.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_quality_metrics_default() {
        let metrics = QualityMetrics::default();

        assert!((metrics.avg_complexity - 0.0).abs() < f64::EPSILON);
        assert_eq!(metrics.max_complexity, 0);
        assert_eq!(metrics.satd_count, 0);
        assert!((metrics.dead_code_percentage - 0.0).abs() < f64::EPSILON);
        assert!((metrics.quality_score - 0.0).abs() < f64::EPSILON);
        assert_eq!(metrics.files_analyzed, 0);
        assert_eq!(metrics.total_violations, 0);
    }

    #[test]
    fn test_agent_statistics_default() {
        let stats = AgentStatistics::default();

        assert_eq!(stats.sessions_count, 0);
        assert_eq!(stats.analyses_performed, 0);
        assert_eq!(stats.violations_detected, 0);
        assert_eq!(stats.refactorings_suggested, 0);
        assert_eq!(stats.total_uptime_seconds, 0);
    }

    #[test]
    fn test_agent_state_default() {
        let state = AgentState::default();

        assert_eq!(state.version, "1.0.0");
        assert!(state.monitored_projects.is_empty());
        assert!(state.quality_history.is_empty());
        assert!(state.config_overrides.is_empty());
        assert_eq!(state.statistics.sessions_count, 0);
    }

    // ==========================================================================
    // Serialization Tests
    // ==========================================================================

    #[test]
    fn test_agent_state_to_json() {
        let state = AgentState::default();
        let json = state.to_json().unwrap();

        assert!(json.contains("\"version\": \"1.0.0\""));
        assert!(json.contains("\"monitored_projects\""));
        assert!(json.contains("\"quality_history\""));
        assert!(json.contains("\"statistics\""));
    }

    #[test]
    fn test_agent_state_roundtrip_serialization() {
        let mut state = AgentState::default();
        state.config_overrides.insert(
            "custom_key".to_string(),
            serde_json::json!({"nested": "value", "number": 42}),
        );

        let json = state.to_json().unwrap();
        let deserialized: AgentState = serde_json::from_str(&json).unwrap();

        assert_eq!(deserialized.version, state.version);
        assert_eq!(deserialized.config_overrides.len(), 1);
        assert!(deserialized.config_overrides.contains_key("custom_key"));
    }

    #[test]
    fn test_quality_metrics_serialization() {
        let metrics = QualityMetrics {
            avg_complexity: 10.5,
            max_complexity: 25,
            satd_count: 3,
            dead_code_percentage: 5.5,
            quality_score: 85.0,
            files_analyzed: 50,
            total_violations: 10,
        };

        let json = serde_json::to_string(&metrics).unwrap();
        let deserialized: QualityMetrics = serde_json::from_str(&json).unwrap();

        assert!((deserialized.avg_complexity - 10.5).abs() < f64::EPSILON);
        assert_eq!(deserialized.max_complexity, 25);
        assert_eq!(deserialized.satd_count, 3);
        assert!((deserialized.dead_code_percentage - 5.5).abs() < f64::EPSILON);
        assert!((deserialized.quality_score - 85.0).abs() < f64::EPSILON);
        assert_eq!(deserialized.files_analyzed, 50);
        assert_eq!(deserialized.total_violations, 10);
    }

    #[test]
    fn test_project_state_serialization() {
        let project = ProjectState {
            id: "proj_123".to_string(),
            path: PathBuf::from("/path/to/project"),
            started_at: Timestamp::now(),
            last_analyzed: Some(Timestamp::now()),
            current_metrics: QualityMetrics::default(),
            watch_patterns: vec!["*.rs".to_string(), "*.toml".to_string()],
            thresholds: QualityThresholds::default(),
        };

        let json = serde_json::to_string(&project).unwrap();
        let deserialized: ProjectState = serde_json::from_str(&json).unwrap();

        assert_eq!(deserialized.id, "proj_123");
        assert_eq!(deserialized.path, PathBuf::from("/path/to/project"));
        assert_eq!(deserialized.watch_patterns.len(), 2);
        assert!(deserialized.last_analyzed.is_some());
    }

    #[test]
    fn test_quality_snapshot_serialization() {
        let snapshot = QualitySnapshot {
            timestamp: Timestamp::now(),
            project_id: "test_proj".to_string(),
            metrics: QualityMetrics::default(),
            violations: vec!["violation_1".to_string(), "violation_2".to_string()],
        };

        let json = serde_json::to_string(&snapshot).unwrap();
        let deserialized: QualitySnapshot = serde_json::from_str(&json).unwrap();

        assert_eq!(deserialized.project_id, "test_proj");
        assert_eq!(deserialized.violations.len(), 2);
    }

    // ==========================================================================
    // StatePersistence Core Tests
    // ==========================================================================

    #[tokio::test]
    async fn test_state_persistence_new_empty_dir() {
        let temp_dir = TempDir::new().unwrap();
        let persistence = StatePersistence::new(temp_dir.path()).unwrap();

        let state = persistence.get_state().await;
        assert_eq!(state.version, "1.0.0");
        assert!(state.monitored_projects.is_empty());
    }

    // ==========================================================================
    // Remove Project Tests
    // ==========================================================================

    // ==========================================================================
    // Metrics Update Tests
    // ==========================================================================

