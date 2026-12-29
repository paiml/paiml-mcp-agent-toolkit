use crate::mcp_integration::ast_item_helpers::{
    extract_complexity, extract_kind, extract_name, language_tool,
};
use crate::mcp_integration::{McpError, McpTool, ToolMetadata};
use crate::services::languages::java::JavaAstVisitor;
use crate::utils::path_validator::PathValidator;
use anyhow::Result;
use async_trait::async_trait;
use serde_json::{json, Value};
use std::path::PathBuf;
use tokio::fs;
use tracing::{info, warn};

/// Analyzes Java source code for complexity and structure
pub struct JavaAnalysisTool {}

impl JavaAnalysisTool {
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    /// Create a new instance.
    pub fn new() -> Self {
        Self {}
    }
}

// JavaAnalysisTool McpTool impl, analyze_java_file, analyze_java_directory, find_java_files
include!("java_tools_analysis.rs");

// Tests
include!("java_tools_tests.rs");
