//! Helper functions for working with AstItem enum in MCP integration
//!
//! This module provides utility functions to extract information from AstItem
//! enum variants, avoiding direct field access which doesn't work on enums.
//!
//! ## Module Organization
//! - Main file: imports, extraction functions, type predicates
//! - `ast_item_helpers_tests.rs`: comprehensive unit tests

use crate::services::context::AstItem;

/// Extract the name from an AstItem
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub fn extract_name(item: &AstItem) -> String {
    match item {
        AstItem::Function { name, .. } => name.clone(),
        AstItem::Struct { name, .. } => name.clone(),
        AstItem::Enum { name, .. } => name.clone(),
        AstItem::Trait { name, .. } => name.clone(),
        AstItem::Impl { type_name, .. } => type_name.clone(),
        AstItem::Use { path, .. } => path.clone(),
        AstItem::Module { name, .. } => name.clone(),
        AstItem::Import { module, .. } => module.clone(),
    }
}

/// Extract the kind/type as a string from an AstItem
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub fn extract_kind(item: &AstItem) -> String {
    match item {
        AstItem::Function { .. } => "function".to_string(),
        AstItem::Struct { .. } => "struct".to_string(),
        AstItem::Enum { .. } => "enum".to_string(),
        AstItem::Trait { .. } => "trait".to_string(),
        AstItem::Impl { .. } => "impl".to_string(),
        AstItem::Use { .. } => "use".to_string(),
        AstItem::Module { .. } => "module".to_string(),
        AstItem::Import { .. } => "import".to_string(),
    }
}

/// Calculate a simple complexity score for an AstItem
/// This is a basic heuristic; real complexity should come from analysis
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub fn extract_complexity(item: &AstItem) -> u32 {
    match item {
        AstItem::Function { .. } => 5,
        AstItem::Impl { .. } => 3,
        AstItem::Struct { .. } => 2,
        AstItem::Enum { .. } => 2,
        AstItem::Trait { .. } => 2,
        AstItem::Module { .. } => 1,
        AstItem::Use { .. } => 1,
        AstItem::Import { .. } => 1,
    }
}

/// What the MCP tool that analyzes one language says of itself.
#[cfg(any(feature = "java-ast", feature = "scala-ast"))]
pub(super) fn language_tool(language: &str) -> super::ToolMetadata {
    use super::ToolMetadata;
    use serde_json::json;

    ToolMetadata {
        name: format!("analyze_{}", language.to_lowercase()),
        description: format!(
            "Analyzes {language} source code for complexity, structure, and quality metrics."
        ),
        input_schema: json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": format!("Path to {language} file or directory to analyze")
                },
                "max_depth": {
                    "type": "number",
                    "description": "Maximum depth for recursive directory analysis",
                    "default": 3
                },
                "include_metrics": {
                    "type": "boolean",
                    "description": "Include detailed complexity metrics",
                    "default": true
                },
                "include_ast": {
                    "type": "boolean",
                    "description": "Include AST items in result",
                    "default": false
                }
            },
            "required": ["path"]
        }),
    }
}

// --- Tests (included from separate file) ---
include!("ast_item_helpers_tests.rs");
