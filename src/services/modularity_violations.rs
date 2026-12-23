#![cfg_attr(coverage_nightly, coverage(off))]
#![deny(clippy::allow_attributes_without_reason)]
//! Evolutionary modularity violations (`CB-1221`, `#2591`, Wong'11, Xiao'16).
//!
//! Mines non-tangled (`<= 15` files) source-file co-change pairs over a
//! HEAD-commit-anchored 180-day window (`support >= 4`, `confidence >= 0.50`)
//! and flags pairs that lack any syntactic import, `mod`, or `include!()` edge.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::process::Command;

/// Minimum number of shared non-tangled commits to form an evolutionary pair.
pub const MIN_COCHANGE_SUPPORT: usize = 4;

/// Minimum directional co-change confidence (`support / min(count_a, count_b)`).
pub const MIN_COCHANGE_CONFIDENCE: f64 = 0.50;

/// Commits touching strictly more than this many files are excluded as tangled.
pub const MAX_COCHANGE_COMMIT_FILES: usize = 15;

/// Default HEAD-anchored history window in days.
pub const DEFAULT_COUPLING_WINDOW_DAYS: u32 = 180;

/// A pair of source files that co-change frequently without a syntactic edge.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModularityViolation {
    pub file_a: String,
    pub file_b: String,
    pub support: usize,
    pub confidence: f64,
}

fn is_eligible_source_file(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let is_code = lower.ends_with(".rs")
        || lower.ends_with(".ts")
        || lower.ends_with(".tsx")
        || lower.ends_with(".py")
        || lower.ends_with(".go");
    if !is_code {
        return false;
    }
    !lower.starts_with("tests/")
        && !lower.contains("/tests/")
        && !lower.ends_with("_tests.rs")
        && !lower.ends_with("_test.rs")
}

fn parse_commit_file_sets(stdout: &str) -> Vec<Vec<String>> {
    let mut commits = Vec::new();
    let mut current: Vec<String> = Vec::new();

    for line in stdout.lines() {
        if line == "PMAT_COCHANGE" {
            if !current.is_empty() {
                commits.push(std::mem::take(&mut current));
            }
            continue;
        }
        let trimmed = line.trim();
        if !trimmed.is_empty() && is_eligible_source_file(trimmed) {
            current.push(trimmed.to_string());
        }
    }
    if !current.is_empty() {
        commits.push(current);
    }
    commits
}

fn file_stem(path: &str) -> &str {
    Path::new(path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
}

fn file_name(path: &str) -> &str {
    Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
}

/// Return `true` if `src` references `other_path` via `include!()`, `mod`, `use`, or `import`.
#[must_use]
pub fn source_references_file(src: &str, other_path: &str) -> bool {
    let fname = file_name(other_path);
    let stem = file_stem(other_path);
    if !fname.is_empty() && src.contains(fname) {
        return true;
    }
    if stem.len() >= 2 && stem != "mod" && stem != "lib" && stem != "main" {
        let mod_pat = format!("mod {stem}");
        let use_pat = format!("::{stem}");
        let import_pat = format!("import {stem}");
        if src.contains(&mod_pat) || src.contains(&use_pat) || src.contains(&import_pat) {
            return true;
        }
    }
    false
}

/// Return `true` if `file_a` and `file_b` have a direct syntactic/include edge or
/// share a common `include!()` parent in the same directory (fable52 Guardrail #5).
fn has_syntactic_or_include_edge(
    project_path: &Path,
    file_a: &str,
    file_b: &str,
    cache: &mut HashMap<String, String>,
) -> bool {
    let src_a = read_cached(project_path, file_a, cache);
    let src_b = read_cached(project_path, file_b, cache);
    if source_references_file(&src_a, file_b) || source_references_file(&src_b, file_a) {
        return true;
    }
    same_dir_shared_include(project_path, file_a, file_b, cache)
}

fn same_dir_shared_include(
    project_path: &Path,
    file_a: &str,
    file_b: &str,
    cache: &mut HashMap<String, String>,
) -> bool {
    let parent_a = Path::new(file_a).parent();
    let parent_b = Path::new(file_b).parent();
    if parent_a != parent_b {
        return false;
    }
    let Some(rel_dir) = parent_a else {
        return false;
    };
    let name_a = file_name(file_a);
    let name_b = file_name(file_b);
    let Ok(entries) = std::fs::read_dir(project_path.join(rel_dir)) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let rel = path
            .strip_prefix(project_path)
            .unwrap_or(&path)
            .to_string_lossy()
            .to_string();
        let content = read_cached(project_path, &rel, cache);
        if content.contains("include!(") && content.contains(name_a) && content.contains(name_b) {
            return true;
        }
    }
    false
}

fn read_cached(project_path: &Path, rel: &str, cache: &mut HashMap<String, String>) -> String {
    if let Some(s) = cache.get(rel) {
        return s.clone();
    }
    let content = std::fs::read_to_string(project_path.join(rel)).unwrap_or_default();
    cache.insert(rel.to_string(), content.clone());
    content
}

/// Detect evolutionary modularity violations over a HEAD-anchored `window_days` window.
#[provable_contracts_macros::contract(
    "evolutionary-coupling-v1.yaml",
    equation = "modularity_violation_detection"
)]
pub fn detect_modularity_violations(
    project_path: &Path,
    window_days: u32,
) -> anyhow::Result<Vec<ModularityViolation>> {
    if !crate::utils::verdict_hygiene::is_git_repository(project_path) {
        anyhow::bail!("{} is not in a git repository", project_path.display());
    }
    let head_out = Command::new("git")
        .arg("-C")
        .arg(project_path)
        .args(["log", "-1", "--format=%ct"])
        .output()?;
    if !head_out.status.success() {
        anyhow::bail!("git has no commit to read");
    }
    let head_ts: i64 = String::from_utf8_lossy(&head_out.stdout)
        .trim()
        .parse()
        .unwrap_or(0);
    let cutoff_ts = head_ts.saturating_sub(i64::from(window_days) * 86_400);
    let since_arg = format!("--since=@{cutoff_ts}");
    let output = Command::new("git")
        .arg("-C")
        .arg(project_path)
        .args([
            "log",
            "HEAD",
            &since_arg,
            "--no-merges",
            "--no-renames",
            "--name-only",
            "--format=format:PMAT_COCHANGE",
        ])
        .output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        anyhow::bail!("`git log` failed: {}", stderr.trim());
    }
    let commits = parse_commit_file_sets(&String::from_utf8_lossy(&output.stdout));
    Ok(mine_violations(project_path, commits))
}

fn count_cochange_pairs(
    commits: Vec<Vec<String>>,
) -> (HashMap<String, usize>, HashMap<(String, String), usize>) {
    let mut file_counts: HashMap<String, usize> = HashMap::new();
    let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();

    for files in commits {
        let unique: Vec<String> = files
            .into_iter()
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        if unique.len() < 2 || unique.len() > MAX_COCHANGE_COMMIT_FILES {
            continue;
        }
        for f in &unique {
            *file_counts.entry(f.clone()).or_insert(0) += 1;
        }
        record_pairs(&unique, &mut pair_counts);
    }
    (file_counts, pair_counts)
}

fn record_pairs(unique: &[String], pair_counts: &mut HashMap<(String, String), usize>) {
    for i in 0..unique.len() {
        for j in (i + 1)..unique.len() {
            let pair = if unique[i] < unique[j] {
                (unique[i].clone(), unique[j].clone())
            } else {
                (unique[j].clone(), unique[i].clone())
            };
            *pair_counts.entry(pair).or_insert(0) += 1;
        }
    }
}

fn mine_violations(project_path: &Path, commits: Vec<Vec<String>>) -> Vec<ModularityViolation> {
    let (file_counts, pair_counts) = count_cochange_pairs(commits);
    let mut cache: HashMap<String, String> = HashMap::new();
    let mut violations: Vec<ModularityViolation> = pair_counts
        .into_iter()
        .filter_map(|((a, b), support)| {
            evaluate_pair(project_path, &a, &b, support, &file_counts, &mut cache)
        })
        .collect();
    violations.sort_by(|x, y| {
        y.support
            .cmp(&x.support)
            .then_with(|| x.file_a.cmp(&y.file_a))
            .then_with(|| x.file_b.cmp(&y.file_b))
    });
    violations.truncate(25);
    violations
}

fn evaluate_pair(
    project_path: &Path,
    a: &str,
    b: &str,
    support: usize,
    file_counts: &HashMap<String, usize>,
    cache: &mut HashMap<String, String>,
) -> Option<ModularityViolation> {
    if support < MIN_COCHANGE_SUPPORT {
        return None;
    }
    let min_c = file_counts
        .get(a)
        .copied()
        .unwrap_or(support)
        .min(file_counts.get(b).copied().unwrap_or(support));
    let conf = support as f64 / min_c.max(1) as f64;
    if conf < MIN_COCHANGE_CONFIDENCE || has_syntactic_or_include_edge(project_path, a, b, cache) {
        return None;
    }
    Some(ModularityViolation {
        file_a: a.to_string(),
        file_b: b.to_string(),
        support,
        confidence: conf,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git_run(dir: &Path, args: &[&str]) {
        let st = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .status()
            .expect("git");
        assert!(st.success(), "git {args:?} failed");
    }

    #[test]
    fn flags_hidden_cochange_and_excludes_include_and_import_pairs() {
        let dir = tempfile::tempdir().expect("tempdir");
        git_run(dir.path(), &["init", "-q"]);
        let src = dir.path().join("src");
        std::fs::create_dir_all(&src).expect("mkdir src");

        // Parent that includes part_a.rs and part_b.rs (pmat include!() idiom).
        std::fs::write(
            src.join("parent.rs"),
            "include!(\"part_a.rs\");\ninclude!(\"part_b.rs\");\n",
        )
        .expect("write parent");

        for i in 0..4 {
            // Hidden modularity violation pair: alpha.rs & beta.rs have NO import/include edge.
            std::fs::write(
                src.join("alpha.rs"),
                format!("pub fn a() -> i32 {{ {i} }}\n"),
            )
            .expect("write alpha");
            std::fs::write(
                src.join("beta.rs"),
                format!("pub fn b() -> i32 {{ {i} }}\n"),
            )
            .expect("write beta");
            // include!() sibling pair: part_a.rs & part_b.rs (MUST be excluded).
            std::fs::write(src.join("part_a.rs"), format!("fn pa() -> i32 {{ {i} }}\n"))
                .expect("write part_a");
            std::fs::write(src.join("part_b.rs"), format!("fn pb() -> i32 {{ {i} }}\n"))
                .expect("write part_b");
            // Syntactically linked pair: caller.rs uses callee.rs (MUST be excluded).
            std::fs::write(
                src.join("caller.rs"),
                format!("use crate::callee;\npub fn c() -> i32 {{ {i} }}\n"),
            )
            .expect("write caller");
            std::fs::write(
                src.join("callee.rs"),
                format!("pub fn d() -> i32 {{ {i} }}\n"),
            )
            .expect("write callee");

            git_run(dir.path(), &["add", "."]);
            git_run(
                dir.path(),
                &[
                    "-c",
                    "user.email=t@paiml.com",
                    "-c",
                    "user.name=T",
                    "commit",
                    "--no-verify",
                    "-q",
                    "-m",
                    &format!("feat: step {i}"),
                ],
            );
        }

        let violations = detect_modularity_violations(dir.path(), 180).expect("detect");
        let pairs: Vec<(&str, &str)> = violations
            .iter()
            .map(|v| (v.file_a.as_str(), v.file_b.as_str()))
            .collect();
        assert!(
            pairs.contains(&("src/alpha.rs", "src/beta.rs")),
            "expected hidden pair (src/alpha.rs, src/beta.rs), got {pairs:?}"
        );
        assert!(
            !pairs.contains(&("src/part_a.rs", "src/part_b.rs")),
            "include!() sibling pair must be excluded, got {pairs:?}"
        );
        assert!(
            !pairs.contains(&("src/callee.rs", "src/caller.rs")),
            "syntactically linked pair must be excluded, got {pairs:?}"
        );
    }

    #[test]
    fn without_history_there_is_an_error_and_no_clean_result() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(detect_modularity_violations(dir.path(), 180).is_err());
        git_run(dir.path(), &["init", "-q", "--template="]);
        assert!(detect_modularity_violations(dir.path(), 180).is_err());
    }
}
