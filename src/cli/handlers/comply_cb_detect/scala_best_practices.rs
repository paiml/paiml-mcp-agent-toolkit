#![cfg_attr(coverage_nightly, coverage(off))]
//! CB-800 Series: Scala Best Practices Detection
//!
//! Pattern-based Scala defect detection for `pmat comply check`.
//! Based on: Odersky et al. (2004), Scalastyle, WartRemover,
//! Scala style guide conventions.

use super::types::*;
use crate::utils::words::positions_of_word;
use std::fs;
use std::path::{Path, PathBuf};

/// Directories to skip when walking for Scala files.
const SKIP_DIRS: &[&str] = &[
    ".git",
    ".claude",
    "node_modules",
    "target",
    ".pmat",
    "vendor",
    "build",
    "dist",
    ".bsp",
    ".metals",
    ".bloop",
    ".idea",
    "project/target",
];

// =============================================================================
// File walking
// =============================================================================

/// Walk directory recursively for `.scala` and `.sc` files.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn walkdir_scala_files(dir: &Path) -> Vec<PathBuf> {
    source_files(dir, SKIP_DIRS, &["scala", "sc"])
}

/// Check if a Scala file is a test file.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn is_scala_test_file(path: &Path) -> bool {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    if stem.ends_with("Test")
        || stem.ends_with("Spec")
        || stem.ends_with("Suite")
        || stem.starts_with("Test")
    {
        return true;
    }
    path.components().any(|c| {
        let s = c.as_os_str().to_str().unwrap_or("");
        s == "test" || s == "tests" || s == "it" || s == "spec"
    })
}

/// Compute production lines (strip Scala comments).
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "score_range")]
pub fn compute_scala_production_lines(content: &str) -> Vec<(usize, String)> {
    lines_outside_comments(content, "//", |line| match line.find("//") {
        // Avoid stripping URLs (http://) and string literals
        Some(pos) if !line[..pos].ends_with(':') => line[..pos].trim(),
        _ => line,
    })
}

/// Path and text of each Scala file that is not a test and can be read.
fn scala_sources(project_path: &Path) -> impl Iterator<Item = (String, String)> + '_ {
    walkdir_scala_files(project_path)
        .into_iter()
        .filter(|path| !is_scala_test_file(path))
        .filter_map(move |path| {
            let content = fs::read_to_string(&path).ok()?;
            let relative = path.strip_prefix(project_path).unwrap_or(&path);
            Some((relative.display().to_string(), content))
        })
}

/// One violation for each production line that `judge` describes.
fn flag_scala_lines(
    project_path: &Path,
    pattern_id: &str,
    severity: Severity,
    judge: impl Fn(&str) -> Option<String>,
) -> Vec<CbPatternViolation> {
    let mut violations = Vec::new();
    for (file, content) in scala_sources(project_path) {
        for (line, code) in compute_scala_production_lines(&content) {
            violations.extend(judge(&code).map(|description| CbPatternViolation {
                pattern_id: pattern_id.to_string(),
                file: file.clone(),
                line,
                description,
                severity,
            }));
        }
    }
    violations
}

// =============================================================================
// CB-800 through CB-802: Mutable collections, null usage, wildcard imports
// =============================================================================
include!("scala_bp_mutable_null_wildcard.rs");

// =============================================================================
// CB-803 through CB-805: Return statements, var declarations, blocking futures
// =============================================================================
include!("scala_bp_return_var_future.rs");
