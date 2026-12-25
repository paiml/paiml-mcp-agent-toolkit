#![cfg_attr(coverage_nightly, coverage(off))]
//! Helper functions for incremental coverage analysis

use anyhow::Result;
use std::path::{Path, PathBuf};

/// Get changed files using git
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn get_changed_files_for_coverage(
    project_path: &Path,
    base_branch: &str,
    target_branch: Option<&str>,
) -> Result<Vec<(PathBuf, String)>> {
    crate::status_eprintln!("🔍 Getting changed files...");
    crate::status_eprintln!("📍 Project: {}", project_path.display());
    crate::status_eprintln!("🔄 Base branch: {base_branch}");
    if let Some(target) = target_branch {
        crate::status_eprintln!("🎯 Target branch: {target}");
    }

    // Use git to get actual changed files
    use tokio::process::Command;

    let target = target_branch.unwrap_or("HEAD");
    let output = Command::new("git")
        .arg("diff")
        .arg("--name-status")
        .arg(format!("{base_branch}...{target}"))
        .current_dir(project_path)
        .output()
        .await?;

    if !output.status.success() {
        // A mistyped or missing base ref used to be swallowed into an empty changelist,
        // so `analyze incremental-coverage -b totally-bogus-branch` printed an all-zero
        // "clean" gate report on stdout and exited 0. A coverage gate must never report a
        // pass because the ref it was asked to diff against does not exist.
        let stderr = String::from_utf8_lossy(&output.stderr);
        anyhow::bail!(
            "git diff {base_branch}...{target} failed in {}: {}",
            project_path.display(),
            stderr.trim()
        );
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut changed_files = Vec::new();

    for line in stdout.lines() {
        if let Some((status, path)) = line.split_once('\t') {
            let full_path = project_path.join(path);
            // Only include files that actually exist (not deleted)
            if full_path.exists() && status != "D" {
                changed_files.push((full_path, status.to_string()));
            }
        }
    }

    crate::status_eprintln!("📝 Found {} changed files", changed_files.len());
    Ok(changed_files)
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    /// A base ref that does not exist must surface as an error, not as an empty
    /// changelist that the incremental-coverage report renders as a clean 0/0 gate.
    #[tokio::test]
    async fn test_get_changed_files_errors_on_missing_base_ref() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR"));
        let result =
            get_changed_files_for_coverage(repo, "totally-bogus-branch-xyz", Some("HEAD")).await;
        assert!(
            result.is_err(),
            "missing base ref must error, got {:?}",
            result.map(|v| v.len())
        );
        let msg = result.unwrap_err().to_string();
        assert!(
            msg.contains("totally-bogus-branch-xyz"),
            "error must name the failed ref: {msg}"
        );
    }
}
