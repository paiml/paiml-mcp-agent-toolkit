// Tool functions for MCP protocol - split for file health (CB-040)

use crate::qdd::{
    CodeType, CreateSpec, Parameter, QddOperation, QddTool, QualityProfile, RefactorSpec,
};
use anyhow::Result;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

// Include split modules
include!("analysis_tools.rs");
include!("quality_tools.rs");
include!("git_tools.rs");
include!("context_tools.rs");
include!("qdd_tools.rs");

// Tests
#[cfg(test)]
#[path = "../tool_functions_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../tool_functions_unmeasured_gate_tests.rs"]
mod unmeasured_gate_tests;

// The MCP gate and `pmat quality-gate` must run the same checks and disclose
// the same holes.
#[cfg(test)]
#[path = "../tool_functions_gate_parity_tests.rs"]
mod gate_parity_tests;
