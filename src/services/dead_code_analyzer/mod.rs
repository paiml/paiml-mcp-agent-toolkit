#![cfg_attr(coverage_nightly, coverage(off))]
//! Dead code found by text patterns: names that a project declares and never mentions again.
//!
//! The MCP server uses it. `pmat analyze dead-code` asks the Rust compiler instead
//! (`cargo_dead_code_analyzer`).

pub mod analysis;
pub mod cfg_detection;
pub mod types;

// Re-export all public items from submodules
pub use types::{DeadCodeItem, DeadCodeReport, DeadCodeSummary, DeadCodeType, UnreachableBlock};

pub use analysis::DeadCodeAnalyzer;
// Test re-exports removed — tests include!() into analysis.rs scope directly.
