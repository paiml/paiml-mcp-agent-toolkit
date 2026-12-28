#![cfg_attr(coverage_nightly, coverage(off))]
//! Enhanced TypeScript/JavaScript AST visitor that preserves real source locations and qualified names
//!
//! This module provides an enhanced visitor that extracts actual AST information
//! from SWC-parsed TypeScript/JavaScript instead of generating placeholders,
//! enabling MCP tools to query precise code locations and symbol names.

#[cfg(feature = "typescript-ast-swc")]
use crate::services::context::AstItem;
#[cfg(feature = "typescript-ast-swc")]
use std::path::{Path, PathBuf};
#[cfg(feature = "typescript-ast-swc")]
use swc_common::{Span, Spanned};
#[cfg(feature = "typescript-ast-swc")]
use swc_ecma_ast::{
    ClassDecl, ClassMember, ClassMethod, Constructor, DefaultDecl, ExportDecl, ExportDefaultDecl,
    Expr, FnDecl, Function, ImportDecl, KeyValueProp, MethodProp, Module, ModuleDecl, NamedExport,
    ObjectLit, Pat, Prop, PropName, PropOrSpread, ReturnStmt, Stmt, TsEnumDecl, TsInterfaceDecl,
    VarDecl,
};
#[cfg(feature = "typescript-ast-swc")]
use swc_ecma_visit::{Visit, VisitWith};

/// Enhanced TypeScript/JavaScript AST visitor that preserves real source information
#[cfg(feature = "typescript-ast-swc")]
pub struct EnhancedTypeScriptVisitor {
    items: Vec<AstItem>,

    file_path: PathBuf,
    module_path: Vec<String>,
    class_stack: Vec<String>,
}

// Inherent methods: construction, item extraction, and helper utilities
include!("enhanced_typescript_visitor_methods.rs");

// Visit trait implementation: AST node traversal handlers
include!("enhanced_typescript_visitor_visit.rs");

// Tests: unit tests and property-based tests
include!("enhanced_typescript_visitor_tests.rs");
