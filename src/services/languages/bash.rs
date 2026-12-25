#![cfg_attr(coverage_nightly, coverage(off))]
//! Bash/Shell Script Analysis Support for PMAT
//!
//! This module provides Bash-specific analysis capabilities using lexical analysis
//! and partial AST extraction for shell scripts within static analysis constraints.

#[cfg(feature = "shell-ast")]
use crate::services::context::AstItem;
use std::path::{Path, PathBuf};

/// Bash script analyzer that extracts shell-specific information
pub struct BashScriptAnalyzer {
    items: Vec<AstItem>,
    _file_path: PathBuf,
    script_name: String,
    function_count: usize,
    variable_count: usize,
    command_count: usize,
}

// BashScriptAnalyzer methods: function extraction, variable analysis, command parsing, control flow
include!("bash_analysis.rs");

// BashComplexityAnalyzer methods: cyclomatic/cognitive complexity, pipeline and conditional analysis

// ShellSafetyAnalyzer and ShellCommandParser methods: safety checks, security, best practices, parsing

// Unit tests and property tests for all bash analyzers
include!("bash_tests.rs");
