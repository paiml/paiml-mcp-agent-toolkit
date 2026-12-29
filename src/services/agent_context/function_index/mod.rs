#![cfg_attr(coverage_nightly, coverage(off))]
//! Function Index - RAG Index for Agent Context
//!
//! Builds a searchable index of all functions in a project with quality annotations.

mod build;
pub(crate) mod helpers;
pub(crate) mod scale_guard;
pub(crate) mod sqlite_backend;
mod types;

pub(crate) use build::path_slice_hash;
pub use scale_guard::verify_db_scale;
pub use types::{
    AgentContextIndex, FreshnessStatus, FunctionEntry, GraphMetrics, IndexManifest, IndexStats,
    QualityMetrics, TDG_SCALE,
};
pub(crate) use types::{DefinitionType, GIT_DISCOVERY_ENV};

// Re-export items used by sibling test modules (query/tests.rs)
#[cfg(test)]
pub(crate) use helpers::{
    build_call_graph, build_indices, compute_graph_metrics, compute_name_frequency,
};

#[cfg(test)]
mod sqlite_falsification_tests;
#[cfg(test)]
mod sqlite_falsification_tests_part2;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_index_file_filter;
