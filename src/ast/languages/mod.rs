#![cfg_attr(coverage_nightly, coverage(off))]
//! Language-specific AST parsing strategies
//!
//! This module implements the strategy pattern for different programming languages,
//! providing a unified interface for AST parsing and analysis.

use anyhow::Result;
use async_trait::async_trait;
use std::path::Path;

use crate::ast::core::{AstDag, AstKind, NodeFlags, UnifiedAstNode};
use provable_contracts_macros::contract;

#[cfg(feature = "lua-ast")]
pub mod lua;
#[cfg(feature = "python-ast")]
pub mod python;
#[cfg(feature = "typescript-ast")]
pub mod typescript;

/// Whether the parser marked an error in a node that shows in the tree.
#[cfg(any(feature = "lua-ast", feature = "python-ast"))]
pub(crate) fn has_syntax_errors(tree: &tree_sitter::Tree) -> bool {
    fn shows_error(node: tree_sitter::Node) -> bool {
        node.is_error()
            || node.is_missing()
            || node.children(&mut node.walk()).any(shows_error)
    }
    // The flag also covers hidden nodes, so it rules errors out but does not prove them.
    let root = tree.root_node();
    root.has_error() && shows_error(root)
}

/// Trait for language-specific AST parsing strategies
#[async_trait]
pub trait LanguageStrategy: Send + Sync {
    /// Parse a file into a unified AST
    async fn parse_file(&self, path: &Path, content: &str) -> Result<AstDag>;

    /// One name per import; the number is the node's key.
    fn extract_imports(&self, ast: &AstDag) -> Vec<String> {
        let nodes = (0..).zip(ast.nodes.iter());
        nodes
            .filter(|(_, node)| matches!(node.kind, AstKind::Import(_)))
            .map(|(key, _): (usize, _)| format!("import_{key}"))
            .collect()
    }

    /// Extract function definitions
    fn extract_functions(&self, ast: &AstDag) -> Vec<UnifiedAstNode> {
        nodes_where(ast, |node| matches!(node.kind, AstKind::Function(_)))
    }

    /// Extract type definitions (classes, structs, interfaces)
    fn extract_types(&self, ast: &AstDag) -> Vec<UnifiedAstNode> {
        nodes_where(ast, |node| {
            matches!(node.kind, AstKind::Class(_) | AstKind::Type(_))
        })
    }

    /// Cyclomatic and cognitive complexity of the whole file.
    fn calculate_complexity(&self, ast: &AstDag) -> (u32, u32) {
        file_complexity(ast.nodes.iter(), |node| node.flags.has(NodeFlags::CONTROL_FLOW))
    }
}

/// Cyclomatic and cognitive complexity of a file: its decisions, and one more for the first.
#[contract("counting-v1.yaml", equation = "one_more_than_decisions")]
fn file_complexity<N>(nodes: impl Iterator<Item = N>, decides: impl Fn(&N) -> bool) -> (u32, u32) {
    let decisions = nodes.filter(decides).count() as u32;
    (1 + decisions, decisions)
}

fn nodes_where(ast: &AstDag, wanted: fn(&UnifiedAstNode) -> bool) -> Vec<UnifiedAstNode> {
    ast.nodes.iter().filter(|node| wanted(node)).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_has_one_more_path_than_decisions() {
        for (nodes, expected) in [(vec![], (1, 0)), (vec![true, false, true], (3, 2))] {
            assert_eq!(file_complexity(nodes.iter(), |node| **node), expected);
        }
    }
}
