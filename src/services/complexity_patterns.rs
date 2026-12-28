#![cfg_attr(coverage_nightly, coverage(off))]
//! The result of a time and space complexity analysis.

use crate::models::complexity_bound::ComplexityBound;

/// Complexity analysis result
#[derive(Debug)]
pub struct ComplexityAnalysisResult {
    pub time_complexity: ComplexityBound,
    pub space_complexity: ComplexityBound,
    pub confidence: u8,
    pub notes: Vec<String>,
}
