#![cfg_attr(coverage_nightly, coverage(off))]
//! Complexity Pattern Recognition - Phase 5 Day 13
//!
//! Pattern-based algorithmic complexity detection for common code patterns
//! including loops, recursion, and data structure operations.

use crate::models::complexity_bound::{ComplexityBound, ComplexityFlags, RecurrenceRelation};
use std::collections::HashMap;

/// Pattern matcher for algorithmic complexity analysis
pub struct ComplexityPatternMatcher {
    patterns: HashMap<String, ComplexityPattern>,
}

/// A complexity pattern that can be matched against AST nodes
#[derive(Debug, Clone)]
pub struct ComplexityPattern {
    pub name: String,
    pub description: String,
    pub complexity: ComplexityBound,
    pub pattern_type: PatternType,
}

#[derive(Debug, Clone)]
/// Type classification for pattern.
pub enum PatternType {
    /// Single loop over collection
    LinearIteration,
    /// Nested loops
    NestedLoops { depth: u32 },
    /// Binary search pattern
    BinarySearch,
    /// Divide and conquer
    DivideAndConquer { divisions: u32 },
    /// Dynamic programming
    DynamicProgramming,
    /// Recursive pattern
    Recursive(RecurrenceRelation),
    /// Hash table operations
    HashTableOp,
    /// Tree traversal
    TreeTraversal,
    /// Graph algorithm
    GraphAlgorithm { vertices: bool, edges: bool },
}

impl ComplexityPatternMatcher {
    /// Create a new pattern matcher with built-in patterns
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn new() -> Self {
        let mut patterns = HashMap::new();

        // Linear patterns
        patterns.insert(
            "linear_iteration".to_string(),
            ComplexityPattern {
                name: "Linear Iteration".to_string(),
                description: "Single loop over collection".to_string(),
                complexity: ComplexityBound::linear()
                    .with_confidence(90)
                    .with_flags(ComplexityFlags::WORST_CASE),
                pattern_type: PatternType::LinearIteration,
            },
        );

        // Quadratic patterns
        patterns.insert(
            "nested_loops_2".to_string(),
            ComplexityPattern {
                name: "Nested Loops (Depth 2)".to_string(),
                description: "Two nested loops over same collection".to_string(),
                complexity: ComplexityBound::quadratic()
                    .with_confidence(85)
                    .with_flags(ComplexityFlags::WORST_CASE),
                pattern_type: PatternType::NestedLoops { depth: 2 },
            },
        );

        // Logarithmic patterns
        patterns.insert(
            "binary_search".to_string(),
            ComplexityPattern {
                name: "Binary Search".to_string(),
                description: "Divide search space by 2 each iteration".to_string(),
                complexity: ComplexityBound::logarithmic()
                    .with_confidence(95)
                    .with_flags(ComplexityFlags::WORST_CASE | ComplexityFlags::PROVEN),
                pattern_type: PatternType::BinarySearch,
            },
        );

        // Linearithmic patterns
        patterns.insert(
            "merge_sort".to_string(),
            ComplexityPattern {
                name: "Merge Sort".to_string(),
                description: "Divide and conquer with linear merge".to_string(),
                complexity: ComplexityBound::linearithmic()
                    .with_confidence(95)
                    .with_flags(ComplexityFlags::WORST_CASE | ComplexityFlags::PROVEN),
                pattern_type: PatternType::DivideAndConquer { divisions: 2 },
            },
        );

        // Hash table operations
        patterns.insert(
            "hash_lookup".to_string(),
            ComplexityPattern {
                name: "Hash Table Lookup".to_string(),
                description: "Average case constant time lookup".to_string(),
                complexity: ComplexityBound::constant()
                    .with_confidence(80)
                    .with_flags(ComplexityFlags::AVERAGE_CASE | ComplexityFlags::AMORTIZED),
                pattern_type: PatternType::HashTableOp,
            },
        );

        Self { patterns }
    }
}

impl Default for ComplexityPatternMatcher {
    fn default() -> Self {
        Self::new()
    }
}

/// Complexity analysis result
#[derive(Debug)]
pub struct ComplexityAnalysisResult {
    pub time_complexity: ComplexityBound,
    pub space_complexity: ComplexityBound,
    pub matched_patterns: Vec<String>,
    pub confidence: u8,
    pub notes: Vec<String>,
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pattern_matcher_creation() {
        let matcher = ComplexityPatternMatcher::new();
        assert!(matcher.patterns.contains_key("linear_iteration"));
        assert!(matcher.patterns.contains_key("binary_search"));
        assert!(matcher.patterns.contains_key("merge_sort"));
    }
}
