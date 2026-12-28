#![cfg_attr(coverage_nightly, coverage(off))]
//! Quality Monitoring Engine for Claude Code Agent Mode
//!
//! PMAT-7002: the settings of the monitor.

use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Configuration for quality monitoring
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QualityMonitorConfig {
    /// Update interval for periodic checks
    pub update_interval: Duration,
    /// Complexity threshold for alerts
    pub complexity_threshold: u32,
    /// File patterns to watch
    pub watch_patterns: Vec<String>,
    /// Debounce interval to avoid excessive notifications
    pub debounce_interval: Duration,
    /// Maximum number of files to analyze per batch
    pub max_batch_size: usize,
}

impl Default for QualityMonitorConfig {
    fn default() -> Self {
        Self {
            update_interval: Duration::from_secs(5),
            complexity_threshold: 20,
            watch_patterns: vec![
                "**/*.rs".to_string(),
                "**/*.py".to_string(),
                "**/*.js".to_string(),
                "**/*.ts".to_string(),
            ],
            debounce_interval: Duration::from_millis(500),
            max_batch_size: 50,
        }
    }
}

// Tests extracted to quality_monitor_tests.rs for file health compliance (CB-040)
#[cfg(test)]
#[path = "quality_monitor_tests.rs"]
mod tests;
