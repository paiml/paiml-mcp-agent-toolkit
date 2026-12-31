//! MCP Documentation Checker
//!
//! TICKET: PMAT-7001 Phase 2 (GREEN)
//!
//! This module validates that MCP tools have complete, accurate documentation
//! including tool descriptions, parameter schemas, and non-generic text.

#![cfg_attr(coverage_nightly, coverage(off))]
use super::generic_detector::is_generic_description;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// MCP tool definition (simplified for validation)
#[derive(Debug, Clone)]
pub(crate) struct McpToolDefinition {
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) input_schema: Value,
}

/// MCP documentation validation report
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct McpDocumentationReport {
    pub(crate) tool_name: String,
    pub(crate) has_description: bool,
    pub(crate) description_length: usize,
    pub(crate) description_is_generic: bool,
    pub(crate) has_input_schema: bool,
    pub(crate) parameters: Vec<ParameterReport>,
    pub(crate) issues: Vec<String>,
}

/// Parameter documentation report
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ParameterReport {
    pub(crate) name: String,
    pub(crate) has_description: bool,
    pub(crate) description: String,
    pub(crate) description_is_generic: bool,
    pub(crate) has_type: bool,
    pub(crate) param_type: String,
    pub(crate) is_required: bool,
    pub(crate) has_default: bool,
    pub(crate) issues: Vec<String>,
}

/// The fewest bytes of a description that says something.
const MIN_DESCRIPTION: usize = 20;

impl McpDocumentationReport {
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    /// Is valid.
    pub(crate) fn is_valid(&self) -> bool {
        self.has_description
            && self.description_length >= MIN_DESCRIPTION
            && !self.description_is_generic
            && self.has_input_schema
            && self.parameters.iter().all(|p| p.is_valid())
            && self.issues.is_empty()
    }

    /// The issues of the tool and of all its parameters.
    pub(crate) fn all_issues(&self) -> Vec<String> {
        let of_parameters = self.parameters.iter().flat_map(|p| &p.issues);
        self.issues.iter().chain(of_parameters).cloned().collect()
    }
}

impl ParameterReport {
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    /// Is valid.
    pub(crate) fn is_valid(&self) -> bool {
        self.has_description
            && !self.description_is_generic
            && self.has_type
            && self.issues.is_empty()
    }
}

include!("mcp_checker_validation.rs");
include!("mcp_checker_definitions.rs");
include!("mcp_checker_tests.rs");
