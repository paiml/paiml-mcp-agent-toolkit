#![cfg_attr(coverage_nightly, coverage(off))]
//! Cache reading utilities for O(1) falsification checks.

use super::types::{CachedMetric, CACHE_BLOCK_HOURS, CACHE_WARN_HOURS};
use anyhow::Result;
use std::path::{Path, PathBuf};

/// Read a cached metric from .pmat-metrics/
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn read_cached_metric(project_path: &Path, filename: &str) -> Option<CachedMetric> {
    let cache_path = project_path.join(".pmat-metrics").join(filename);
    if !cache_path.exists() {
        return None;
    }

    let content = std::fs::read_to_string(&cache_path).ok()?;
    let value: serde_json::Value = serde_json::from_str(&content).ok()?;

    // Check file modification time for staleness
    let metadata = std::fs::metadata(&cache_path).ok()?;
    let modified = metadata.modified().ok()?;
    let age = std::time::SystemTime::now().duration_since(modified).ok()?;
    let age_minutes = age.as_secs() as i64 / 60;
    let age_hours = age_minutes / 60;

    Some(CachedMetric {
        value,
        age_minutes,
        is_stale_warn: age_hours >= CACHE_WARN_HOURS,
        is_stale_block: age_hours >= CACHE_BLOCK_HOURS,
    })
}

/// Fallback: try reading deny cache from .pmat-work/<item>/ or .pmat/ directories.
/// Converts raw text output to the expected JSON format with `passed` field.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn read_deny_cache_fallback(project_path: &Path) -> Option<CachedMetric> {
    // Try .pmat-work/**/deny-cache.txt then .pmat/deny-cache.txt
    let candidates = find_cache_file(project_path, "deny-cache.txt");
    for path in candidates {
        if let Ok(content) = std::fs::read_to_string(&path) {
            // `FAILED` is how cargo-deny reports a failing check on stdout
            // (`advisories FAILED`); without it, a stdout-only capture of a
            // failing run scored as passing.
            let passed = !content.contains("error")
                && !content.contains("DENIED")
                && !content.contains("FAILED");
            let age_minutes = file_age_minutes(&path);
            return Some(CachedMetric {
                value: serde_json::json!({ "passed": passed }),
                age_minutes,
                is_stale_warn: age_minutes >= CACHE_WARN_HOURS * 60,
                is_stale_block: age_minutes >= CACHE_BLOCK_HOURS * 60,
            });
        }
    }
    None
}

/// Fallback: try reading lint cache from .pmat-work/<item>/ or .pmat/ directories.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn read_lint_cache_fallback(project_path: &Path) -> Option<CachedMetric> {
    let candidates = find_cache_file(project_path, "lint-cache.txt");
    for path in candidates {
        if let Ok(content) = std::fs::read_to_string(&path) {
            // `!content.contains("error")` was wrong in both directions: pmat
            // depends on `thiserror`, so a cold build's `Compiling thiserror`
            // scored a clean run as failing, and an empty or stdout-only
            // capture (clippy writes diagnostics to stderr) scored a failing
            // run as passing. Count real diagnostics instead, and treat a log
            // with neither diagnostics nor a success sentinel as no evidence at
            // all so the caller re-derives the verdict.
            let error_count = super::lint_refresh::count_lint_errors(&content);
            let succeeded =
                content.contains("All linting checks passed!") || content.contains("Finished");
            if error_count == 0 && !succeeded {
                continue;
            }
            let passed = error_count == 0;
            let age_minutes = file_age_minutes(&path);
            return Some(CachedMetric {
                value: serde_json::json!({ "passed": passed, "error_count": error_count }),
                age_minutes,
                is_stale_warn: age_minutes >= CACHE_WARN_HOURS * 60,
                is_stale_block: age_minutes >= CACHE_BLOCK_HOURS * 60,
            });
        }
    }
    None
}

/// Find cache file candidates in .pmat-work/*/ and .pmat/ directories.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn find_cache_file(project_path: &Path, filename: &str) -> Vec<PathBuf> {
    let mut candidates = Vec::new();

    // Check .pmat-work/*/<filename> (most specific, sorted by mtime desc)
    let work_dir = project_path.join(".pmat-work");
    if work_dir.exists() {
        if let Ok(entries) = std::fs::read_dir(&work_dir) {
            let mut work_candidates: Vec<PathBuf> = entries
                .filter_map(|e| e.ok())
                .filter(|e| e.path().is_dir())
                .map(|e| e.path().join(filename))
                .filter(|p| p.exists())
                .collect();
            // Sort by mtime descending (most recent first)
            work_candidates.sort_by(|a, b| {
                let a_time = std::fs::metadata(a).and_then(|m| m.modified()).ok();
                let b_time = std::fs::metadata(b).and_then(|m| m.modified()).ok();
                b_time.cmp(&a_time)
            });
            candidates.extend(work_candidates);
        }
    }

    // Check .pmat/<filename>
    let pmat_path = project_path.join(".pmat").join(filename);
    if pmat_path.exists() {
        candidates.push(pmat_path);
    }

    candidates
}

/// Get file age in minutes.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub(crate) fn file_age_minutes(path: &Path) -> i64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| std::time::SystemTime::now().duration_since(t).ok())
        .map(|d| d.as_secs() as i64 / 60)
        .unwrap_or(0)
}

/// Measure the TDG score, coverage and Rust score a new work contract starts from.
///
/// A TDG score or coverage of 0.0 stands for "not measured", as in the contract. `pmat work
/// start` stored the 0.0 of files that nothing writes, and any score is as good as 0.0.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn capture_baseline(project_path: &Path) -> Result<(f64, f64, Option<f64>)> {
    println!("   \u{1f4ca} Capturing baseline metrics...");
    let tdg = match super::core_checks::measure_tdg_score(project_path).await {
        Ok(score) => score.unwrap_or(0.0),
        Err(e) => {
            println!("      TDG could not be measured: {e:#}");
            0.0
        }
    };
    let coverage = super::core_checks::measured_coverage(project_path).unwrap_or(0.0);
    let rust_score = read_cached_metric(project_path, "rust-project-score.json")
        .and_then(|cached| cached.value.get("total_earned")?.as_f64());

    println!("      {}", baseline_numbers(tdg, coverage));
    if let Some(score) = rust_score {
        let max = crate::services::rust_project_score::rubric_max_points();
        println!("      Rust Score: {score:.1}/{max:.0}");
    }
    Ok((tdg, coverage, rust_score))
}

/// The measured numbers a contract starts from, as text.
pub(crate) fn baseline_numbers(tdg: f64, coverage: f64) -> String {
    let shown = |value: f64, unit: &str| match value {
        value if value > 0.0 => format!("{value:.1}{unit}"),
        _ => "not measured".to_string(),
    };
    format!(
        "TDG: {}, Coverage: {}",
        shown(tdg, ""),
        shown(coverage, "%")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `work start` stored the 0.0 of files that nothing writes.
    #[tokio::test]
    async fn the_baseline_is_measured_or_says_that_it_is_not() {
        let project = tempfile::tempdir().expect("tempdir");
        let baseline = capture_baseline(project.path()).await.expect("baseline");
        assert_eq!(baseline, (0.0, 0.0, None));
        let shown = "TDG: not measured, Coverage: not measured";
        assert_eq!(baseline_numbers(0.0, 0.0), shown);

        let code = "pub fn one() -> u8 {\n    1\n}\n";
        std::fs::write(project.path().join("lib.rs"), code).expect("lib.rs");
        let (tdg, _, _) = capture_baseline(project.path()).await.expect("baseline");
        assert!(tdg > 50.0, "{tdg}");
        assert_eq!(baseline_numbers(97.25, 81.5), "TDG: 97.2, Coverage: 81.5%");
    }
}
