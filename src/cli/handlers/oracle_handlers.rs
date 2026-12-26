//! CLI handlers for PMAT Oracle: what rustc, clippy and the tests report about a project,
//! against the quality targets

use crate::cli::commands::{OracleCommands, OracleOutputFormat};
use crate::cli_exit::analysis_error;
use crate::services::oracle::{ConvergenceTargets, PdcaLoop, ProjectMetrics};
use anyhow::Result;
use std::path::Path;

/// Handle oracle command dispatch
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub async fn handle_oracle_command(command: OracleCommands) -> Result<()> {
    match command {
        OracleCommands::Status { path, format } => handle_oracle_status(&path, format).await,
        OracleCommands::Single {
            path,
            format,
            output,
        } => handle_oracle_single(&path, format, output.as_deref()).await,
    }
}

// Command handler implementations (status, single, collect_project_metrics)
include!("oracle_handlers_commands.rs");

// Output formatting functions (text, json, markdown)
include!("oracle_handlers_formatting.rs");

// Unit tests
include!("oracle_handlers_tests.rs");
