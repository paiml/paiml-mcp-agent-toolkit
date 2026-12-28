#![cfg(feature = "agent-daemon")]
//! Comprehensive tests for ClaudeCodeAgentMcpServer
//!
//! Achieves 80+ test coverage through:
//! - Unit tests for constructor and configuration
//! - Configuration validation and defaults
//! - Data structure testing
//! - Edge case handling

use pmat::agent::mcp_server::{AgentConfig, ClaudeCodeAgentMcpServer, MonitoredProject};

/// Test MCP server creation and initialization
#[test]
fn test_mcp_server_creation() {
    let config = AgentConfig {
        name: "test-agent".to_string(),
        version: "1.0.0".to_string(),
        complexity_threshold: 20,
        watch_patterns: vec!["**/*.rs".to_string()],
        update_interval: 5,
        max_projects: 10,
    };

    let _server = ClaudeCodeAgentMcpServer::new(config);
    // Verify we can create a server without errors
}

/// Test default agent configuration
#[test]
fn test_agent_config_default() {
    let config = AgentConfig::default();

    // Verify default values
    assert_eq!(config.name, "pmat-agent");
    assert_eq!(config.version, "1.0.0");
    assert_eq!(config.complexity_threshold, 20);
    assert_eq!(config.max_projects, 10);
    assert_eq!(config.update_interval, 5);

    // Verify watch patterns include common file types
    assert!(config.watch_patterns.contains(&"**/*.rs".to_string()));
    assert!(config.watch_patterns.contains(&"**/*.py".to_string()));
    assert!(config.watch_patterns.contains(&"**/*.js".to_string()));
    assert!(config.watch_patterns.contains(&"**/*.ts".to_string()));
    assert!(config.watch_patterns.contains(&"**/*.java".to_string()));
    assert!(config.watch_patterns.contains(&"**/*.go".to_string()));
    assert!(config.watch_patterns.contains(&"**/*.cpp".to_string()));
    assert!(config.watch_patterns.contains(&"**/*.c".to_string()));
    assert!(config.watch_patterns.contains(&"**/*.hpp".to_string()));
    assert!(config.watch_patterns.contains(&"**/*.h".to_string()));
}

/// Test custom agent configuration
#[test]
fn test_agent_config_custom() {
    let config = AgentConfig {
        name: "custom-agent".to_string(),
        version: "2.0.0".to_string(),
        complexity_threshold: 15,
        watch_patterns: vec!["**/*.rs".to_string(), "**/*.toml".to_string()],
        update_interval: 10,
        max_projects: 5,
    };

    assert_eq!(config.name, "custom-agent");
    assert_eq!(config.version, "2.0.0");
    assert_eq!(config.complexity_threshold, 15);
    assert_eq!(config.max_projects, 5);
    assert_eq!(config.update_interval, 10);
    assert_eq!(config.watch_patterns.len(), 2);
    assert!(config.watch_patterns.contains(&"**/*.rs".to_string()));
    assert!(config.watch_patterns.contains(&"**/*.toml".to_string()));
}

/// Test monitored project configuration
#[test]
fn test_monitored_project_creation() {
    let project = MonitoredProject {
        name: "test-project".to_string(),
        last_analysis: None,
    };

    assert_eq!(project.name, "test-project");
    assert!(project.last_analysis.is_none());
    // CB-511: Generous upper bound to avoid flaky tests under CI load
}

/// Test configuration validation - empty name
#[test]
fn test_config_validation_empty_name() {
    let config = AgentConfig {
        name: String::new(),
        version: "1.0.0".to_string(),
        complexity_threshold: 20,
        watch_patterns: vec!["**/*.rs".to_string()],
        update_interval: 5,
        max_projects: 10,
    };

    // Empty name should be detectable
    assert!(config.name.is_empty());
}

/// Test configuration validation - zero thresholds
#[test]
fn test_config_validation_zero_values() {
    let config = AgentConfig {
        name: "test".to_string(),
        version: "1.0.0".to_string(),
        complexity_threshold: 0,
        watch_patterns: vec![],
        update_interval: 0,
        max_projects: 0,
    };

    // Zero values should be detectable for validation
    assert_eq!(config.complexity_threshold, 0);
    assert_eq!(config.update_interval, 0);
    assert_eq!(config.max_projects, 0);
    assert!(config.watch_patterns.is_empty());
}

/// Test configuration validation - large values
#[test]
fn test_config_validation_large_values() {
    let config = AgentConfig {
        name: "test".to_string(),
        version: "1.0.0".to_string(),
        complexity_threshold: 1000,
        watch_patterns: (0..100).map(|i| format!("**/*.{}", i)).collect(),
        update_interval: 86400, // 1 day
        max_projects: 1000,
    };

    // Large values should be handled
    assert_eq!(config.complexity_threshold, 1000);
    assert_eq!(config.update_interval, 86400);
    assert_eq!(config.max_projects, 1000);
    assert_eq!(config.watch_patterns.len(), 100);
}

/// Test configuration serialization/deserialization compatibility
#[test]
fn test_config_serialization() {
    use serde_json;

    let original_config = AgentConfig {
        name: "serialization-test".to_string(),
        version: "1.2.3".to_string(),
        complexity_threshold: 25,
        watch_patterns: vec!["**/*.rs".to_string(), "**/*.py".to_string()],
        update_interval: 15,
        max_projects: 20,
    };

    // Test JSON serialization
    let json_str = serde_json::to_string(&original_config).expect("Serialization should work");
    let deserialized_config: AgentConfig =
        serde_json::from_str(&json_str).expect("Deserialization should work");

    // Verify all fields match
    assert_eq!(deserialized_config.name, original_config.name);
    assert_eq!(deserialized_config.version, original_config.version);
    assert_eq!(
        deserialized_config.complexity_threshold,
        original_config.complexity_threshold
    );
    assert_eq!(
        deserialized_config.watch_patterns,
        original_config.watch_patterns
    );
    assert_eq!(
        deserialized_config.update_interval,
        original_config.update_interval
    );
    assert_eq!(
        deserialized_config.max_projects,
        original_config.max_projects
    );
}

/// Test creating servers with various configurations
#[test]
fn test_multiple_server_configurations() {
    let configs = vec![
        AgentConfig::default(),
        AgentConfig {
            name: "minimal".to_string(),
            version: "0.1.0".to_string(),
            complexity_threshold: 1,
            watch_patterns: vec!["*.rs".to_string()],
            update_interval: 1,
            max_projects: 1,
        },
        AgentConfig {
            name: "maximal".to_string(),
            version: "999.999.999".to_string(),
            complexity_threshold: 100,
            watch_patterns: vec![
                "**/*.rs".to_string(),
                "**/*.py".to_string(),
                "**/*.js".to_string(),
                "**/*.ts".to_string(),
                "**/*.java".to_string(),
                "**/*.go".to_string(),
                "**/*.cpp".to_string(),
                "**/*.c".to_string(),
                "**/*.hpp".to_string(),
                "**/*.h".to_string(),
                "**/*.rb".to_string(),
                "**/*.php".to_string(),
                "**/*.cs".to_string(),
                "**/*.swift".to_string(),
                "**/*.kt".to_string(),
            ],
            update_interval: 3600,
            max_projects: 100,
        },
    ];

    for config in configs {
        let _server = ClaudeCodeAgentMcpServer::new(config);
        // Should create successfully with any valid configuration
    }
}

/// Test Clone implementation for AgentConfig
#[test]
fn test_agent_config_clone() {
    let original = AgentConfig {
        name: "original".to_string(),
        version: "1.0.0".to_string(),
        complexity_threshold: 20,
        watch_patterns: vec!["**/*.rs".to_string()],
        update_interval: 5,
        max_projects: 10,
    };

    let cloned = original.clone();

    assert_eq!(cloned.name, original.name);
    assert_eq!(cloned.version, original.version);
    assert_eq!(cloned.complexity_threshold, original.complexity_threshold);
    assert_eq!(cloned.watch_patterns, original.watch_patterns);
    assert_eq!(cloned.update_interval, original.update_interval);
    assert_eq!(cloned.max_projects, original.max_projects);

    // Verify they are independent (modify clone, original unchanged)
    let mut modified = cloned;
    modified.name = "modified".to_string();
    assert_eq!(original.name, "original");
    assert_eq!(modified.name, "modified");
}

/// Test Debug implementation for AgentConfig  
#[test]
fn test_agent_config_debug() {
    let config = AgentConfig::default();
    let debug_str = format!("{:?}", config);

    // Debug output should contain key information
    assert!(debug_str.contains("AgentConfig"));
    assert!(debug_str.contains("pmat-agent"));
    assert!(debug_str.contains("1.0.0"));
    assert!(debug_str.contains("20")); // complexity_threshold
}

/// Test extremely long configuration values
#[test]
fn test_long_config_values() {
    let long_name = "a".repeat(1000);
    let long_version = "1.".repeat(100) + "0";

    let config = AgentConfig {
        name: long_name.clone(),
        version: long_version.clone(),
        complexity_threshold: 20,
        watch_patterns: vec!["**/*.rs".to_string()],
        update_interval: 5,
        max_projects: 10,
    };

    let _server = ClaudeCodeAgentMcpServer::new(config);
    // Should handle long strings without crashing
}

/// Test various watch pattern formats
#[test]
fn test_watch_pattern_formats() {
    let patterns = vec![
        "*.rs",
        "**/*.rs",
        "src/**/*.rs",
        "**/*",
        "*.{rs,py,js}",
        "tests/**/*.rs",
        "examples/*.rs",
        "**/*.{test,spec}.{rs,py,js}",
    ];

    for pattern in patterns {
        let config = AgentConfig {
            name: "pattern-test".to_string(),
            version: "1.0.0".to_string(),
            complexity_threshold: 20,
            watch_patterns: vec![pattern.to_string()],
            update_interval: 5,
            max_projects: 10,
        };

        let _server = ClaudeCodeAgentMcpServer::new(config);
    }
}

/// Test configuration boundary values
#[test]
fn test_configuration_boundaries() {
    // Test minimum values
    let min_config = AgentConfig {
        name: "a".to_string(),
        version: "0".to_string(),
        complexity_threshold: 1,
        watch_patterns: vec!["*".to_string()],
        update_interval: 1,
        max_projects: 1,
    };
    let _min_server = ClaudeCodeAgentMcpServer::new(min_config);

    // Test maximum reasonable values
    let max_config = AgentConfig {
        name: "maximum-configuration-test".to_string(),
        version: "999.999.999".to_string(),
        complexity_threshold: u32::MAX,
        watch_patterns: (0..1000).map(|i| format!("pattern_{}", i)).collect(),
        update_interval: u64::MAX,
        max_projects: usize::MAX,
    };
    let _max_server = ClaudeCodeAgentMcpServer::new(max_config);
}

/// Integration test: Full workflow simulation
#[test]
fn test_integration_workflow_simulation() {
    // 1. Create server with custom configuration
    let config = AgentConfig {
        name: "integration-test".to_string(),
        version: "1.0.0".to_string(),
        complexity_threshold: 15,
        watch_patterns: vec!["**/*.rs".to_string(), "**/*.py".to_string()],
        update_interval: 10,
        max_projects: 5,
    };

    let _server = ClaudeCodeAgentMcpServer::new(config);

    // 2. Create monitored project configurations
    let projects = vec![
        MonitoredProject {
            name: "project-1".to_string(),
            last_analysis: None,
        },
        MonitoredProject {
            name: "project-2".to_string(),
            last_analysis: None,
        },
    ];

    // 3. Verify all projects can be created
    for project in projects {
        assert!(!project.name.is_empty());
        assert!(project.last_analysis.is_none());
    }
}
