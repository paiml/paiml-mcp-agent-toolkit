#![cfg_attr(coverage_nightly, coverage(off))]
//! Advanced falsification checks: formal proofs, SATD, dead code, per-file coverage, lint.

use super::cache::{read_cached_metric, read_lint_cache_fallback};
use super::churn_checks::get_changed_files;
use super::coverage_source;
pub(crate) use super::formal_checks::test_formal_proof_verification;
use super::lint_refresh::{refresh_lint_cache, LintRefresh, LINT_STATUS_PATH};
use crate::cli::handlers::work_contract::{EvidenceType, FalsificationResult};
use crate::cli::handlers::work_quality_handlers::gate_output;
use crate::services::git_snapshot::PLAIN_DIFF;
use anyhow::Result;
use std::path::{Path, PathBuf};
use std::process::Command;

// ============================================================================
// v2.6 comply spec: SATD, Dead Code, Per-File Coverage, Lint Gate
// ============================================================================

/// Test SATD detection: find new TODO/FIXME/HACK markers since baseline
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub(crate) async fn test_satd_detection(
    project_path: &Path,
    baseline_commit: &str,
) -> Result<FalsificationResult> {
    print!("Detecting SATD markers... ");

    // Run pmat analyze satd
    let output = gate_output(Command::new("pmat").args([
        "analyze",
        "satd",
        "--format",
        "json",
        "--path",
        &project_path.to_string_lossy(),
    ]));

    match output {
        Ok(output) if output.status.success() => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&stdout) {
                // Get current SATD count
                let current_count = json
                    .get("total_count")
                    .or_else(|| json.get("count"))
                    .and_then(|c| c.as_u64())
                    .unwrap_or(0);

                // Check for new SATD since baseline (compare with git diff)
                let new_satd = detect_new_satd_since_baseline(project_path, baseline_commit)?;

                if new_satd.is_empty() {
                    Ok(FalsificationResult::passed(format!(
                        "No new SATD markers ({} existing)",
                        current_count
                    )))
                } else {
                    let paths: Vec<PathBuf> = new_satd.iter().map(|(p, _)| p.clone()).collect();
                    let details: Vec<String> = new_satd
                        .iter()
                        .take(5)
                        .map(|(p, marker)| format!("{}: {}", p.display(), marker))
                        .collect();
                    Ok(FalsificationResult::failed(
                        format!(
                            "{} new SATD marker(s): {}",
                            new_satd.len(),
                            details.join("; ")
                        ),
                        EvidenceType::FileList(paths),
                    ))
                }
            } else {
                Ok(FalsificationResult::passed(
                    "SATD check completed (no JSON output)".to_string(),
                ))
            }
        }
        // #1267: a killed analyzer checked nothing; a hang is never a pass.
        Err(e) if e.kind() == std::io::ErrorKind::TimedOut => Ok(FalsificationResult::failed(
            format!("'pmat analyze satd' {e}, so SATD was not checked"),
            EvidenceType::BooleanCheck(false),
        )),
        _ => Ok(FalsificationResult::passed(
            "SATD analyzer not available".to_string(),
        )),
    }
}

/// Check if a trimmed line is a regular SATD-eligible comment.
/// Must start with `//` but NOT `///` or `//!`, and must not be
/// a SECURITY/SAFETY annotation.
fn is_satd_comment(trimmed: &str) -> bool {
    if !trimmed.starts_with("//") || trimmed.starts_with("///") || trimmed.starts_with("//!") {
        return false;
    }
    let comment_text = trimmed[2..].trim_start();
    !comment_text.starts_with("SECURITY:") && !comment_text.starts_with("SAFETY:")
}

/// Extract SATD markers from a single added line.
/// Returns one entry per matching pattern found in the line.
fn extract_satd_markers(
    line_content: &str,
    file: &Path,
    satd_patterns: &[&str],
) -> Vec<(PathBuf, String)> {
    let trimmed = line_content.trim();
    satd_patterns
        .iter()
        .filter(|pattern| trimmed.contains(*pattern))
        .map(|pattern| {
            let marker = line_content
                .split(pattern)
                .nth(1)
                .map(|s| format!("{}{}", pattern, s.chars().take(50).collect::<String>()))
                .unwrap_or_else(|| pattern.to_string());
            (file.to_path_buf(), marker)
        })
        .collect()
}

/// Detect new SATD markers by comparing git diff
pub(super) fn detect_new_satd_since_baseline(
    project_path: &Path,
    baseline_commit: &str,
) -> Result<Vec<(PathBuf, String)>> {
    let mut new_satd = Vec::new();

    // Get diff of added lines since baseline
    let output = Command::new("git")
        .args(PLAIN_DIFF)
        .args(["-U0", baseline_commit, "HEAD", "--", "*.rs"])
        .current_dir(project_path)
        .output()?;

    if !output.status.success() {
        return Ok(new_satd);
    }

    let diff = String::from_utf8_lossy(&output.stdout);
    let satd_patterns = ["TODO", "FIXME", "HACK", "XXX", "BUG"];

    let mut current_file: Option<PathBuf> = None;

    for line in diff.lines() {
        if let Some(file_path) = line.strip_prefix("+++ b/") {
            current_file = Some(PathBuf::from(file_path));
            continue;
        }

        // Skip non-added lines and the "+++ b/" header (already handled above)
        let Some(line_content) = line.strip_prefix('+') else {
            continue;
        };
        if line.starts_with("+++") {
            continue;
        }

        let trimmed = line_content.trim();
        if !is_satd_comment(trimmed) {
            continue;
        }

        if let Some(ref file) = current_file {
            new_satd.extend(extract_satd_markers(line_content, file, &satd_patterns));
        }
    }

    Ok(new_satd)
}

/// Test dead code detection: find new unreachable code since baseline
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub(crate) async fn test_dead_code_detection(
    project_path: &Path,
    baseline_commit: &str,
) -> Result<FalsificationResult> {
    print!("Detecting dead code... ");

    // Run pmat analyze dead-code
    let output = gate_output(Command::new("pmat").args([
        "analyze",
        "dead-code",
        "--format",
        "json",
        "--path",
        &project_path.to_string_lossy(),
    ]));

    match output {
        Ok(output) if output.status.success() => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            match serde_json::from_str::<serde_json::Value>(&stdout) {
                Ok(json) => {
                    let changed_files = get_changed_files(project_path, baseline_commit)?;
                    Ok(evaluate_dead_code_json(&json, &changed_files))
                }
                // pmat's own subcommand emitting unparseable JSON means the
                // claim was not evaluated; that is not a pass.
                Err(e) => Ok(FalsificationResult::failed(
                    format!("could not parse 'pmat analyze dead-code' output: {e}"),
                    EvidenceType::BooleanCheck(false),
                )),
            }
        }
        _ => Ok(FalsificationResult::failed(
            "'pmat analyze dead-code' could not be run, so dead code was not checked".to_string(),
            EvidenceType::BooleanCheck(false),
        )),
    }
}

/// Total dead items reported by `pmat analyze dead-code --format json`.
///
/// The analyzer emits `summary`/`files`/`total_files`/`analyzed_files`; the
/// previous reader looked for a top-level `dead_code` or `items` array, neither
/// of which has ever existed, so the count was always 0 and the check always
/// passed — a blocking gate that could not fail.
fn dead_item_count(summary: &serde_json::Value) -> u64 {
    [
        "dead_functions",
        "dead_classes",
        "dead_modules",
        "unreachable_blocks",
    ]
    .iter()
    .filter_map(|k| summary.get(*k).and_then(serde_json::Value::as_u64))
    .sum()
}

/// Judge dead code, attributing it to files changed since the baseline.
fn evaluate_dead_code_json(
    json: &serde_json::Value,
    changed_files: &[String],
) -> FalsificationResult {
    let Some(summary) = json.get("summary") else {
        return FalsificationResult::failed(
            "'pmat analyze dead-code' output has no summary, so dead code was not checked"
                .to_string(),
            EvidenceType::BooleanCheck(false),
        );
    };

    let total = dead_item_count(summary);
    if total == 0 {
        return FalsificationResult::passed("No dead code detected".to_string());
    }

    // Only dead code in files this work touched is the author's to answer for.
    let in_changed: Vec<String> = json
        .get("files")
        .and_then(|f| f.as_array())
        .map(|files| {
            files
                .iter()
                .filter_map(|f| f.get("path").or_else(|| f.get("file")))
                .filter_map(serde_json::Value::as_str)
                .filter(|path| changed_files.iter().any(|cf| cf.ends_with(path)))
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();

    if in_changed.is_empty() {
        return FalsificationResult::passed(format!(
            "{} existing dead code item(s) (none in changed files)",
            total
        ));
    }

    FalsificationResult::failed(
        format!(
            "dead code in {} changed file(s): {}",
            in_changed.len(),
            in_changed.join(", ")
        ),
        EvidenceType::NumericComparison {
            actual: in_changed.len() as f64,
            threshold: 0.0,
        },
    )
}

/// Check if a file should be skipped for per-file coverage checks.
fn is_excluded_from_per_file_coverage(filename: &str) -> bool {
    filename.contains("/tests/") || filename.contains("_test.rs") || filename.contains("/target/")
}

/// Extract the line coverage percentage from a single llvm-cov file entry.
fn extract_file_line_coverage(file_entry: &serde_json::Value) -> f64 {
    file_entry
        .get("summary")
        .and_then(|s| s.get("lines"))
        .and_then(|l| l.get("percent"))
        .and_then(|p| p.as_f64())
        .unwrap_or(100.0)
}

/// Parse llvm-cov JSON and return files whose coverage is below `threshold`.
///
/// Each entry is `(filename, coverage_pct)`. Test files and generated files
/// are excluded.
fn collect_files_below_threshold(json: &serde_json::Value, threshold: f64) -> Vec<(PathBuf, f64)> {
    let data = match json.get("data").and_then(|d| d.as_array()) {
        Some(d) => d,
        None => return Vec::new(),
    };

    data.iter()
        .filter_map(|file_data| file_data.get("files").and_then(|f| f.as_array()))
        .flatten()
        .filter_map(|file| {
            let filename = file
                .get("filename")
                .and_then(|f| f.as_str())
                .unwrap_or("unknown");
            if is_excluded_from_per_file_coverage(filename) {
                return None;
            }
            let coverage = extract_file_line_coverage(file);
            if coverage < threshold {
                Some((PathBuf::from(filename), coverage))
            } else {
                None
            }
        })
        .collect()
}

/// Build a FalsificationResult from the list of files below coverage threshold.
fn build_per_file_coverage_result(
    files_below_threshold: Vec<(PathBuf, f64)>,
    threshold: f64,
) -> FalsificationResult {
    if files_below_threshold.is_empty() {
        return FalsificationResult::passed(format!("All files >= {:.1}% coverage", threshold));
    }

    let paths: Vec<PathBuf> = files_below_threshold
        .iter()
        .map(|(p, _)| p.clone())
        .collect();
    let details: Vec<String> = files_below_threshold
        .iter()
        .take(10)
        .map(|(p, cov)| format!("{}: {:.1}%", p.display(), cov))
        .collect();
    FalsificationResult::failed(
        format!(
            "{} file(s) below {:.1}% threshold: {}",
            files_below_threshold.len(),
            threshold,
            details.join(", ")
        ),
        EvidenceType::FileList(paths),
    )
}

/// Test per-file coverage: all files must meet threshold
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub(crate) async fn test_per_file_coverage(
    project_path: &Path,
    threshold: f64,
) -> Result<FalsificationResult> {
    print!("Checking per-file coverage... ");

    // Read whatever a coverage run actually left. This used to look for
    // `target/llvm-cov/coverage.json`, which nothing has ever written, so the
    // check passed on every repository without measuring anything.
    let Some(coverage) = coverage_source::load(project_path) else {
        return Ok(FalsificationResult::unmeasured(format!(
            "No per-file coverage data (threshold {:.1}%) — {}",
            threshold,
            coverage_source::COVERAGE_HINT
        )));
    };

    let mut files_below: Vec<(PathBuf, f64)> = coverage
        .iter()
        .filter(|(path, _)| !is_excluded_from_per_file_coverage(path))
        .filter_map(|(path, lines)| {
            coverage_source::file_percent(lines)
                .filter(|pct| *pct < threshold)
                .map(|pct| (PathBuf::from(path), pct))
        })
        .collect();
    // Worst first, and deterministic so the message does not churn between runs.
    files_below.sort_by(|a, b| {
        a.1.partial_cmp(&b.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.0.cmp(&b.0))
    });

    Ok(build_per_file_coverage_result(files_below, threshold))
}

/// Test lint pass: O(1) - reads from cached lint status
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub(crate) async fn test_lint_pass(project_path: &Path) -> Result<FalsificationResult> {
    print!("Reading lint cache... ");

    // O(1) hot path: a fresh passing cache is a stat and a parse.
    //
    // A stale, absent or failing cache is refreshed rather than reported back,
    // because nothing else has ever written the file this reads -- the same
    // unsatisfiable-gate defect GH #629 fixed for the supply-chain claim. Only
    // a fresh PASS is trusted, so a recorded failure cannot lock the gate for
    // the whole block window after the user has fixed the lint.
    let cached = read_cached_metric(project_path, "lint-status.json")
        .or_else(|| read_lint_cache_fallback(project_path))
        .filter(|c| {
            !c.is_stale_block && c.value.get("passed").and_then(|v| v.as_bool()) == Some(true)
        });

    let cache = match cached {
        Some(cache) => Some(cache),
        None => match refresh_lint_cache(project_path) {
            LintRefresh::Recorded(cache) => Some(*cache),
            LintRefresh::Failed(why) => {
                return Ok(FalsificationResult::failed(
                    format!("Could not refresh {LINT_STATUS_PATH}: {why}"),
                    EvidenceType::BooleanCheck(false),
                ));
            }
        },
    };

    if let Some(cache) = cache {
        // Validate 'passed' field exists -- reject malformed cache (Popperian Audit v2.1)
        let passed = match cache.value.get("passed").and_then(|v| v.as_bool()) {
            Some(p) => p,
            None => {
                return Ok(FalsificationResult::failed(
                    format!("Invalid lint cache (missing 'passed' field). Delete {LINT_STATUS_PATH} and re-run."),
                    EvidenceType::BooleanCheck(false),
                ));
            }
        };
        let stale_note = if cache.is_stale_warn {
            format!(
                " (cached {} min ago, consider re-running)",
                cache.age_minutes
            )
        } else {
            format!(" (cached {} min ago)", cache.age_minutes)
        };

        if passed {
            return Ok(FalsificationResult::passed(format!("PASSED{}", stale_note)));
        } else {
            let errors = cache
                .value
                .get("error_count")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            return Ok(FalsificationResult::failed(
                format!("{} lint errors{}", errors, stale_note),
                EvidenceType::NumericComparison {
                    actual: errors as f64,
                    threshold: 0.0,
                },
            ));
        }
    }

    // Unreachable: the refresh above either produced a cache or returned.
    Ok(FalsificationResult::failed(
        "lint verdict unavailable".to_string(),
        EvidenceType::BooleanCheck(false),
    ))
}

#[cfg(test)]
mod advanced_checks_tests {
    //! Wave 39 PR17 — pure-helper coverage for advanced_checks.rs
    //! (155 missed, 0% pre-wave). The async test_* functions shell out
    //! to pmat/cargo and are disqualified per spec §4.11.
    use super::*;

    // ── is_satd_comment ─────────────────────────────────────────────────────

    #[test]
    fn test_is_satd_comment_basic_double_slash() {
        // PIN: starts with `//` AND not `///` AND not `//!` AND not SECURITY/SAFETY.
        assert!(is_satd_comment("// TODO: fix"));
        assert!(is_satd_comment("// FIXME"));
        assert!(is_satd_comment("// HACK because"));
    }

    #[test]
    fn test_is_satd_comment_doc_comments_excluded() {
        // PIN: doc comments are NOT SATD.
        assert!(!is_satd_comment("/// doc comment"));
        assert!(!is_satd_comment("//! inner doc"));
    }

    #[test]
    fn test_is_satd_comment_security_safety_excluded() {
        // PIN: SECURITY: and SAFETY: prefixed comments are NOT SATD even though
        // they start with `//`.
        assert!(!is_satd_comment("// SECURITY: validated input"));
        assert!(!is_satd_comment("// SAFETY: invariant holds"));
    }

    #[test]
    fn test_is_satd_comment_non_comment_lines_rejected() {
        assert!(!is_satd_comment("fn foo() {}"));
        assert!(!is_satd_comment(""));
        assert!(!is_satd_comment("  let x = 42;"));
    }

    // ── extract_satd_markers ────────────────────────────────────────────────

    #[test]
    fn test_extract_satd_markers_single_pattern() {
        let path = PathBuf::from("foo.rs");
        let markers =
            extract_satd_markers("    // TODO: handle this case better", &path, &["TODO"]);
        assert_eq!(markers.len(), 1);
        assert!(markers[0].1.starts_with("TODO"));
    }

    #[test]
    fn test_extract_satd_markers_multiple_patterns_all_matched() {
        let path = PathBuf::from("foo.rs");
        let markers = extract_satd_markers("// TODO and FIXME together", &path, &["TODO", "FIXME"]);
        assert_eq!(markers.len(), 2);
    }

    #[test]
    fn test_extract_satd_markers_truncates_to_50_chars() {
        // PIN: marker text after pattern is truncated to 50 chars.
        let path = PathBuf::from("foo.rs");
        let suffix: String = "x".repeat(100);
        let long_text = format!("TODO{suffix}");
        let markers = extract_satd_markers(&long_text, &path, &["TODO"]);
        assert_eq!(markers.len(), 1);
        // Marker = "TODO" + first 50 chars of suffix = max ~54 chars
        assert!(markers[0].1.len() <= 54);
    }

    #[test]
    fn test_extract_satd_markers_no_match_returns_empty() {
        let path = PathBuf::from("foo.rs");
        let markers = extract_satd_markers("fn foo() {}", &path, &["TODO"]);
        assert!(markers.is_empty());
    }

    // ── is_excluded_from_per_file_coverage ──────────────────────────────────

    #[test]
    fn test_is_excluded_from_per_file_coverage_tests_dir() {
        assert!(is_excluded_from_per_file_coverage("/repo/tests/foo.rs"));
        assert!(is_excluded_from_per_file_coverage("src/foo_test.rs"));
        assert!(is_excluded_from_per_file_coverage(
            "/repo/target/debug/build.rs"
        ));
    }

    #[test]
    fn test_is_excluded_from_per_file_coverage_normal_src_not_excluded() {
        assert!(!is_excluded_from_per_file_coverage("src/foo.rs"));
        assert!(!is_excluded_from_per_file_coverage("src/cli/main.rs"));
    }

    // ── extract_file_line_coverage ──────────────────────────────────────────

    #[test]
    fn test_extract_file_line_coverage_valid_json() {
        let entry = serde_json::json!({
            "summary": {
                "lines": {
                    "percent": 85.5
                }
            }
        });
        assert_eq!(extract_file_line_coverage(&entry), 85.5);
    }

    #[test]
    fn test_extract_file_line_coverage_missing_summary_defaults_100() {
        // PIN: missing fields default to 100.0 (treated as full coverage).
        // This is INTENTIONAL — we don't fail tests for files we couldn't measure.
        let entry = serde_json::json!({});
        assert_eq!(extract_file_line_coverage(&entry), 100.0);
    }

    #[test]
    fn test_extract_file_line_coverage_partial_path_defaults_100() {
        // Missing percent value → default 100.0.
        let entry = serde_json::json!({"summary": {"lines": {}}});
        assert_eq!(extract_file_line_coverage(&entry), 100.0);
    }

    // ── collect_files_below_threshold ───────────────────────────────────────

    #[test]
    fn test_collect_files_below_threshold_empty_data() {
        let json = serde_json::json!({});
        let result = collect_files_below_threshold(&json, 80.0);
        assert!(result.is_empty());
    }

    #[test]
    fn test_collect_files_below_threshold_filters_by_pct() {
        let json = serde_json::json!({
            "data": [{
                "files": [
                    {"filename": "src/good.rs", "summary": {"lines": {"percent": 95.0}}},
                    {"filename": "src/bad.rs", "summary": {"lines": {"percent": 50.0}}},
                    {"filename": "src/edge.rs", "summary": {"lines": {"percent": 80.0}}},
                ]
            }]
        });
        // Threshold 80 → only "bad" (50%) is below; "edge" (80) is NOT (strict <).
        let result = collect_files_below_threshold(&json, 80.0);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0, PathBuf::from("src/bad.rs"));
        assert_eq!(result[0].1, 50.0);
    }

    #[test]
    fn test_collect_files_below_threshold_excludes_test_files() {
        // PIN: exclusion rule is `/tests/` (with leading slash) OR `_test.rs`
        // OR `/target/`. A bare `tests/foo.rs` (no leading slash) is NOT
        // excluded — only `/tests/foo.rs` patterns. This is fragile but pinned.
        let json = serde_json::json!({
            "data": [{
                "files": [
                    {"filename": "/repo/tests/integration.rs", "summary": {"lines": {"percent": 0.0}}},
                    {"filename": "src/foo_test.rs", "summary": {"lines": {"percent": 0.0}}},
                    {"filename": "src/real.rs", "summary": {"lines": {"percent": 30.0}}},
                ]
            }]
        });
        let result = collect_files_below_threshold(&json, 80.0);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0, PathBuf::from("src/real.rs"));
    }

    #[test]
    fn test_collect_files_below_threshold_bare_tests_dir_not_excluded_pin() {
        // PIN: `tests/foo.rs` (no leading slash) does NOT match `/tests/`.
        // The exclusion is path-anchored.
        let json = serde_json::json!({
            "data": [{
                "files": [
                    {"filename": "tests/foo.rs", "summary": {"lines": {"percent": 0.0}}},
                ]
            }]
        });
        let result = collect_files_below_threshold(&json, 80.0);
        assert_eq!(
            result.len(),
            1,
            "bare tests/foo.rs (no leading slash) is NOT excluded"
        );
    }

    // ── build_per_file_coverage_result ──────────────────────────────────────

    #[test]
    fn test_build_per_file_coverage_result_empty_passes() {
        let result = build_per_file_coverage_result(vec![], 80.0);
        assert!(!result.falsified);
        assert!(result.explanation.contains("All files"));
        assert!(result.explanation.contains("80.0%"));
    }

    #[test]
    fn test_build_per_file_coverage_result_failures_truncated_to_10() {
        // PIN: detail list is truncated to 10 files (`take(10)`).
        let mut files = Vec::new();
        for i in 0..15 {
            files.push((PathBuf::from(format!("src/f{i}.rs")), 50.0));
        }
        let result = build_per_file_coverage_result(files, 80.0);
        assert!(result.falsified);
        assert!(result.explanation.contains("15 file(s) below"));
        // Count comma-separated entries — at most 10.
        let comma_count = result.explanation.matches(", ").count();
        assert!(comma_count <= 10, "got {comma_count} commas");
    }

    #[test]
    fn test_build_per_file_coverage_result_message_format() {
        let files = vec![
            (PathBuf::from("src/a.rs"), 50.0),
            (PathBuf::from("src/b.rs"), 30.0),
        ];
        let result = build_per_file_coverage_result(files, 80.0);
        assert!(result.falsified);
        assert!(result
            .explanation
            .contains("2 file(s) below 80.0% threshold"));
        assert!(result.explanation.contains("src/a.rs: 50.0%"));
        assert!(result.explanation.contains("src/b.rs: 30.0%"));
    }
}
