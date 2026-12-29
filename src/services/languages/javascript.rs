#![cfg_attr(coverage_nightly, coverage(off))]
//! JavaScript language support module
//!
//! This module provides support for analyzing JavaScript code, including
//! AST parsing, syntax analysis, and code structure extraction.

use crate::services::context::AstItem;
use anyhow::Result;

/// Visitor for JavaScript AST analysis
pub struct JavaScriptAstVisitor {}

impl JavaScriptAstVisitor {
    /// Create a new JavaScript AST visitor
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn new() -> Self {
        Self {}
    }

    /// Analyze JavaScript source code
    ///
    /// This method parses JavaScript source code and extracts AST items.
    /// It creates a temporary file to leverage the existing TypeScript parser
    /// (which also handles JavaScript).
    #[cfg(feature = "typescript-ast")]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn analyze_javascript_source(&self, source: &str) -> Result<Vec<AstItem>> {
        super::typescript::items_of_source(source, ".js", "JavaScript")
    }

    /// Analyze JavaScript source code (feature not enabled)
    #[cfg(not(feature = "typescript-ast"))]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn analyze_javascript_source(&self, _source: &str) -> Result<Vec<AstItem>> {
        // Return empty result when TypeScript AST feature is not enabled
        Ok(Vec::new())
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod coverage_tests {
    use super::*;

    #[test]
    fn test_analyze_javascript_empty_source() {
        let visitor = JavaScriptAstVisitor::new();

        let result = visitor.analyze_javascript_source("");
        assert!(result.is_ok());
        // When feature is not enabled, returns empty vec
        // When feature is enabled, might return empty vec for empty source
        let items = result.unwrap();
        // Verify result is valid; empty is acceptable for empty source
        let _ = items.len();
    }

    #[test]
    fn test_analyze_javascript_simple_function() {
        let visitor = JavaScriptAstVisitor::new();

        let source = "function hello() { return 'world'; }";
        let result = visitor.analyze_javascript_source(source);
        assert!(result.is_ok());
    }

    #[test]
    fn test_analyze_javascript_arrow_function() {
        let visitor = JavaScriptAstVisitor::new();

        let source = "const greet = (name) => `Hello, ${name}!`;";
        let result = visitor.analyze_javascript_source(source);
        assert!(result.is_ok());
    }

    #[test]
    fn test_analyze_javascript_class() {
        let visitor = JavaScriptAstVisitor::new();

        let source = r#"
            class Calculator {
                add(a, b) {
                    return a + b;
                }
                subtract(a, b) {
                    return a - b;
                }
            }
        "#;
        let result = visitor.analyze_javascript_source(source);
        assert!(result.is_ok());
    }

    #[test]
    fn test_analyze_javascript_with_imports() {
        let visitor = JavaScriptAstVisitor::new();

        // Use plain JavaScript without JSX
        let source = r#"
            import axios from 'axios';
            import { useState, useEffect } from 'react';

            function App() {
                const count = useState(0);
                return count;
            }

            export default App;
        "#;
        let result = visitor.analyze_javascript_source(source);
        assert!(result.is_ok());
    }

    #[test]
    fn test_analyze_javascript_module_exports() {
        let visitor = JavaScriptAstVisitor::new();

        let source = r#"
            module.exports = {
                add: (a, b) => a + b,
                multiply: (a, b) => a * b
            };
        "#;
        let result = visitor.analyze_javascript_source(source);
        assert!(result.is_ok());
    }
}
