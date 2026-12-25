#![cfg_attr(coverage_nightly, coverage(off))]
//! Unified defect analyzer trait and implementations
//!
//! This module provides the trait and base implementations for analyzing
//! different types of defects in the codebase.

use crate::models::defect_report::Defect;
use anyhow::Result;
use async_trait::async_trait;
use std::path::Path;

/// Configuration for defect analyzers
pub trait AnalyzerConfig: Default + Clone + Send + Sync {}

/// Base trait for all defect analyzers
#[async_trait]
pub trait DefectAnalyzer: Send + Sync {
    /// Configuration type for this analyzer
    type Config: AnalyzerConfig;

    /// Analyze the project and return defects
    async fn analyze(&self, project: &Path, config: Self::Config) -> Result<Vec<Defect>>;
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {}
