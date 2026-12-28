#![cfg_attr(coverage_nightly, coverage(off))]
use crate::cli::DagType;
use crate::models::churn::CodeChurnAnalysis;
use crate::models::dag::DependencyGraph;
use crate::models::template::TemplateResource;
use crate::services::cache::base::CacheStrategy;
use crate::services::context::FileContext;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, UNIX_EPOCH};

// ── Struct / type definitions ────────────────────────────────────────

/// AST cache strategy – file modification tracking.
#[derive(Clone)]
pub struct AstCacheStrategy;

/// Template cache strategy – embedded, immutable resources.
#[derive(Clone)]
pub struct TemplateCacheStrategy;

/// DAG cache strategy – dependency graph analysis results.
#[derive(Clone)]
pub struct DagCacheStrategy;

/// Code churn cache strategy – Git commit tracking.
#[derive(Clone)]
pub struct ChurnCacheStrategy;

/// Git statistics cache strategy – repository metadata.
#[derive(Clone)]
pub struct GitStatsCacheStrategy;

/// Git repository statistics structure.
///
/// Contains metadata about a Git repository including commit count,
/// authors, current branch, and HEAD commit SHA.
#[derive(Clone)]
pub struct GitStats {
    pub head_commit: String,
}

// ── Impl includes ────────────────────────────────────────────────────

include!("strategies_ast.rs");
include!("strategies_template.rs");
include!("strategies_dag.rs");
include!("strategies_git.rs");
include!("strategies_tests.rs");
