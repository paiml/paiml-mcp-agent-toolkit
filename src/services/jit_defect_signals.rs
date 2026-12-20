#![cfg_attr(coverage_nightly, coverage(off))]
#![deny(clippy::allow_attributes_without_reason)]
//! Just-in-Time (JIT) process defect signals (`#2589`).
//!
//! Implements literature-proven process metrics missing from static AST linters:
//! - Normalized Shannon change entropy (Hassan'09, Kamei'13)
//! - Relative churn with 50-LOC floor (Nagappan & Ball'05, Gil & Lalouche'17)
//! - Effort-normalized risk density (Yang'16)
//! - 180-day BugSpot / BugRecency decay (Graves'00, Kim'08, McIntosh & Kamei'18)
//! - Tangled-commit (>15 files) and generated/lockfile filtering (Herzig & Zeller'13, Da Costa'17)

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::process::Command;

/// Minimum LOC floor preventing tiny glue files from producing extreme ratios.
pub const MIN_LOC_FLOOR: usize = 50;

/// Commits touching strictly more than this many files are treated as tangled
/// (mass formatting, license headers, refactors) and excluded from JIT scoring.
pub const TANGLED_COMMIT_FILE_LIMIT: usize = 15;

/// Strict upper bound on files touched for a commit to count as a focused bug fix.
/// Set to 10 (fable52 review) so rule+contract+test+changelog fixes aren't gutted.
pub const STRICT_BUGFIX_MAX_FILES: usize = 10;

/// Default rolling history window in days (6-month concept-drift horizon, McIntosh & Kamei'18).
pub const DEFAULT_JIT_WINDOW_DAYS: u32 = 180;

/// Commit-level JIT diffusion summary.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommitDiffusion {
    pub sha: String,
    pub files_changed: usize,
    pub lines_added: usize,
    pub lines_deleted: usize,
    pub normalized_entropy: f64,
    pub is_bugfix: bool,
}

/// File-level effort-normalized JIT defect risk summary.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileJitRisk {
    pub file: String,
    pub revisions: usize,
    pub lines_added: usize,
    pub lines_deleted: usize,
    pub loc: usize,
    pub relative_churn: f64,
    pub bugfix_touches: usize,
    pub bug_recency: f64,
    pub risk_density: f64,
}

/// Aggregate JIT process risk report for a repository.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JitRiskReport {
    pub window_days: u32,
    pub commits_analyzed: usize,
    pub tangled_commits_filtered: usize,
    pub mean_normalized_entropy: f64,
    pub high_risk_files: Vec<FileJitRisk>,
    pub recent_commits: Vec<CommitDiffusion>,
}

/// Return `true` if a commit touches more than `TANGLED_COMMIT_FILE_LIMIT` files.
#[must_use]
pub fn is_tangled_commit(files_changed: usize) -> bool {
    files_changed > TANGLED_COMMIT_FILE_LIMIT
}

/// Return `true` if a commit subject + size matches a focused bug-fix commit.
#[must_use]
pub fn is_strict_bugfix_commit(subject: &str, files_changed: usize) -> bool {
    if files_changed == 0 || files_changed > STRICT_BUGFIX_MAX_FILES {
        return false;
    }
    let lower = subject.to_ascii_lowercase();
    lower.starts_with("fix")
        || lower.contains("bug")
        || lower.contains("regression")
        || lower.contains("hotfix")
        || lower.contains("revert")
}

/// Normalized Shannon change entropy in `[0.0, 1.0]` across per-file churn counts.
#[provable_contracts_macros::contract(
    "jit-process-signals-v1.yaml",
    equation = "normalized_change_entropy"
)]
#[must_use]
pub fn normalized_change_entropy(file_churns: &[usize]) -> f64 {
    let nonzero: Vec<usize> = file_churns.iter().copied().filter(|&c| c > 0).collect();
    if nonzero.len() < 2 {
        return 0.0;
    }
    let total: f64 = nonzero.iter().sum::<usize>() as f64;
    let raw_h: f64 = nonzero
        .iter()
        .map(|&c| {
            let p = c as f64 / total;
            -p * p.log2()
        })
        .sum();
    let max_h = (nonzero.len() as f64).log2();
    (raw_h / max_h).clamp(0.0, 1.0)
}

/// Relative code churn with a 50-LOC floor (`(LA + LD) / max(50, LOC)`).
#[provable_contracts_macros::contract(
    "jit-process-signals-v1.yaml",
    equation = "effort_normalized_risk_density"
)]
#[must_use]
pub fn relative_churn(lines_added: usize, lines_deleted: usize, loc: usize) -> f64 {
    let denom = loc.max(MIN_LOC_FLOOR) as f64;
    (lines_added + lines_deleted) as f64 / denom
}

/// Google BugSpot / BugRecency decay over `fix_ages_days` within `window_days`.
/// Age `0.0` (today) maps to `t_b = 1.0` (highest weight); age `window_days` maps to `t_b = 0.0`.
#[must_use]
pub fn bug_recency_score(fix_ages_days: &[f64], window_days: f64) -> f64 {
    let w = window_days.max(1.0);
    fix_ages_days
        .iter()
        .map(|&age| {
            let t_b = (1.0 - (age.clamp(0.0, w) / w)).clamp(0.0, 1.0);
            1.0 / (1.0 + (-12.0 * t_b + 12.0).exp())
        })
        .sum()
}

fn is_ignored_path(path: &str) -> bool {
    path.ends_with("Cargo.lock")
        || path.ends_with("package-lock.json")
        || path.ends_with("yarn.lock")
        || path.ends_with(".snap")
        || path.ends_with(".pb.rs")
        || path.starts_with("docs/")
        || path.ends_with(".md")
}

#[derive(Default)]
struct FileAccum {
    revisions: usize,
    added: usize,
    deleted: usize,
    bugfix_ages_days: Vec<f64>,
}

/// Chronological git commit record with per-file `(path, lines_added, lines_deleted)` numstat.
#[derive(Debug, Clone)]
pub struct ParsedGitCommit {
    pub sha: String,
    pub timestamp: i64,
    pub subject: String,
    pub files: Vec<(String, usize, usize)>,
}

type ParsedCommit = ParsedGitCommit;

/// Fetch chronological (`--reverse`) non-merge, non-tangled commits in `window_days`
/// anchored to HEAD's timestamp (never wall clock). Shared by `embedded_decision_model`
/// and offline temporal evaluators so train and production use identical commit streams.
pub fn fetch_chronological_commits(
    project_path: &Path,
    window_days: u32,
) -> anyhow::Result<Vec<ParsedGitCommit>> {
    let (_head_ts, mut commits) = fetch_parsed_commits(project_path, window_days)?;
    commits.retain(|c| !c.files.is_empty() && !is_tangled_commit(c.files.len()));
    commits.reverse();
    Ok(commits)
}

fn parse_commit_header(rest: &str) -> ParsedCommit {
    let mut parts = rest.splitn(3, '\t');
    let sha = parts.next().unwrap_or_default().to_string();
    let timestamp = parts
        .next()
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);
    let subject = parts.next().unwrap_or_default().to_string();
    ParsedCommit {
        sha,
        timestamp,
        subject,
        files: Vec::new(),
    }
}

fn parse_numstat_line(line: &str) -> Option<(String, usize, usize)> {
    let mut cols = line.splitn(3, '\t');
    let a = cols.next()?.parse::<usize>().ok()?;
    let d = cols.next()?.parse::<usize>().ok()?;
    let p = cols.next()?;
    if p.is_empty() || is_ignored_path(p) {
        return None;
    }
    Some((p.to_string(), a, d))
}

fn parse_git_numstat_log(stdout: &str) -> Vec<ParsedCommit> {
    let mut commits = Vec::new();
    let mut current: Option<ParsedCommit> = None;

    for line in stdout.lines() {
        if let Some(rest) = line.strip_prefix("PMAT_COMMIT\t") {
            if let Some(c) = current.take() {
                commits.push(c);
            }
            current = Some(parse_commit_header(rest));
        } else if let (Some(c), Some(entry)) = (current.as_mut(), parse_numstat_line(line)) {
            c.files.push(entry);
        }
    }
    if let Some(c) = current {
        commits.push(c);
    }
    commits
}

fn fetch_parsed_commits(
    project_path: &Path,
    window_days: u32,
) -> anyhow::Result<(i64, Vec<ParsedCommit>)> {
    let head_out = Command::new("git")
        .arg("-C")
        .arg(project_path)
        .args(["log", "-1", "--format=%ct"])
        .output()?;
    if !head_out.status.success() {
        anyhow::bail!(
            "git log -1 failed in {}: {}",
            project_path.display(),
            String::from_utf8_lossy(&head_out.stderr).trim()
        );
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
            "--numstat",
            "--format=PMAT_COMMIT%x09%H%x09%ct%x09%s",
        ])
        .output()?;

    if !output.status.success() {
        anyhow::bail!(
            "git log failed in {}: {}",
            project_path.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok((head_ts, parse_git_numstat_log(&stdout)))
}

/// Analyze git history under `project_path` over `window_days` anchored to the
/// HEAD commit timestamp (never wall clock, per fable52 determinism review).
pub fn analyze_git_jit_signals(
    project_path: &Path,
    window_days: u32,
) -> anyhow::Result<JitRiskReport> {
    let (head_ts, parsed) = fetch_parsed_commits(project_path, window_days)?;
    Ok(build_jit_report(project_path, parsed, head_ts, window_days))
}

/// Return `(commits_analyzed, strict_fix_commits, file_map)` for ALL existing files
/// touched in `window_days` without top-25 truncation (shared by embedded decision model).
pub fn analyze_git_jit_file_map(
    project_path: &Path,
    window_days: u32,
) -> anyhow::Result<(usize, usize, HashMap<String, FileJitRisk>)> {
    let (head_ts, commits) = fetch_parsed_commits(project_path, window_days)?;
    let mut file_map: HashMap<String, FileAccum> = HashMap::new();
    let mut commits_analyzed = 0usize;
    let mut strict_fix_commits = 0usize;
    for c in commits {
        if c.files.is_empty() || is_tangled_commit(c.files.len()) {
            continue;
        }
        commits_analyzed += 1;
        let is_fix = is_strict_bugfix_commit(&c.subject, c.files.len());
        if is_fix {
            strict_fix_commits += 1;
        }
        let age_days = ((head_ts - c.timestamp).max(0) as f64) / 86_400.0;
        for (path, a, d) in &c.files {
            let entry = file_map.entry(path.clone()).or_default();
            entry.revisions += 1;
            entry.added += *a;
            entry.deleted += *d;
            if is_fix {
                entry.bugfix_ages_days.push(age_days);
            }
        }
    }
    let map = build_all_file_risks(project_path, file_map, f64::from(window_days));
    Ok((commits_analyzed, strict_fix_commits, map))
}

fn build_jit_report(
    project_path: &Path,
    commits: Vec<ParsedCommit>,
    now_ts: i64,
    window_days: u32,
) -> JitRiskReport {
    let mut file_map: HashMap<String, FileAccum> = HashMap::new();
    let mut recent_commits = Vec::new();
    let mut tangled_filtered = 0usize;
    let mut entropy_sum = 0.0f64;

    for c in commits {
        if c.files.is_empty() {
            continue;
        }
        if is_tangled_commit(c.files.len()) {
            tangled_filtered += 1;
            continue;
        }
        let churns: Vec<usize> = c.files.iter().map(|(_, a, d)| a + d).collect();
        let h = normalized_change_entropy(&churns);
        let is_fix = is_strict_bugfix_commit(&c.subject, c.files.len());
        let age_days = ((now_ts - c.timestamp).max(0) as f64) / 86_400.0;
        let la: usize = c.files.iter().map(|(_, a, _)| *a).sum();
        let ld: usize = c.files.iter().map(|(_, _, d)| *d).sum();

        for (path, a, d) in &c.files {
            let entry = file_map.entry(path.clone()).or_default();
            entry.revisions += 1;
            entry.added += *a;
            entry.deleted += *d;
            if is_fix {
                entry.bugfix_ages_days.push(age_days);
            }
        }
        entropy_sum += h;
        recent_commits.push(CommitDiffusion {
            sha: c.sha,
            files_changed: c.files.len(),
            lines_added: la,
            lines_deleted: ld,
            normalized_entropy: h,
            is_bugfix: is_fix,
        });
    }

    let commits_analyzed = recent_commits.len();
    let mean_entropy = if commits_analyzed == 0 {
        0.0
    } else {
        entropy_sum / commits_analyzed as f64
    };
    let high_risk_files = rank_files(project_path, file_map, f64::from(window_days));
    recent_commits.truncate(20);

    JitRiskReport {
        window_days,
        commits_analyzed,
        tangled_commits_filtered: tangled_filtered,
        mean_normalized_entropy: mean_entropy,
        high_risk_files,
        recent_commits,
    }
}

fn build_all_file_risks(
    project_path: &Path,
    file_map: HashMap<String, FileAccum>,
    window_days: f64,
) -> HashMap<String, FileJitRisk> {
    file_map
        .into_iter()
        .filter(|(file, _)| project_path.join(file).is_file())
        .map(|(file, acc)| {
            let loc = std::fs::read_to_string(project_path.join(&file))
                .map_or(MIN_LOC_FLOOR, |s| s.lines().count());
            let rel = relative_churn(acc.added, acc.deleted, loc);
            let raw_recency = bug_recency_score(&acc.bugfix_ages_days, window_days);
            let recency = if raw_recency == 0.0 { 0.0 } else { raw_recency };
            let loc_scale = loc.max(MIN_LOC_FLOOR) as f64 / 50.0;
            let density = rel + (2.0 * recency) / loc_scale;
            let risk = FileJitRisk {
                file: file.clone(),
                revisions: acc.revisions,
                lines_added: acc.added,
                lines_deleted: acc.deleted,
                loc,
                relative_churn: rel,
                bugfix_touches: acc.bugfix_ages_days.len(),
                bug_recency: recency,
                risk_density: density,
            };
            (file, risk)
        })
        .collect()
}

fn rank_files(
    project_path: &Path,
    file_map: HashMap<String, FileAccum>,
    window_days: f64,
) -> Vec<FileJitRisk> {
    let mut ranked: Vec<FileJitRisk> = build_all_file_risks(project_path, file_map, window_days)
        .into_values()
        .collect();
    ranked.sort_by(|a, b| {
        b.risk_density
            .partial_cmp(&a.risk_density)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.file.cmp(&b.file))
    });
    ranked.truncate(25);
    ranked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entropy_relative_churn_and_bug_recency_invariants() {
        assert!((normalized_change_entropy(&[40]) - 0.0).abs() < 1e-9);
        assert!((normalized_change_entropy(&[10, 10, 10, 10]) - 1.0).abs() < 1e-9);
        assert!(normalized_change_entropy(&[30, 5, 5]) < 1.0);
        assert!(normalized_change_entropy(&[30, 5, 5]) > 0.0);

        assert!(is_tangled_commit(20));
        assert!(!is_tangled_commit(5));

        assert!((relative_churn(25, 25, 10) - 1.0).abs() < 1e-9);
        assert!((relative_churn(50, 50, 200) - 0.5).abs() < 1e-9);

        let recent = bug_recency_score(&[1.0], 180.0);
        let old = bug_recency_score(&[170.0], 180.0);
        assert!(recent > old, "recent fix must outweigh old fix");
    }

    #[test]
    fn git_repo_jit_analysis_filters_tangled_and_scores_recent_fix() {
        let dir = tempfile::tempdir().expect("tempdir");
        let run = |args: &[&str]| {
            let st = Command::new("git")
                .arg("-C")
                .arg(dir.path())
                .args(args)
                .status()
                .expect("git");
            assert!(st.success(), "git {args:?} failed");
        };
        run(&["init", "-q"]);
        run(&["config", "user.email", "test@paiml.com"]);
        run(&["config", "user.name", "Test User"]);

        // 1. Tangled 20-file commit (must be filtered out).
        let src = dir.path().join("src");
        std::fs::create_dir_all(&src).expect("mkdir src");
        for i in 0..20 {
            std::fs::write(src.join(format!("m{i:02}.rs")), "pub fn f() {}\n").expect("write");
        }
        run(&["add", "."]);
        run(&["commit", "-q", "-m", "chore: mass formatting"]);

        // 2. Focused recent bug-fix commit on src/m00.rs.
        std::fs::write(src.join("m00.rs"), "pub fn f(x: i32) -> i32 { x + 1 }\n").expect("write");
        run(&["add", "src/m00.rs"]);
        run(&["commit", "-q", "-m", "fix: handle off-by-one in m00"]);

        let report = analyze_git_jit_signals(dir.path(), 180).expect("jit analysis");
        assert_eq!(report.tangled_commits_filtered, 1);
        assert_eq!(report.commits_analyzed, 1);
        assert_eq!(report.high_risk_files[0].file, "src/m00.rs");
        assert_eq!(report.high_risk_files[0].bugfix_touches, 1);
        assert!(report.high_risk_files[0].bug_recency > 0.4);
    }
}
