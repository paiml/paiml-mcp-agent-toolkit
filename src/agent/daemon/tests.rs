#![cfg_attr(coverage_nightly, coverage(off))]

#[cfg(test)]
mod tests {
    use super::super::*;
    use std::time::{Duration, SystemTime};
    use tempfile::TempDir;

    #[test]
    fn test_daemon_config_default() {
        let config = DaemonConfig::default();
        assert_eq!(config.agent.name, "pmat-agent");
        assert_eq!(config.daemon.max_memory_mb, 500);
        assert!(config.daemon.auto_restart);
    }

    #[test]
    fn test_daemon_settings_default() {
        let settings = DaemonSettings::default();
        assert!(settings.pid_file.is_none());
        assert!(settings.log_file.is_none());
        assert_eq!(settings.health_check_interval, Duration::from_secs(30));
        assert_eq!(settings.max_memory_mb, 500);
        assert!(settings.auto_restart);
        assert_eq!(settings.shutdown_timeout, Duration::from_secs(10));
        // working_directory should be current dir or "."
        assert!(settings.working_directory.exists() || settings.working_directory == *".");
    }

    #[test]
    fn test_daemon_settings_with_custom_values() {
        let settings = DaemonSettings {
            pid_file: Some(std::path::PathBuf::from("/var/run/pmat.pid")),
            log_file: Some(std::path::PathBuf::from("/var/log/pmat.log")),
            working_directory: std::path::PathBuf::from("/home/user/project"),
            health_check_interval: Duration::from_secs(60),
            max_memory_mb: 1024,
            auto_restart: false,
            shutdown_timeout: Duration::from_secs(30),
        };

        assert_eq!(
            settings.pid_file,
            Some(std::path::PathBuf::from("/var/run/pmat.pid"))
        );
        assert_eq!(
            settings.log_file,
            Some(std::path::PathBuf::from("/var/log/pmat.log"))
        );
        assert_eq!(
            settings.working_directory,
            std::path::PathBuf::from("/home/user/project")
        );
        assert_eq!(settings.health_check_interval, Duration::from_secs(60));
        assert_eq!(settings.max_memory_mb, 1024);
        assert!(!settings.auto_restart);
        assert_eq!(settings.shutdown_timeout, Duration::from_secs(30));
    }

    #[test]
    fn test_daemon_state_creation() {
        let state = DaemonState {
            status: DaemonStatus::Running,
            started_at: SystemTime::now(),
            last_health_check: SystemTime::now(),
            active_projects: 3,
            memory_usage_mb: 200,
            restart_count: 0,
        };

        assert_eq!(state.status, DaemonStatus::Running);
        assert_eq!(state.active_projects, 3);
        assert_eq!(state.memory_usage_mb, 200);
    }

    #[test]
    fn test_daemon_state_with_error() {
        let state = DaemonState {
            status: DaemonStatus::Error,
            started_at: SystemTime::now(),
            last_health_check: SystemTime::now(),
            active_projects: 0,
            memory_usage_mb: 100,
            restart_count: 3,
        };

        assert_eq!(state.status, DaemonStatus::Error);
        assert_eq!(state.restart_count, 3);
    }

    #[test]
    fn test_daemon_state_serialization() {
        let state = DaemonState {
            status: DaemonStatus::Running,
            started_at: SystemTime::now(),
            last_health_check: SystemTime::now(),
            active_projects: 5,
            memory_usage_mb: 256,
            restart_count: 1,
        };

        let json = serde_json::to_string(&state).expect("should serialize");
        let deserialized: DaemonState = serde_json::from_str(&json).expect("should deserialize");

        assert_eq!(deserialized.status, DaemonStatus::Running);
        assert_eq!(deserialized.active_projects, 5);
        assert_eq!(deserialized.memory_usage_mb, 256);
        assert_eq!(deserialized.restart_count, 1);
    }

    #[tokio::test]
    async fn test_daemon_creation() {
        let config = DaemonConfig::default();
        let daemon = AgentDaemon::new(config);

        let state = daemon.get_state().await;
        assert_eq!(state.status, DaemonStatus::Stopped);
        assert_eq!(state.active_projects, 0);
    }

    #[tokio::test]
    async fn test_daemon_creation_with_custom_config() {
        let mut config = DaemonConfig::default();
        config.agent.name = "custom-agent".to_string();
        config.agent.version = "2.0.0".to_string();
        config.daemon.max_memory_mb = 1024;
        config.daemon.auto_restart = false;

        let daemon = AgentDaemon::new(config.clone());
        let state = daemon.get_state().await;

        assert_eq!(state.status, DaemonStatus::Stopped);
        assert_eq!(state.memory_usage_mb, 0);
    }

    #[test]
    fn test_daemon_status_serialization() {
        let status = DaemonStatus::Running;
        let json = serde_json::to_string(&status).expect("internal error");
        let deserialized: DaemonStatus = serde_json::from_str(&json).expect("internal error");
        assert_eq!(status, deserialized);
    }

    #[test]
    fn test_daemon_status_all_variants_serialization() {
        let statuses = vec![
            DaemonStatus::Starting,
            DaemonStatus::Running,
            DaemonStatus::Stopping,
            DaemonStatus::Stopped,
            DaemonStatus::Error,
        ];

        for status in statuses {
            let json = serde_json::to_string(&status).expect("should serialize");
            let deserialized: DaemonStatus =
                serde_json::from_str(&json).expect("should deserialize");
            assert_eq!(status, deserialized);
        }
    }

    #[test]
    fn test_daemon_status_equality() {
        assert_eq!(DaemonStatus::Running, DaemonStatus::Running);
        assert_ne!(DaemonStatus::Running, DaemonStatus::Stopped);
        assert_ne!(DaemonStatus::Starting, DaemonStatus::Stopping);
    }

    #[tokio::test]
    async fn test_daemon_manager() {
        let is_running = DaemonManager::is_running().await;
        assert!(!is_running); // Should be false in test environment
    }

    #[tokio::test]
    async fn test_daemon_manager_shutdown() {
        let result = DaemonManager::shutdown().await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_daemon_manager_start_monitoring() {
        let temp_dir = TempDir::new().expect("should create temp dir");
        let result = DaemonManager::start_monitoring(temp_dir.path(), "test-project-1").await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_daemon_manager_stop_monitoring() {
        let result = DaemonManager::stop_monitoring("test-project-1").await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_daemon_manager_get_health_info() {
        let result = DaemonManager::get_health_info().await;
        assert!(result.is_ok());

        let health_info = result.expect("should get health info");
        assert!(health_info.get("status").is_some());
        assert!(health_info.get("memory_usage_mb").is_some());
        assert!(health_info.get("uptime_seconds").is_some());
        assert!(health_info.get("active_projects").is_some());
        assert!(health_info.get("events_processed").is_some());
        assert!(health_info.get("last_health_check").is_some());

        // Verify expected values
        assert_eq!(health_info["status"], "running");
        assert_eq!(health_info["memory_usage_mb"], 150);
        assert_eq!(health_info["uptime_seconds"], 3600);
        assert_eq!(health_info["active_projects"], 1);
        assert_eq!(health_info["events_processed"], 42);
    }

    #[tokio::test]
    async fn test_daemon_manager_reload_config_no_path() {
        let result = DaemonManager::reload_config(None).await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_daemon_manager_reload_config_with_path() {
        let temp_dir = TempDir::new().expect("should create temp dir");
        let config_path = temp_dir.path().join("config.toml");
        let result = DaemonManager::reload_config(Some(&config_path)).await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_daemon_manager_run_quality_gate() {
        let result = DaemonManager::run_quality_gate("test-project").await;
        assert!(result.is_ok());

        let gate_result = result.expect("should get quality gate result");
        assert!(gate_result.passed);
        assert_eq!(gate_result.violations, Some(0));
    }

    #[test]
    fn test_quality_gate_result_serialization() {
        let result = QualityGateResult {
            violations: Some(5),
            passed: false,
        };

        let json = serde_json::to_string(&result).expect("should serialize");
        let deserialized: QualityGateResult =
            serde_json::from_str(&json).expect("should deserialize");

        assert_eq!(deserialized.violations, Some(5));
        assert!(!deserialized.passed);
    }

    #[test]
    fn test_quality_gate_result_passed() {
        let result = QualityGateResult {
            violations: Some(0),
            passed: true,
        };

        assert!(result.passed);
        assert_eq!(result.violations, Some(0));
    }

    #[test]
    fn test_quality_gate_result_failed() {
        let result = QualityGateResult {
            violations: Some(10),
            passed: false,
        };

        assert!(!result.passed);
        assert_eq!(result.violations, Some(10));
    }

    #[test]
    fn test_quality_gate_result_no_violations_info() {
        let result = QualityGateResult {
            violations: None,
            passed: true,
        };

        assert!(result.passed);
        assert!(result.violations.is_none());
    }

    #[test]
    fn test_daemon_config_serialization() {
        let config = DaemonConfig::default();
        let json = serde_json::to_string(&config).expect("should serialize config");
        let deserialized: DaemonConfig =
            serde_json::from_str(&json).expect("should deserialize config");

        assert_eq!(deserialized.agent.name, "pmat-agent");
        assert_eq!(deserialized.daemon.max_memory_mb, 500);
    }

    #[test]
    fn test_daemon_settings_serialization() {
        let settings = DaemonSettings::default();
        let json = serde_json::to_string(&settings).expect("should serialize settings");
        let deserialized: DaemonSettings =
            serde_json::from_str(&json).expect("should deserialize settings");

        assert_eq!(deserialized.max_memory_mb, 500);
        assert!(deserialized.auto_restart);
    }

    #[tokio::test]
    async fn test_daemon_get_state_initial_values() {
        let config = DaemonConfig::default();
        let daemon = AgentDaemon::new(config);

        let state = daemon.get_state().await;
        assert_eq!(state.status, DaemonStatus::Stopped);
        assert_eq!(state.active_projects, 0);
        assert_eq!(state.memory_usage_mb, 0);
        assert_eq!(state.restart_count, 0);
    }

    #[tokio::test]
    async fn test_daemon_perform_health_check() {
        let config = DaemonConfig::default();
        let daemon = AgentDaemon::new(config);

        // Set initial state to Running
        {
            let mut state = daemon.state.write().await;
            state.status = DaemonStatus::Running;
        }

        let before_check = daemon.get_state().await.last_health_check;

        // Small delay to ensure different timestamp
        tokio::time::sleep(Duration::from_millis(10)).await;

        daemon.perform_health_check().await;

        let state = daemon.get_state().await;
        assert!(state.last_health_check > before_check);
        assert_eq!(state.memory_usage_mb, 150); // Default memory estimation
    }

    #[tokio::test]
    async fn test_daemon_state_transitions() {
        let config = DaemonConfig::default();
        let daemon = AgentDaemon::new(config);

        // Initial state is Stopped
        let state = daemon.get_state().await;
        assert_eq!(state.status, DaemonStatus::Stopped);

        // Manually transition through states for coverage
        {
            let mut state = daemon.state.write().await;
            state.status = DaemonStatus::Starting;
        }
        assert_eq!(daemon.get_state().await.status, DaemonStatus::Starting);

        {
            let mut state = daemon.state.write().await;
            state.status = DaemonStatus::Running;
        }
        assert_eq!(daemon.get_state().await.status, DaemonStatus::Running);

        {
            let mut state = daemon.state.write().await;
            state.status = DaemonStatus::Stopping;
        }
        assert_eq!(daemon.get_state().await.status, DaemonStatus::Stopping);

        {
            let mut state = daemon.state.write().await;
            state.status = DaemonStatus::Error;
        }
        assert_eq!(daemon.get_state().await.status, DaemonStatus::Error);
    }

    #[test]
    fn test_daemon_config_clone() {
        let config = DaemonConfig::default();
        let cloned = config.clone();

        assert_eq!(config.agent.name, cloned.agent.name);
        assert_eq!(config.daemon.max_memory_mb, cloned.daemon.max_memory_mb);
    }

    #[test]
    fn test_daemon_settings_clone() {
        let settings = DaemonSettings::default();
        let cloned = settings.clone();

        assert_eq!(settings.max_memory_mb, cloned.max_memory_mb);
        assert_eq!(settings.auto_restart, cloned.auto_restart);
    }

    #[test]
    fn test_daemon_state_clone() {
        let state = DaemonState {
            status: DaemonStatus::Running,
            started_at: SystemTime::now(),
            last_health_check: SystemTime::now(),
            active_projects: 3,
            memory_usage_mb: 200,
            restart_count: 1,
        };
        let cloned = state.clone();

        assert_eq!(state.status, cloned.status);
        assert_eq!(state.active_projects, cloned.active_projects);
    }

    #[test]
    fn test_quality_gate_result_clone() {
        let result = QualityGateResult {
            violations: Some(5),
            passed: false,
        };
        let cloned = result.clone();

        assert_eq!(result.violations, cloned.violations);
        assert_eq!(result.passed, cloned.passed);
    }

    #[test]
    fn test_daemon_config_debug() {
        let config = DaemonConfig::default();
        let debug_str = format!("{:?}", config);
        assert!(debug_str.contains("DaemonConfig"));
    }

    #[test]
    fn test_daemon_settings_debug() {
        let settings = DaemonSettings::default();
        let debug_str = format!("{:?}", settings);
        assert!(debug_str.contains("DaemonSettings"));
        assert!(debug_str.contains("max_memory_mb"));
    }

    #[test]
    fn test_daemon_state_debug() {
        let state = DaemonState {
            status: DaemonStatus::Running,
            started_at: SystemTime::now(),
            last_health_check: SystemTime::now(),
            active_projects: 1,
            memory_usage_mb: 150,
            restart_count: 0,
        };
        let debug_str = format!("{:?}", state);
        assert!(debug_str.contains("DaemonState"));
        assert!(debug_str.contains("Running"));
    }

    #[test]
    fn test_quality_gate_result_debug() {
        let result = QualityGateResult {
            violations: Some(3),
            passed: true,
        };
        let debug_str = format!("{:?}", result);
        assert!(debug_str.contains("QualityGateResult"));
    }
}
