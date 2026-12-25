#![allow(unused)]
#![cfg_attr(coverage_nightly, coverage(off))]
//! Lightweight provability analysis using abstract interpretation
//!
//! This module provides fast, incremental provability analysis using abstract
//! interpretation techniques instead of heavyweight SMT solvers. It analyzes
//! code properties like null safety, bounds checking, aliasing, and purity
//! to compute a provability score that feeds into the TDG calculation.
//!
//! # Approach
//!
//! The analyzer uses abstract domains to track program properties:
//! - **Nullability Analysis**: Tracks potential null/undefined values
//! - **Interval Analysis**: Bounds checking and numeric ranges
//! - **Alias Analysis**: Detects potential aliasing issues
//! - **Purity Analysis**: Identifies side-effect free functions
//!
//! # Abstract Interpretation
//!
//! Instead of precise symbolic execution, we use:
//! - **Lattice-based Domains**: Fast join/meet operations
//! - **Widening**: Ensures termination for loops
//! - **Incremental Analysis**: Only re-analyze changed functions
//! - **Caching**: Persistent results across analysis runs
//!
//! # Integration with TDG
//!
//! The provability score (0.0-1.0) is converted to a factor (0.0-5.0) for TDG:
//! - Higher provability → Lower TDG score (more maintainable code)
//! - Lower provability → Higher TDG score (harder to reason about)
//!
//! # Example
//!
//! ```rust
//! use pmat::services::lightweight_provability_analyzer::{
//!     LightweightProvabilityAnalyzer, FunctionId
//! };
//!
//! # async fn example() -> Result<(), Box<dyn std::error::Error>> {
//! let analyzer = LightweightProvabilityAnalyzer::new();
//!
//! // Analyze specific functions incrementally
//! let changed_functions = vec![
//!     FunctionId {
//!         file_path: "src/main.rs".to_string(),
//!         function_name: "process_data".to_string(),
//!         line_number: 42,
//!     }
//! ];
//!
//! let summaries = analyzer.analyze_incrementally(&changed_functions).await;
//!
//! for summary in summaries {
//!     println!("Provability score: {:.2}", summary.provability_score);
//!     println!("Verified properties:");
//!     for prop in &summary.verified_properties {
//!         println!("  - {:?} (confidence: {:.0}%)",
//!                  prop.property_type, prop.confidence * 100.0);
//!     }
//! }
//! # Ok(())
//! # }
//! ```

use std::sync::Arc;

use dashmap::DashMap;
use serde::{Deserialize, Serialize};

/// Lightweight Provability Analyzer using Abstract Interpretation
/// Replaces heavyweight SMT solver approach with dataflow analysis
pub struct LightweightProvabilityAnalyzer {
    abstract_interpreter: AbstractInterpreter,
    proof_cache: Arc<DashMap<FunctionId, ProofSummary>>,
    current_version: u64,
    /// Directory that a relative [`FunctionId::file_path`] is resolved against.
    ///
    /// `FunctionId::file_path` is a *display* path — `discover_project_functions`
    /// strips the project prefix so reports read `src/lib.rs`, not
    /// `/home/u/proj/src/lib.rs`. Reading that string back with
    /// `std::fs::read_to_string` therefore resolved it against the **process
    /// working directory**, so `analyze provability -p /some/proj` scored every
    /// function 20% (the no-evidence baseline for an empty source snippet)
    /// whenever the shell was not already sitting in `/some/proj` — a 4.5x
    /// swing in the reported mean decided by the caller's cwd alone. Set this
    /// to the analyzed project root and the analyzer reads the same bytes from
    /// anywhere. `None` means "paths are already resolvable as given".
    project_root: Option<std::path::PathBuf>,
}

#[derive(Clone, Debug, Hash, Eq, PartialEq)]
/// Function id.
pub struct FunctionId {
    pub file_path: String,
    pub function_name: String,
    pub line_number: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
/// Summary of proof analysis.
pub struct ProofSummary {
    pub provability_score: f64,
    pub verified_properties: Vec<VerifiedProperty>,
    pub analysis_time_us: u128,
    pub version: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
/// Verified property.
pub struct VerifiedProperty {
    pub property_type: PropertyType,
    pub confidence: f64,
    pub evidence: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
/// Type classification for property.
pub enum PropertyType {
    NullSafety,
    BoundsCheck,
    NoAliasing,
    PureFunction,
    MemorySafety,
    ThreadSafety,
}

/// Abstract domain for property analysis
#[derive(Clone, Debug)]
pub struct PropertyDomain {
    pub nullability: NullabilityLattice,
    pub bounds: IntervalLattice,
    pub aliasing: AliasLattice,
    pub purity: PurityLattice,
}

#[derive(Clone, Debug, PartialEq)]
/// Nullability lattice.
pub enum NullabilityLattice {
    Top,       // Unknown
    NotNull,   // Definitely not null
    MaybeNull, // Possibly null
    Null,      // Definitely null
    Bottom,    // Unreachable
}

#[derive(Clone, Debug)]
/// Interval lattice.
pub struct IntervalLattice {
    pub lower: Option<i64>,
    pub upper: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
/// Alias lattice.
pub enum AliasLattice {
    Top,       // Unknown aliasing
    NoAlias,   // No aliasing
    MayAlias,  // May have aliases
    MustAlias, // Definitely aliases
    Bottom,    // Unreachable
}

#[derive(Clone, Debug, PartialEq)]
/// Purity lattice.
pub enum PurityLattice {
    Top,         // Unknown purity
    Pure,        // Pure function
    ReadOnly,    // Only reads state
    WriteLocal,  // Only writes local state
    WriteGlobal, // Writes global state
    Bottom,      // Unreachable
}

/// Abstract interpreter.
pub struct AbstractInterpreter {
    analysis_depth: usize,
}

/// The depth `LightweightProvabilityAnalyzer::new` builds itself with.
///
/// It is a constant, not a setting: scoring reads each function's source once
/// and `AbstractInterpreter::analyze_iteration` has no caller, so there is no
/// loop for a depth to bound. `analyze provability --analysis-depth` used to
/// accept any number and change nothing; it is refused now, and this const is
/// the one place the number lives.
pub const ANALYSIS_DEPTH: usize = 10;

// Core analysis: SourceFlags, LightweightProvabilityAnalyzer impl,
// AbstractInterpreter impl, Default impl
include!("lightweight_provability_analyzer_analysis.rs");

// Unit tests and property-based tests
include!("lightweight_provability_analyzer_tests.rs");

/// Only tests need these.
#[cfg(test)]
impl PropertyDomain {
    /// The domain that knows nothing.
    pub fn top() -> Self {
        Self {
            nullability: NullabilityLattice::Top,
            bounds: IntervalLattice {
                lower: None,
                upper: None,
            },
            aliasing: AliasLattice::Top,
            purity: PurityLattice::Top,
        }
    }
}
