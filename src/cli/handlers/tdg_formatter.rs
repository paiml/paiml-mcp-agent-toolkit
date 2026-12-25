#![cfg_attr(coverage_nightly, coverage(off))]
//! Toyota Way: TDG (Technical Debt Gradient) Formatting Handler
//! Complexity: Reduced from 16 to individual functions <=8
//! Purpose: TDG report formatting with clean separation of concerns

// Helper functions for markdown section generation (header, summary, hotspots, components)

// Unit tests for TDG formatter markdown output

// Property-based tests using proptest for TDG formatter invariants
include!("tdg_formatter_proptests.rs");
