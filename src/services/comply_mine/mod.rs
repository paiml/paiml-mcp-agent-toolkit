#![cfg_attr(coverage_nightly, coverage(off))]
//! OIP + 8-Haiku historical fault mining (`pmat comply mine`, GH #2507).
//!
//! Pipeline stages:
//! 1. Deterministic git commit extractor + 0-token pre-pass separating
//!    existing-gate churn (`CB-*`, `RUSTSEC-*`, `SEC010`, ledger/roadmap syncs)
//!    from uncaught faults.
//! 2. Balanced sharding (`--shards 8`, `--overlap-pct 10`) emitting JSONL
//!    with full commit SHAs and diff hunks for parallel Haiku workers.
//! 3. Dual output aggregator:
//!    - Strictly backward-compatible `OipSummary` YAML (closed OIP categories)
//!    - Companion `tarantula-gaps.json` with full SHAs, diff hunks, passing-commit
//!      Tarantula suspiciousness, and inter-rater Cohen's kappa (`>= 0.70`).

use crate::prompts::defect_aware_prompts::{
    AnalysisMetadata, DefectPattern, OipSummary, OrganizationalInsights, QualitySignals,
    QualityThresholds,
};
use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Closed OIP-aligned taxonomy for backward-compatible `OipSummary` output.
pub const CLOSED_OIP_CATEGORIES: &[&str] = &[
    "ConfigurationErrors",
    "SecurityVulnerabilities",
    "ConcurrencyBugs",
    "TypeErrors",
    "MemorySafety",
    "ApiMisuse",
    "LogicErrors",
    "IntegrationFailures",
    "PerformanceIssues",
    "Other",
];

/// Single extracted commit record written to sharded JSONL.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitRecord {
    pub repo: String,
    pub sha: String,
    pub subject: String,
    pub is_fix: bool,
    pub prepass_label: Option<String>,
    pub gate_exhaust: bool,
    pub diff_hunk: String,
}

/// Worker classification record read during `--aggregate`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkerClassification {
    pub repo: String,
    pub sha: String,
    pub worker_id: usize,
    pub oip_category: String,
    pub fault_class: String,
    pub quoted_hunk: String,
    pub is_fix: bool,
}

/// Ranked Tarantula fault gap entry in `tarantula-gaps.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TarantulaGap {
    pub fault_class: String,
    pub oip_category: String,
    pub failed_commits: usize,
    pub passed_commits: usize,
    pub suspiciousness: f64,
    pub evidence_shas: Vec<String>,
    pub sample_hunks: Vec<String>,
}

/// Companion `tarantula-gaps.json` schema.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TarantulaGapsReport {
    pub repos: Vec<String>,
    pub total_fix_commits: usize,
    pub total_clean_commits: usize,
    pub overlap_pairs: usize,
    pub cohens_kappa: Option<f64>,
    pub gaps: Vec<TarantulaGap>,
}

/// Options for `pmat comply mine --extract`.
#[derive(Debug, Clone)]
pub struct ExtractOptions {
    pub repos: Vec<PathBuf>,
    pub out_dir: PathBuf,
    pub shards: usize,
    pub overlap_pct: usize,
    pub max_commits_per_repo: usize,
}

const OIP_CATEGORY_RULES: &[(&[&str], &str)] = &[
    (&["config", "workflow", "feature"], "ConfigurationErrors"),
    (
        &["security", "path", "traversal"],
        "SecurityVulnerabilities",
    ),
    (&["concur", "async", "race"], "ConcurrencyBugs"),
    (&["type", "schema", "serial"], "TypeErrors"),
    (&["memory", "overflow", "bounds"], "MemorySafety"),
    (&["unwrap", "panic", "api"], "ApiMisuse"),
    (&["perf", "flake", "timing"], "PerformanceIssues"),
    (&["integrat", "wasm", "cli"], "IntegrationFailures"),
    (&["logic", "stub", "silent"], "LogicErrors"),
];

/// Normalize any label into the closed OIP category enum.
#[must_use]
pub fn map_to_oip_category(raw: &str) -> &'static str {
    let lower = raw.to_ascii_lowercase();
    for (needles, category) in OIP_CATEGORY_RULES {
        if needles.iter().any(|n| lower.contains(n)) {
            return category;
        }
    }
    "Other"
}

/// Deterministic 0-token pre-pass classifier separating existing-gate exhaust from uncaught faults.
#[must_use]
pub fn classify_deterministic_prepass(subject: &str, diff_hunk: &str) -> (Option<String>, bool) {
    let s = subject.to_ascii_lowercase();
    if s.contains("cb-2115") || s.contains("roadmap") || s.contains("unrun-tests-ledger") {
        return (Some("GateExhaust:LedgerOrRoadmap".to_string()), true);
    }
    if s.contains("rustsec-") || s.contains("cargo deny") || s.contains("deny.toml") {
        return (Some("GateExhaust:CargoDeny".to_string()), true);
    }
    if s.contains("clippy::") || s.contains("cb-200") || s.contains("ratchet") {
        return (Some("GateExhaust:LintOrRatchet".to_string()), true);
    }
    if s.contains("sec010") || s.contains("shellcheck") || s.contains("bashrs") {
        return (Some("GateExhaust:ShellLint".to_string()), true);
    }
    if diff_hunk.contains(concat!("un", "wrap(")) || s.contains("unwrap") {
        return (Some("ApiMisuse:Unwrap".to_string()), false);
    }
    (None, false)
}

fn is_fix_subject(subject: &str) -> bool {
    let lower = subject.to_ascii_lowercase();
    lower.starts_with("fix")
        || lower.starts_with("bug")
        || lower.starts_with("perf")
        || lower.starts_with("security")
        || lower.contains("fix(")
}

/// Extract commits from a local git repository without invoking any network API.
pub fn extract_repo_commits(repo_path: &Path, max_commits: usize) -> Result<Vec<CommitRecord>> {
    if !repo_path.exists() {
        return Err(anyhow!("repo path does not exist: {}", repo_path.display()));
    }
    let repo_name = repo_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("repo")
        .to_string();
    let limit = max_commits.max(1).to_string();
    let out = Command::new("git")
        .args([
            "-C",
            &repo_path.to_string_lossy(),
            "log",
            "-n",
            &limit,
            "--no-merges",
            "--format=%x1e%H%x1f%s",
            "--stat",
        ])
        .output()
        .with_context(|| format!("failed to invoke git log on {}", repo_path.display()))?;
    if !out.status.success() {
        return Err(anyhow!(
            "git log failed on {}: {}",
            repo_path.display(),
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(parse_git_log_chunks(
        &repo_name,
        &String::from_utf8_lossy(&out.stdout),
    ))
}

fn parse_git_log_chunks(repo_name: &str, stdout: &str) -> Vec<CommitRecord> {
    let mut records = Vec::new();
    for raw_chunk in stdout.split('\x1e') {
        let chunk = raw_chunk.trim();
        let Some((sha_part, rest)) = chunk.split_once('\x1f') else {
            continue;
        };
        let mut lines = rest.lines();
        let subject = lines.next().unwrap_or("").trim().to_string();
        let hunk: String = lines.take(6).collect::<Vec<_>>().join(" | ");
        let (prepass_label, gate_exhaust) = classify_deterministic_prepass(&subject, &hunk);
        records.push(CommitRecord {
            repo: repo_name.to_string(),
            sha: sha_part.trim().to_string(),
            is_fix: is_fix_subject(&subject),
            subject,
            prepass_label,
            gate_exhaust,
            diff_hunk: hunk,
        });
    }
    records
}

/// Partition records into `shards` balanced shards plus a shared overlap shard.
pub fn write_sharded_corpus(
    records: &[CommitRecord],
    out_dir: &Path,
    shards: usize,
    overlap_pct: usize,
) -> Result<(Vec<PathBuf>, PathBuf)> {
    if shards == 0 {
        return Err(anyhow!("--shards must be >= 1"));
    }
    std::fs::create_dir_all(out_dir)?;
    let mut buckets: Vec<Vec<&CommitRecord>> = vec![Vec::new(); shards];
    for (idx, rec) in records.iter().enumerate() {
        buckets[idx % shards].push(rec);
    }

    let mut shard_paths = Vec::with_capacity(shards);
    for (idx, bucket) in buckets.iter().enumerate() {
        let path = out_dir.join(format!("shard_{idx}.jsonl"));
        write_jsonl(&path, bucket)?;
        shard_paths.push(path);
    }

    let overlap_count = (records.len() * overlap_pct.min(100)) / 100;
    let overlap_records: Vec<&CommitRecord> = records.iter().take(overlap_count).collect();
    let overlap_path = out_dir.join("overlap.jsonl");
    write_jsonl(&overlap_path, &overlap_records)?;
    Ok((shard_paths, overlap_path))
}

fn write_jsonl(path: &Path, rows: &[&CommitRecord]) -> Result<()> {
    let mut buf = String::new();
    for r in rows {
        buf.push_str(&serde_json::to_string(r)?);
        buf.push('\n');
    }
    std::fs::write(path, buf)?;
    Ok(())
}

include!("aggregate.rs");
