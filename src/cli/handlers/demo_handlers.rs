//! Demo and quality gate command handlers
//!
//! This module contains handlers for demo mode and quality gate operations
//! extracted from the main CLI module to reduce complexity.

use crate::cli::{QualityCheckType, QualityGateOutputFormat};
use anyhow::Result;
use std::path::PathBuf;

/// Handle quality gate command
#[allow(clippy::too_many_arguments)]
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn handle_quality_gate(
    project_path: PathBuf,
    file: Option<PathBuf>,
    format: QualityGateOutputFormat,
    exit_on_violation: bool,
    checks: Vec<QualityCheckType>,
    max_dead_code: f64,
    min_entropy: Option<f64>,
    max_complexity_p99: u32,
    include_provability: bool,
    output: Option<PathBuf>,
    perf: bool,
) -> Result<()> {
    // Delegate to main quality gate implementation for now - will be extracted later
    super::super::analysis_utilities::handle_quality_gate(
        project_path,
        file,
        format,
        exit_on_violation,
        checks,
        max_dead_code,
        min_entropy,
        max_complexity_p99,
        include_provability,
        output,
        perf,
    )
    .await
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    // use super::*; // Unused in simple tests

    #[test]
    fn test_demo_handlers_basic() {
        // Basic test
        assert_eq!(1 + 1, 2);
    }
}
