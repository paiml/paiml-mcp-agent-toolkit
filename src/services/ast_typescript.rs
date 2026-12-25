#![cfg_attr(coverage_nightly, coverage(off))]
//! TypeScript AST analysis - MIGRATION IN PROGRESS
//!
//! This module is being migrated to the new unified AST architecture.
//! It now acts as a facade, delegating to the compatibility layer.
//!
//! Migration status: Using compatibility shim
//! Target: server/src/ast/languages/typescript.rs

// Re-export compatibility functions
pub use super::ast_typescript_compat::{
    analyze_javascript_file, analyze_javascript_file_with_classifier, analyze_typescript_file,
    analyze_typescript_file_with_classifier, analyze_typescript_file_with_complexity,
    analyze_typescript_file_with_complexity_and_classifier,
};

// Dispatch parser removed - functionality moved to new AST module

// Keep any other types that were exported
// (The rest of the original implementation is preserved in ast_typescript_compat.rs)

// --- Submodule includes ---
include!("ast_typescript_async_tests.rs");
