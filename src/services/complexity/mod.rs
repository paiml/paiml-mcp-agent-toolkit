#![cfg_attr(coverage_nightly, coverage(off))]
//! Zero-overhead complexity analysis system
//!
//! This module provides code complexity analysis without increasing binary size
//! beyond 2% by leveraging existing AST infrastructure. It calculates multiple
//! complexity metrics including cyclomatic, cognitive, and nesting complexity.
//!
//! ## Key Features
//!
//! - **`McCabe` Cyclomatic Complexity**: Measures the number of linearly independent paths
//! - **Cognitive Complexity**: Sonar method for measuring how hard code is to understand
//! - **Nesting Depth**: Maximum depth of nested control structures
//! - **Halstead Metrics**: Software science metrics for program complexity

pub mod aggregation;
pub mod analysis;
pub mod formatting;
pub mod rules;
pub mod types;
pub mod uncached;

// Re-export all public types and functions
pub use aggregation::{aggregate_results, aggregate_results_with_thresholds};
pub use formatting::{format_as_sarif, format_complexity_report, format_complexity_summary};
pub use rules::{CognitiveComplexityRule, ComplexityRule, CyclomaticComplexityRule};
pub use types::{
    ClassComplexity, ComplexityHotspot, ComplexityMetrics, ComplexityReport, ComplexitySummary,
    ComplexityThresholds, FileComplexityMetrics, FunctionComplexity, HalsteadMetrics, Violation,
};
pub use uncached::analyze_file_complexity_uncached;

#[cfg(test)]
mod tests;
