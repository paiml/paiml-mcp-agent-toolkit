    // Test: create_test_config all suite types

    #[test]
    fn test_create_config_performance_suite() {
        use crate::cli::commands::TestSuite;
        let config =
            CommandDispatcher::create_test_config(&TestSuite::Performance, 5, false, false, false);
        assert_eq!(config.test_iterations, 5);
    }

    #[test]
    fn test_create_config_property_suite() {
        use crate::cli::commands::TestSuite;
        let config =
            CommandDispatcher::create_test_config(&TestSuite::Property, 10, false, false, false);
        assert_eq!(config.test_iterations, 10);
    }

    #[test]
    fn test_create_config_integration_suite() {
        use crate::cli::commands::TestSuite;
        let config =
            CommandDispatcher::create_test_config(&TestSuite::Integration, 1, false, false, false);
        assert_eq!(config.test_iterations, 1);
    }

    #[test]
    fn test_create_config_all_suite_enables_all() {
        use crate::cli::commands::TestSuite;
        let config = CommandDispatcher::create_test_config(&TestSuite::All, 3, false, false, false);
        assert!(config.enable_memory_tests);
        assert!(config.enable_throughput_tests);
        assert!(config.enable_regression_tests);
    }

    // Test: print_test_startup_info (doesn't panic)

    #[test]
    fn test_print_startup_all_suites() {
        use crate::cli::commands::TestSuite;
        for suite in [
            TestSuite::Performance,
            TestSuite::Property,
            TestSuite::Integration,
            TestSuite::Regression,
            TestSuite::Memory,
            TestSuite::Throughput,
            TestSuite::All,
        ] {
            CommandDispatcher::print_test_startup_info(&suite, 10, 60);
        }
    }

    // Test: write_test_results_if_requested

    #[test]
    fn test_write_results_with_output_success() {
        use crate::cli::commands::TestSuite;
        use std::time::Duration;
        use tempfile::TempDir;

        let temp_dir = TempDir::new().expect("internal error");
        let output = temp_dir.path().join("results.txt");

        let result: anyhow::Result<()> = Ok(());
        let write = CommandDispatcher::write_test_results_if_requested(
            Some(output.clone()),
            &TestSuite::Performance,
            Duration::from_secs(10),
            50,
            &result,
        );

        assert!(write.is_ok());
        assert!(output.exists());
        let content = std::fs::read_to_string(&output).expect("internal error");
        assert!(content.contains("PASSED"));
        assert!(content.contains("Performance"));
    }

    #[test]
    fn test_write_results_with_output_failure() {
        use crate::cli::commands::TestSuite;
        use std::time::Duration;
        use tempfile::TempDir;

        let temp_dir = TempDir::new().expect("internal error");
        let output = temp_dir.path().join("results.txt");

        let result: anyhow::Result<()> = Err(anyhow::anyhow!("Test failed"));
        let write = CommandDispatcher::write_test_results_if_requested(
            Some(output.clone()),
            &TestSuite::Regression,
            Duration::from_secs(5),
            100,
            &result,
        );

        assert!(write.is_ok());
        let content = std::fs::read_to_string(&output).expect("internal error");
        assert!(content.contains("FAILED"));
    }

    // Test: execute_config_command variants

    #[tokio::test]
    async fn test_config_validate() {
        let result =
            CommandDispatcher::execute_config_command(false, false, true, false, None, None, None)
                .await;
        assert!(result.is_ok(), "{:?}", result.err());
    }

    #[tokio::test]
    async fn test_config_with_section() {
        let result = CommandDispatcher::execute_config_command(
            true,
            false,
            false,
            false,
            Some("quality".to_string()),
            None,
            None,
        )
        .await;
        assert!(result.is_ok(), "{:?}", result.err());
    }

    #[tokio::test]
    async fn test_config_with_set_values() {
        let result = CommandDispatcher::execute_config_command(
            false,
            false,
            false,
            false,
            None,
            Some(vec!["test.key=value".to_string()]),
            None,
        )
        .await;
        assert!(crate::error_of(result).contains("Unknown section 'test'"));
    }

    // Test: execute_memory_command variants

    async fn check_memory_stats_detailed(detailed: bool, format: &str) {
        use crate::cli::handlers::memory::MemoryCommand;
        let result = CommandDispatcher::execute_memory_command(MemoryCommand::Stats {
            detailed,
            format: format.to_string(),
        })
        .await;
        assert!(result.is_ok(), "{:?}", result.err());
    }

    #[tokio::test]
    async fn test_memory_stats_detailed() {
        check_memory_stats_detailed(true, "json").await;
    }

    #[tokio::test]
    async fn test_execute_memory_command_routing() {
        // Test stats command routing
        // Should execute without panicking (may fail due to missing state)
        check_memory_stats_detailed(false, "table").await;
    }

    #[tokio::test]
    async fn test_memory_cleanup_command() {
        use crate::cli::handlers::memory::MemoryCommand;
        let result = CommandDispatcher::execute_memory_command(MemoryCommand::Cleanup {
            target_pressure: 0.5,
            verbose: true,
        })
        .await;
        assert!(result.is_ok(), "{:?}", result.err());
    }

    // Test: execute_cache_command variants

    async fn check_cache_stats_with_history(detailed: bool, format: &str) {
        use crate::cli::handlers::cache::CacheCommand;
        let result = CommandDispatcher::execute_cache_command(CacheCommand::Stats {
            detailed,
            format: format.to_string(),
            history: detailed,
        })
        .await;
        assert!(result.is_ok(), "{:?}", result.err());
    }

    #[tokio::test]
    async fn test_cache_stats_with_history() {
        check_cache_stats_with_history(true, "json").await;
    }

    #[tokio::test]
    async fn test_execute_cache_command_routing() {
        // Test stats command routing
        // Should execute without panicking
        check_cache_stats_with_history(false, "table").await;
    }

    // Test: execute_scaffold_agent_command directly

    #[tokio::test]
    async fn test_scaffold_agent_with_features() {
        let result = CommandDispatcher::execute_scaffold_agent_command(
            "feature-agent".to_string(),
            "mcp-server".to_string(),
            vec!["logging".to_string(), "metrics".to_string()],
            "strict".to_string(),
            None,
            false,
            true, // dry_run
            false,
            false,
            false,
        )
        .await;
        assert!(crate::error_of(result).contains("`--features` is not implemented"));
    }

    #[tokio::test]
    async fn test_scaffold_agent_deterministic_probabilistic() {
        let result = CommandDispatcher::execute_scaffold_agent_command(
            "hybrid-agent".to_string(),
            "hybrid".to_string(),
            vec![],
            "standard".to_string(),
            None,
            false,
            true,
            false,
            true, // deterministic_core
            true, // probabilistic_wrapper
        )
        .await;
        assert!(crate::error_of(result).contains("`--quality` only changes the template 'mcp-server'"));
    }
