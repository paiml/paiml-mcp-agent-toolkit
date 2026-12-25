#![allow(unused)]
#![cfg_attr(coverage_nightly, coverage(off))]
//! Advanced code similarity detection with entropy analysis
//!
//! Implements multiple algorithms for detecting code clones and similarities:
//! - Winnowing for fingerprinting
//! - AST-based structural similarity
//! - Token-based semantic similarity
//! - Shannon entropy analysis

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

// SimilarityDetector: public API and private helper methods

// Winnowing: fingerprinting algorithm implementation

// TokenAnalyzer and EntropyCalculator: token-based and entropy analysis

// Tests extracted to similarity_tests.rs for file health compliance (CB-040)
#[cfg(test)]
#[path = "similarity_tests.rs"]
mod tests;
