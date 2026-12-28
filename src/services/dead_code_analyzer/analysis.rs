//! Core analysis logic for dead code detection.
//!
//! Contains the main `DeadCodeAnalyzer` struct, classification functions,
//! and pure utility functions for reachability and dead code identification.

use super::cfg_detection::is_cfg_gated;
use super::types::{DeadCodeItem, DeadCodeReport, DeadCodeSummary, DeadCodeType};
use std::path::Path;

/// Main dead code analyzer
pub struct DeadCodeAnalyzer;

// Constructor
include!("analysis_core.rs");

// analyze_project_context
include!("analysis_project_context.rs");

// analyze_with_ranking, aggregate_by_file
include!("analysis_ranking.rs");

// Unit tests, pure function tests, property tests
include!("analysis_tests.rs");
