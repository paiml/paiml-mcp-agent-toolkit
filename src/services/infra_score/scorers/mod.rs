#![cfg_attr(coverage_nightly, coverage(off))]
//! Infra-score scorers — 5 base dimensions (100 pts) + 1 bonus (12 pts).
//!
//! Each scorer implements `InfraScorer` and evaluates one dimension
//! of CI/CD infrastructure quality.

pub mod build_reliability;
pub mod deployment_release;
pub mod provable_contracts;
pub mod quality_pipeline;
pub mod supply_chain;
pub mod workflow_architecture;

pub use build_reliability::BuildReliabilityScorer;
pub use deployment_release::DeploymentReleaseScorer;
pub use provable_contracts::ProvableContractsScorer;
pub use quality_pipeline::QualityPipelineScorer;
pub use supply_chain::SupplyChainScorer;
pub use workflow_architecture::WorkflowArchitectureScorer;

use crate::services::infra_score::models::InfraCategoryScore;
use async_trait::async_trait;
use std::path::Path;

/// Why the checks for branch protection say nothing without a file about it. A workflow
/// that runs on pull requests does not stop anybody from merging a red one.
pub(crate) const NO_PROTECTION_FILE: &str =
    "GitHub keeps branch protection in its settings, and no file here describes it";

/// Trait for all infra scoring modules
#[async_trait]
pub trait InfraScorer: Send + Sync {
    /// Name of the category (e.g., "Workflow Architecture")
    fn category_name(&self) -> &str;

    /// Maximum points available for this category
    fn max_score(&self) -> f64;

    /// Execute scoring for this category
    async fn score(&self, repo_path: &Path) -> anyhow::Result<InfraCategoryScore>;
}

/// Read all workflow YAML files from .github/workflows/
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn read_workflow_files(repo_path: &Path) -> Vec<(String, String)> {
    let Ok(entries) = std::fs::read_dir(repo_path.join(".github/workflows")) else {
        return Vec::new();
    };
    let read = |entry: std::fs::DirEntry| {
        let path = entry.path();
        let is_yaml = path.extension().is_some_and(|e| e == "yml" || e == "yaml");
        let content = is_yaml.then(|| std::fs::read_to_string(&path).ok())??;
        Some((entry.file_name().to_string_lossy().to_string(), content))
    };
    entries.flatten().filter_map(read).collect()
}

/// Read Cargo.toml content if it exists
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn read_cargo_toml(repo_path: &Path) -> Option<String> {
    let path = repo_path.join("Cargo.toml");
    std::fs::read_to_string(path).ok()
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn test_read_workflow_files_empty_dir() {
        let tmp = TempDir::new().unwrap();
        let files = read_workflow_files(tmp.path());
        assert!(files.is_empty());
    }

    #[test]
    fn test_read_workflow_files_with_yml() {
        let tmp = TempDir::new().unwrap();
        let wf_dir = tmp.path().join(".github/workflows");
        fs::create_dir_all(&wf_dir).unwrap();
        fs::write(wf_dir.join("ci.yml"), "name: CI\non: push").unwrap();
        fs::write(wf_dir.join("nightly.yaml"), "name: Nightly").unwrap();
        fs::write(wf_dir.join("README.md"), "not a workflow").unwrap();

        let files = read_workflow_files(tmp.path());
        assert_eq!(files.len(), 2);
    }

    #[test]
    fn test_read_cargo_toml_exists() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join("Cargo.toml"), "[package]\nname = \"test\"").unwrap();
        let content = read_cargo_toml(tmp.path());
        assert!(content.is_some());
        assert!(content.unwrap().contains("[package]"));
    }

    #[test]
    fn test_read_cargo_toml_missing() {
        let tmp = TempDir::new().unwrap();
        let content = read_cargo_toml(tmp.path());
        assert!(content.is_none());
    }
}
