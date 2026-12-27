#![cfg_attr(coverage_nightly, coverage(off))]
//! Diff-Scoped Patch Coverage & Doc-Contract Drift (`CB-1225`, #2593)
//!
//! Contract: `contracts/patch-coverage-doc-drift-v1.yaml`.
//! - Consumes an existing LCOV artifact (never invokes `cargo llvm-cov`) and
//!   intersects git diff executable hunks with LCOV `DA:` records (Hilton'18).
//! - Detects `pub fn` signature / return-type changes in git diffs without a
//!   corresponding doc-comment update (`CB-1225` LAB, Tan'07 / Ratol'17).

use crate::cli::handlers::comply_cb_detect::{CbPatternViolation, Severity};
use crate::cli::language_analyzer::Language;
use crate::services::git_snapshot::PLAIN_DIFF;
use crate::services::showcase_graph_metrics::is_test_path;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::process::Command;

/// Per-file patch coverage summary.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilePatchCoverage {
    pub file: String,
    pub covered_lines: Vec<usize>,
    pub uncovered_lines: Vec<usize>,
    pub patch_coverage_pct: f64,
}

/// Diff-scoped patch coverage report across all changed files.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatchCoverageReport {
    pub total_changed_executable_lines: usize,
    pub total_covered_lines: usize,
    pub total_uncovered_lines: usize,
    /// `None` if no changed line is in the LCOV file: nothing was measured.
    pub patch_coverage_pct: Option<f64>,
    pub files: Vec<FilePatchCoverage>,
    /// Changed source files that the LCOV file does not name, without test files.
    pub not_measured: Vec<NotMeasured>,
}

/// A changed source file without coverage data. Often a new file that no test imports.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotMeasured {
    pub file: String,
    pub changed_lines: usize,
}

impl PatchCoverageReport {
    /// Fails below `minimum` percent, and if a changed source file was not measured.
    ///
    /// # Errors
    /// Says which of the two it is, with the files.
    pub fn require(&self, minimum: f64) -> Result<()> {
        let missing: Vec<&str> = self.not_measured.iter().map(|m| m.file.as_str()).collect();
        if !missing.is_empty() {
            anyhow::bail!("changed but not in the LCOV file: {}", missing.join(", "));
        }
        match self.patch_coverage_pct {
            Some(percent) if percent < minimum => {
                anyhow::bail!("patch coverage is {percent}%, below {minimum}%")
            }
            _ => Ok(()),
        }
    }
}

/// Does a coverage tool measure this file? Not a page, a configuration file or a test.
fn is_measurable(file: &str) -> bool {
    let path = Path::new(file);
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or(file);
    let script_test = name.contains(".test.") || name.contains(".spec.");
    let is_test = script_test || file.contains("__tests__/") || is_test_path(file);
    let declarations = name.ends_with(".d.ts");
    let prose = matches!(
        Language::from_path(path),
        Language::Unknown | Language::Yaml | Language::Markdown | Language::Sql
    );
    !is_test && !declarations && !prose
}

/// Compute patch coverage by intersecting `git diff -U0 <base_ref>..HEAD` with an LCOV file.
pub fn compute_patch_coverage(
    project_path: &Path,
    base_ref: &str,
    lcov_path: &Path,
) -> Result<PatchCoverageReport> {
    let lcov_text = fs::read_to_string(lcov_path)
        .with_context(|| format!("Failed to read LCOV artifact at {}", lcov_path.display()))?;
    let diff_text = git_diff(project_path, &["-U0", &format!("{base_ref}..HEAD")])?;
    Ok(compute_patch_coverage_from_diff_and_lcov(
        &diff_text, &lcov_text,
    ))
}

/// `git diff`, or what git said when it failed. An unknown branch, a shallow clone and a
/// directory without a repository gave an empty diff: 100 % coverage and no drift.
fn git_diff(project_path: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .args(PLAIN_DIFF)
        .args(args)
        .current_dir(project_path)
        .output()
        .context("cannot run git diff")?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let reason = stderr.lines().next().unwrap_or_default().trim();
        anyhow::bail!("`git diff {}` failed: {reason}", args.join(" "));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn score_file_patch_coverage(
    file: String,
    lines: BTreeSet<usize>,
    hits: Option<&BTreeMap<usize, u64>>,
) -> Option<FilePatchCoverage> {
    let map = hits?;
    let mut covered = Vec::new();
    let mut uncovered = Vec::new();
    for line in lines {
        if let Some(&h) = map.get(&line) {
            if h > 0 {
                covered.push(line);
            } else {
                uncovered.push(line);
            }
        }
    }
    let denom = covered.len() + uncovered.len();
    (denom > 0).then(|| FilePatchCoverage {
        file,
        patch_coverage_pct: ((covered.len() as f64 / denom as f64) * 10_000.0).round() / 100.0,
        covered_lines: covered,
        uncovered_lines: uncovered,
    })
}

/// Pure function intersecting unified diff text with LCOV text.
#[must_use]
pub fn compute_patch_coverage_from_diff_and_lcov(
    diff_text: &str,
    lcov_text: &str,
) -> PatchCoverageReport {
    let changed = parse_diff_added_executable_lines(diff_text);
    let lcov = parse_lcov_hits(lcov_text);
    let mut files = Vec::new();
    let mut not_measured = Vec::new();
    let mut total_covered = 0usize;
    let mut total_uncovered = 0usize;

    for (file, lines) in changed {
        let hits = lookup_lcov_for_file(&lcov, &file);
        if hits.is_none() && is_measurable(&file) {
            not_measured.push(NotMeasured {
                file: file.clone(),
                changed_lines: lines.len(),
            });
        }
        if let Some(entry) = score_file_patch_coverage(file, lines, hits) {
            total_covered += entry.covered_lines.len();
            total_uncovered += entry.uncovered_lines.len();
            files.push(entry);
        }
    }

    let total_exec = total_covered + total_uncovered;
    let total_pct = (total_exec > 0)
        .then(|| ((total_covered as f64 / total_exec as f64) * 10_000.0).round() / 100.0);
    PatchCoverageReport {
        total_changed_executable_lines: total_exec,
        total_covered_lines: total_covered,
        total_uncovered_lines: total_uncovered,
        patch_coverage_pct: total_pct,
        files,
        not_measured,
    }
}

fn lookup_lcov_for_file<'a>(
    lcov: &'a BTreeMap<String, BTreeMap<usize, u64>>,
    rel_path: &str,
) -> Option<&'a BTreeMap<usize, u64>> {
    if let Some(exact) = lcov.get(rel_path) {
        return Some(exact);
    }
    let suffix = format!("/{rel_path}");
    lcov.iter()
        .find(|(k, _)| k.ends_with(&suffix) || k.as_str() == rel_path)
        .map(|(_, v)| v)
}

fn parse_lcov_hits(lcov_text: &str) -> BTreeMap<String, BTreeMap<usize, u64>> {
    let mut map: BTreeMap<String, BTreeMap<usize, u64>> = BTreeMap::new();
    let mut current: Option<String> = None;
    for line in lcov_text.lines() {
        if let Some(sf) = line.strip_prefix("SF:") {
            current = Some(sf.trim().to_string());
        } else if line == "end_of_record" {
            current = None;
        } else if let (Some(ref file), Some(da)) = (&current, line.strip_prefix("DA:")) {
            let mut parts = da.split(',');
            if let (Some(ln), Some(hits)) = (parts.next(), parts.next()) {
                if let (Ok(ln_num), Ok(hit_num)) =
                    (ln.trim().parse::<usize>(), hits.trim().parse::<u64>())
                {
                    map.entry(file.clone()).or_default().insert(ln_num, hit_num);
                }
            }
        }
    }
    map
}

fn parse_hunk_new_start(header: &str) -> Option<usize> {
    let plus = header.split('+').nth(1)?;
    let num_str = plus.split([',', ' ']).next()?;
    num_str.parse::<usize>().ok()
}

fn is_executable_code_line(raw: &str) -> bool {
    let t = raw.trim();
    if t.is_empty()
        || t.starts_with("//")
        || t.starts_with("/*")
        || t.starts_with('*')
        || t.starts_with('#')
    {
        return false;
    }
    if matches!(t, "{" | "}" | "};" | "}," | ")" | ");") {
        return false;
    }
    !t.contains("unreachable!(")
}

fn record_added_exec_line(
    out: &mut BTreeMap<String, BTreeSet<usize>>,
    current_file: Option<&str>,
    current_line: usize,
    added: &str,
) {
    if let (Some(f), true) = (current_file, is_executable_code_line(added)) {
        out.entry(f.to_string()).or_default().insert(current_line);
    }
}

fn step_diff_line(
    line: &str,
    current_file: &mut Option<String>,
    current_line: &mut usize,
    out: &mut BTreeMap<String, BTreeSet<usize>>,
) {
    if let Some(rest) = line.strip_prefix("+++ b/") {
        *current_file = Some(rest.trim().to_string());
    } else if line.starts_with("@@ ") {
        *current_line = parse_hunk_new_start(line).unwrap_or(0);
    } else if let Some(added) = line.strip_prefix('+') {
        if !line.starts_with("+++") && *current_line > 0 {
            record_added_exec_line(out, current_file.as_deref(), *current_line, added);
            *current_line += 1;
        }
    } else if !line.starts_with('-') && *current_line > 0 {
        *current_line += 1;
    }
}

fn parse_diff_added_executable_lines(diff_text: &str) -> BTreeMap<String, BTreeSet<usize>> {
    let mut out: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
    let mut current_file: Option<String> = None;
    let mut current_line = 0usize;
    for line in diff_text.lines() {
        step_diff_line(line, &mut current_file, &mut current_line, &mut out);
    }
    out
}

/// Detect `CB-1225` doc-contract drift on `HEAD~1..HEAD` in `project_path`. No violation can
/// also mean that git failed; [`doc_contract_drift`] tells the two apart.
#[must_use]
pub fn detect_cb1225_doc_contract_drift(project_path: &Path) -> Vec<CbPatternViolation> {
    doc_contract_drift(project_path).unwrap_or_default()
}

/// The `CB-1225` violations of the last commit, or why git could not show it.
pub(crate) fn doc_contract_drift(project_path: &Path) -> Result<Vec<CbPatternViolation>> {
    let diff_text = git_diff(project_path, &["-U3", "HEAD~1..HEAD", "--", "src"])?;
    Ok(detect_cb1225_in_diff(&diff_text))
}

/// Pure function detecting `CB-1225` doc-contract drift in a unified diff string.
#[must_use]
pub fn detect_cb1225_in_diff(diff_text: &str) -> Vec<CbPatternViolation> {
    let mut violations = Vec::new();
    let mut current_file = String::new();
    let mut hunk_start = 1usize;
    let mut hunk_lines: Vec<&str> = Vec::new();

    for line in diff_text.lines() {
        if let Some(rest) = line.strip_prefix("+++ b/") {
            flush_hunk_for_cb1225(&current_file, hunk_start, &hunk_lines, &mut violations);
            hunk_lines.clear();
            current_file = rest.trim().to_string();
        } else if line.starts_with("@@ ") {
            flush_hunk_for_cb1225(&current_file, hunk_start, &hunk_lines, &mut violations);
            hunk_lines.clear();
            hunk_start = parse_hunk_new_start(line).unwrap_or(1);
        } else {
            hunk_lines.push(line);
        }
    }
    flush_hunk_for_cb1225(&current_file, hunk_start, &hunk_lines, &mut violations);
    violations
}

fn is_prod_rs_rel(file: &str) -> bool {
    file.ends_with(".rs")
        && !file.contains("/tests/")
        && !file.ends_with("_tests.rs")
        && !file.ends_with("_test.rs")
        && !file.ends_with("/tests.rs")
}

fn extract_pub_fn_name(code: &str) -> Option<&str> {
    let t = code.trim();
    if !t.starts_with("pub ") || !t.contains("fn ") {
        return None;
    }
    let after_fn = t.split("fn ").nth(1)?;
    let name = after_fn.split(['(', '<', ' ']).next()?;
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

fn hunk_has_doc_update(lines: &[&str]) -> bool {
    lines.iter().any(|l| {
        l.strip_prefix('+')
            .is_some_and(|s| s.trim_start().starts_with("///") || s.trim_start().starts_with("//!"))
    })
}

fn flush_hunk_for_cb1225(
    file: &str,
    hunk_start: usize,
    lines: &[&str],
    out: &mut Vec<CbPatternViolation>,
) {
    if !is_prod_rs_rel(file) || lines.is_empty() || hunk_has_doc_update(lines) {
        return;
    }
    let removed_fns: BTreeSet<&str> = lines
        .iter()
        .filter_map(|l| l.strip_prefix('-').and_then(extract_pub_fn_name))
        .collect();
    let changed_fns = lines
        .iter()
        .filter_map(|l| l.strip_prefix('+').and_then(extract_pub_fn_name))
        .filter(|name| removed_fns.contains(name));
    for name in changed_fns {
        out.push(CbPatternViolation {
            pattern_id: "CB-1225".to_string(),
            file: file.to_string(),
            line: hunk_start,
            description: format!(
                "`pub fn {name}` signature/return type changed without updating doc comments (Tan'07 / Ratol'17)"
            ),
            severity: Severity::Warning,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patch_coverage_identifies_uncovered_changed_lines() {
        let diff = "\
diff --git a/src/foo.rs b/src/foo.rs
--- a/src/foo.rs
+++ b/src/foo.rs
@@ -1,2 +1,5 @@
+fn compute(x: i32) -> i32 {
+    if x > 0 {
+        return x + 1;
+    }
+    0
+}
";
        let lcov = "\
SF:/repo/src/foo.rs
DA:1,3
DA:2,3
DA:3,3
DA:5,0
end_of_record
";
        let report = compute_patch_coverage_from_diff_and_lcov(diff, lcov);
        assert_eq!(report.total_covered_lines, 3);
        assert_eq!(report.total_uncovered_lines, 1);
        assert_eq!(report.files[0].uncovered_lines, vec![5]);
        assert_eq!(report.patch_coverage_pct, Some(75.0));
        assert!(report.not_measured.is_empty());
        assert!(report.require(75.0).is_ok());
        let error = report.require(75.1).expect_err("below").to_string();
        assert_eq!(error, "patch coverage is 75%, below 75.1%");
    }

    fn diff_of(file: &str, line: &str) -> String {
        format!("--- /dev/null\n+++ b/{file}\n@@ -0,0 +1 @@\n+{line}\n")
    }

    /// GH-2826: the new file was in no field, and the report said 50 % with exit code 0.
    #[test]
    fn a_changed_file_that_is_not_in_the_lcov_file_is_named() {
        let mut diff = diff_of("a.ts", "f();");
        diff.push_str(&diff_of("new.ts", "export const x = 1;"));
        let others = [
            "README.md",
            "ci.yml",
            "a.test.ts",
            "tests/a.rs",
            "test_a.py",
            "a.d.ts",
        ];
        for other in others {
            diff.push_str(&diff_of(other, "x = 1"));
        }
        let lcov = "SF:a.ts\nDA:1,1\nend_of_record\n";
        let report = compute_patch_coverage_from_diff_and_lcov(&diff, lcov);
        assert_eq!(report.patch_coverage_pct, Some(100.0));
        let missing: Vec<_> = report.not_measured.iter().map(|m| &m.file).collect();
        assert_eq!(missing, ["new.ts"]);
        assert_eq!(report.not_measured[0].changed_lines, 1);
        let error = report.require(0.0).expect_err("not measured").to_string();
        assert_eq!(error, "changed but not in the LCOV file: new.ts");
    }

    /// It was 100 %.
    #[test]
    fn nothing_measured_has_no_percentage() {
        let diff = diff_of("README.md", "words");
        let report = compute_patch_coverage_from_diff_and_lcov(&diff, "");
        assert_eq!(report.patch_coverage_pct, None);
        assert!(report.require(80.0).is_ok(), "a change without code");
    }

    #[test]
    fn an_uncovered_line_is_found_with_any_git_settings() {
        let old = "pub fn a() {}\n";
        let new = "pub fn a() {}\npub fn b() {}\n";
        let dir = crate::services::git_snapshot::repo_with_unusual_diffs(old, new);
        let lcov = dir.path().join("lcov.info");
        fs::write(&lcov, "SF:src/lib.rs\nDA:1,1\nDA:2,0\nend_of_record\n").expect("lcov");
        let report = compute_patch_coverage(dir.path(), "HEAD~1", &lcov).expect("report");
        assert_eq!(report.total_uncovered_lines, 1);
    }

    /// Without a repository both were clean: 100 % coverage, and no drift.
    #[test]
    fn a_failed_git_diff_is_not_a_clean_result() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        // A file in the place of the repository: no parent directory can stand in for it.
        fs::write(root.join(".git"), "gitdir: /nonexistent\n").expect(".git");
        fs::write(
            root.join("lcov.info"),
            "SF:src/a.rs\nDA:1,1\nend_of_record\n",
        )
        .expect("lcov");
        let coverage = compute_patch_coverage(root, "main", &root.join("lcov.info"));
        let error = coverage.expect_err("there is no diff").to_string();
        assert!(
            error.starts_with("`git diff -U0 main..HEAD` failed: "),
            "{error}"
        );
        assert!(doc_contract_drift(root).is_err());
    }

    #[test]
    fn cb1225_flags_pub_fn_sig_change_without_doc_update() {
        let drifted = "\
diff --git a/src/api.rs b/src/api.rs
--- a/src/api.rs
+++ b/src/api.rs
@@ -10,3 +10,3 @@
 /// Computes value.
-pub fn eval(x: i32) -> i32 {
+pub fn eval(x: i32) -> Result<i32, String> {
     Ok(x)
";
        let updated = "\
diff --git a/src/api.rs b/src/api.rs
--- a/src/api.rs
+++ b/src/api.rs
@@ -10,3 +10,3 @@
-/// Computes value.
+/// Computes value or returns Err.
-pub fn eval(x: i32) -> i32 {
+pub fn eval(x: i32) -> Result<i32, String> {
     Ok(x)
";
        assert_eq!(detect_cb1225_in_diff(drifted).len(), 1);
        assert!(detect_cb1225_in_diff(updated).is_empty());
    }
}
