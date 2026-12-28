//! Types, enums, and structs for dead code analysis.

use crate::models::unified_ast::NodeKey;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Dead code analysis report containing all detected dead code segments
///
/// Provides a comprehensive report of unreachable code, unused functions, variables,
/// and classes discovered during analysis. Includes confidence scores and detailed
/// reasoning for each finding.
///
/// # Examples
///
/// ```rust,no_run
/// use pmat::services::dead_code_analyzer::{DeadCodeReport, DeadCodeSummary, DeadCodeItem};
/// use std::collections::HashMap;
///
/// // Create a sample report showing no dead code found
/// let report = DeadCodeReport {
///     dead_functions: vec![],
///     dead_classes: vec![],
///     dead_variables: vec![],
///     unreachable_code: vec![],
///     summary: DeadCodeSummary {
///         total_dead_code_lines: 0,
///         percentage_dead: 0.0,
///         dead_by_type: HashMap::new(),
///         confidence_level: 0.95,
///     },
/// };
///
/// assert_eq!(report.summary.total_dead_code_lines, 0);
/// assert!(report.dead_functions.is_empty());
/// ```
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeadCodeReport {
    /// Functions that are defined but never called
    pub dead_functions: Vec<DeadCodeItem>,
    /// Classes that are defined but never instantiated or referenced
    pub dead_classes: Vec<DeadCodeItem>,
    /// Variables that are declared but never used
    pub dead_variables: Vec<DeadCodeItem>,
    /// Code blocks that are syntactically valid but unreachable
    pub unreachable_code: Vec<UnreachableBlock>,
    /// Statistical summary of the analysis
    pub summary: DeadCodeSummary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
/// Dead code item.
pub struct DeadCodeItem {
    pub node_key: NodeKey,
    pub name: String,
    pub file_path: String,
    pub line_number: u32,
    pub dead_type: DeadCodeType,
    pub confidence: f32,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
/// Type classification for dead code.
pub enum DeadCodeType {
    UnusedFunction,
    UnusedClass,
    UnusedVariable,
    UnreachableCode,
    DeadBranch,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
/// Unreachable block.
pub struct UnreachableBlock {
    pub start_line: u32,
    pub end_line: u32,
    pub file_path: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
/// Summary of dead code analysis.
pub struct DeadCodeSummary {
    pub total_dead_code_lines: usize,
    pub percentage_dead: f32,
    pub dead_by_type: HashMap<String, usize>,
    pub confidence_level: f32,
}
