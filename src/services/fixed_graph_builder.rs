#![cfg_attr(coverage_nightly, coverage(off))]
//! Fixed-size graph builder with intelligent node selection
//!
//! This module creates optimally-sized dependency graphs that respect rendering
//! limitations while preserving the most important structural information.
//! It uses `PageRank` algorithm to identify critical nodes and ensures generated
//! graphs are both informative and renderable.
//!
//! # Problem Solved
//!
//! Large codebases can have thousands of dependencies, making visualization
//! impossible. This builder:
//! - Limits graph size to renderable limits (e.g., Mermaid's 500 edge limit)
//! - Selects the most important nodes using `PageRank` scores
//! - Preserves critical structural relationships
//! - Groups related nodes for better organization
//!
//! # Algorithm
//!
//! 1. **`PageRank` Calculation**: Identify important nodes by connectivity
//! 2. **Node Selection**: Choose top N nodes by `PageRank` score
//! 3. **Edge Filtering**: Keep only edges between selected nodes
//! 4. **Grouping**: Optionally group by module or directory
//! 5. **Simplification**: Remove redundant edges and merge similar nodes

use anyhow::Result;
use std::collections::{BTreeMap, HashMap, HashSet};

use crate::models::dag::{DependencyGraph, Edge, NodeInfo, NodeType};
use crate::services::semantic_naming::SemanticNamer;

/// Configuration for graph building
#[derive(Debug, Clone)]
pub struct GraphConfig {
    pub max_nodes: usize,
    pub max_edges: usize,
}

impl Default for GraphConfig {
    fn default() -> Self {
        Self {
            max_nodes: 20,
            max_edges: 60,
        }
    }
}

/// A fixed-size graph with semantic names
#[derive(Debug, Clone, PartialEq)]
pub struct FixedGraph {
    pub nodes: BTreeMap<String, FixedNode>,
    pub edges: Vec<Edge>,
}

#[derive(Debug, Clone, PartialEq)]
/// Fixed node.
pub struct FixedNode {
    pub id: String,
    pub display_name: String,
    pub node_type: NodeType,
    pub complexity: u64,
}

/// Builds fixed-size graphs with PageRank-based node selection
pub struct FixedGraphBuilder {
    max_nodes: usize,
    max_edges: usize,
    namer: SemanticNamer,
}

// --- Submodule includes ---

include!("fixed_graph_builder_core.rs");
include!("fixed_graph_builder_tests.rs");
