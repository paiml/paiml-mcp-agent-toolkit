#![cfg_attr(coverage_nightly, coverage(off))]
//! Foundation Layer: Real-time Monitoring Engine
//!
//! Phase 1 Implementation (Months 1-3)
//! Practical monitoring using proven technologies

// Re-export dashmap for metrics storage
pub use dashmap::DashMap;

// Property-based tests
include!("foundation_property_tests.rs");

// Coverage tests - analyze_incremental, edge cases, concurrency
include!("foundation_coverage_tests_part2.rs");
