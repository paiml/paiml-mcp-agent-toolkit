#![cfg_attr(coverage_nightly, coverage(off))]
//! TypeScript language support module
//!
//! This module provides support for analyzing TypeScript code, including
//! AST parsing, syntax analysis, and code structure extraction.

use crate::services::context::AstItem;
use anyhow::Result;

#[cfg(feature = "typescript-ast")]
use crate::services::ast_typescript::analyze_typescript_file;

/// Visitor for TypeScript AST analysis
pub struct TypeScriptAstVisitor {}

impl TypeScriptAstVisitor {
    /// Create a new TypeScript AST visitor
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn new() -> Self {
        Self {}
    }

    /// Analyze TypeScript source code
    ///
    /// This method parses TypeScript source code and extracts AST items.
    /// It creates a temporary file to leverage the existing file-based parser.
    #[cfg(feature = "typescript-ast")]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn analyze_typescript_source(&self, source: &str) -> Result<Vec<AstItem>> {
        items_of_source(source, ".ts", "TypeScript")
    }

    /// Analyze TypeScript source code (feature not enabled)
    #[cfg(not(feature = "typescript-ast"))]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn analyze_typescript_source(&self, _source: &str) -> Result<Vec<AstItem>> {
        // Return empty result when TypeScript AST feature is not enabled
        Ok(Vec::new())
    }
}

/// The items of TypeScript or JavaScript source, read through a temporary file.
#[cfg(feature = "typescript-ast")]
pub(super) fn items_of_source(source: &str, suffix: &str, language: &str) -> Result<Vec<AstItem>> {
    // Create temporary file with the extension that names the dialect
    let temp_file = tempfile::Builder::new()
        .suffix(suffix)
        .tempfile()
        .map_err(|e| anyhow::anyhow!("Failed to create temp file: {}", e))?;

    // Write source code to ephemeral file
    std::fs::write(temp_file.path(), source.as_bytes())
        .map_err(|e| anyhow::anyhow!("Failed to write source to temp file: {}", e))?;

    // Use existing file-based parser
    let runtime = tokio::runtime::Runtime::new()
        .map_err(|e| anyhow::anyhow!("Failed to create runtime: {}", e))?;

    runtime.block_on(async {
        let context = analyze_typescript_file(temp_file.path())
            .await
            .map_err(|e| anyhow::anyhow!("{language} parsing failed: {e}"))?;
        Ok(context.items)
    })
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod coverage_tests {
    use super::*;

    #[test]
    fn test_analyze_typescript_empty_source() {
        let visitor = TypeScriptAstVisitor::new();

        let result = visitor.analyze_typescript_source("");
        assert!(result.is_ok());
        // When feature is not enabled, returns empty vec
        // When feature is enabled, might return empty vec for empty source
        let items = result.unwrap();
        // Verify result is valid; empty is acceptable for empty source
        let _ = items.len();
    }

    #[test]
    fn test_analyze_typescript_simple_function() {
        let visitor = TypeScriptAstVisitor::new();

        let source = "function hello(): string { return 'world'; }";
        let result = visitor.analyze_typescript_source(source);
        assert!(result.is_ok());
    }

    #[test]
    fn test_analyze_typescript_interface() {
        let visitor = TypeScriptAstVisitor::new();

        let source = r#"
            interface User {
                id: number;
                name: string;
                email: string;
            }
        "#;
        let result = visitor.analyze_typescript_source(source);
        assert!(result.is_ok());
    }

    #[test]
    fn test_analyze_typescript_class_with_types() {
        let visitor = TypeScriptAstVisitor::new();

        let source = r#"
            class Calculator {
                add(a: number, b: number): number {
                    return a + b;
                }
                subtract(a: number, b: number): number {
                    return a - b;
                }
            }
        "#;
        let result = visitor.analyze_typescript_source(source);
        assert!(result.is_ok());
    }

    #[test]
    fn test_analyze_typescript_generics() {
        let visitor = TypeScriptAstVisitor::new();

        let source = r#"
            function identity<T>(arg: T): T {
                return arg;
            }

            interface Container<T> {
                value: T;
                getValue(): T;
            }
        "#;
        let result = visitor.analyze_typescript_source(source);
        assert!(result.is_ok());
    }

    #[test]
    fn test_analyze_typescript_with_imports() {
        let visitor = TypeScriptAstVisitor::new();

        // Use plain TypeScript without JSX
        let source = r#"
            import axios, { AxiosResponse } from 'axios';
            import type { Config, Options } from './types';

            interface Props {
                name: string;
                count: number;
            }

            const processData = (props: Props): string => {
                const { name, count } = props;
                return `${name}: ${count}`;
            };

            export default processData;
        "#;
        let result = visitor.analyze_typescript_source(source);
        assert!(result.is_ok());
    }

    #[test]
    fn test_analyze_typescript_type_alias() {
        let visitor = TypeScriptAstVisitor::new();

        let source = r#"
            type StringOrNumber = string | number;
            type AsyncResult<T> = Promise<T>;
            type UserCallback = (user: User) => void;
        "#;
        let result = visitor.analyze_typescript_source(source);
        assert!(result.is_ok());
    }

    #[test]
    fn test_analyze_typescript_enum() {
        let visitor = TypeScriptAstVisitor::new();

        let source = r#"
            enum Direction {
                Up = "UP",
                Down = "DOWN",
                Left = "LEFT",
                Right = "RIGHT"
            }
        "#;
        let result = visitor.analyze_typescript_source(source);
        assert!(result.is_ok());
    }
}
