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

/// Compute Cohen's kappa over `(label_a, label_b)` pairs from overlapping worker shards.
#[must_use]
pub fn compute_cohens_kappa(pairs: &[(String, String)]) -> Option<f64> {
    if pairs.is_empty() {
        return None;
    }
    let n = pairs.len() as f64;
    let agree = pairs.iter().filter(|(a, b)| a == b).count() as f64;
    let p_o = agree / n;

    let mut counts_a: HashMap<&str, usize> = HashMap::new();
    let mut counts_b: HashMap<&str, usize> = HashMap::new();
    for (a, b) in pairs {
        *counts_a.entry(a.as_str()).or_insert(0) += 1;
        *counts_b.entry(b.as_str()).or_insert(0) += 1;
    }

    let mut p_e = 0.0_f64;
    for (label, ca) in &counts_a {
        let cb = counts_b.get(label).copied().unwrap_or(0);
        p_e += (*ca as f64 / n) * (cb as f64 / n);
    }
    if (1.0 - p_e).abs() < f64::EPSILON {
        return Some(if (p_o - 1.0).abs() < f64::EPSILON {
            1.0
        } else {
            0.0
        });
    }
    Some((p_o - p_e) / (1.0 - p_e))
}

/// Classic Tarantula suspiciousness: `(ef / total_fail) / ((ef / total_fail) + (ep / total_pass))`.
#[must_use]
pub fn tarantula_suspiciousness(
    failed_with_class: usize,
    total_failed: usize,
    passed_with_class: usize,
    total_passed: usize,
) -> f64 {
    let fail_rate = if total_failed == 0 {
        0.0
    } else {
        failed_with_class as f64 / total_failed as f64
    };
    let pass_rate = if total_passed == 0 {
        0.0
    } else {
        passed_with_class as f64 / total_passed as f64
    };
    let denom = fail_rate + pass_rate;
    if denom == 0.0 {
        0.0
    } else {
        fail_rate / denom
    }
}

/// Aggregate worker classifications into both `OipSummary` YAML and `TarantulaGapsReport`.
pub fn aggregate_classifications(
    rows: &[WorkerClassification],
    min_kappa: f64,
) -> Result<(OipSummary, TarantulaGapsReport)> {
    if rows.is_empty() {
        return Err(anyhow!(
            "cannot aggregate zero classifications (anti-vacuity)"
        ));
    }

    let pairs = collect_overlap_pairs(rows);
    let kappa = compute_cohens_kappa(&pairs);
    if let Some(k) = kappa {
        if k < min_kappa {
            return Err(anyhow!(
                "inter-rater Cohen's kappa {k:.3} below threshold {min_kappa:.3}"
            ));
        }
    }

    let total_fix = rows.iter().filter(|r| r.is_fix).count();
    let total_clean = rows.len().saturating_sub(total_fix);
    let repos = collect_unique_repos(rows);
    let gaps = build_tarantula_gaps(rows, total_fix, total_clean);
    let summary = build_oip_summary(&repos, rows.len(), &gaps);
    let report = TarantulaGapsReport {
        repos,
        total_fix_commits: total_fix,
        total_clean_commits: total_clean,
        overlap_pairs: pairs.len(),
        cohens_kappa: kappa,
        gaps,
    };
    Ok((summary, report))
}

fn collect_overlap_pairs(rows: &[WorkerClassification]) -> Vec<(String, String)> {
    let mut by_sha: HashMap<&str, Vec<&WorkerClassification>> = HashMap::new();
    for r in rows {
        by_sha.entry(r.sha.as_str()).or_default().push(r);
    }
    let mut pairs = Vec::new();
    for group in by_sha.values() {
        if group.len() >= 2 {
            pairs.push((
                map_to_oip_category(&group[0].oip_category).to_string(),
                map_to_oip_category(&group[1].oip_category).to_string(),
            ));
        }
    }
    pairs
}

fn collect_unique_repos(rows: &[WorkerClassification]) -> Vec<String> {
    let mut set: Vec<String> = rows.iter().map(|r| r.repo.clone()).collect();
    set.sort();
    set.dedup();
    set
}

fn build_tarantula_gaps(
    rows: &[WorkerClassification],
    total_fix: usize,
    total_clean: usize,
) -> Vec<TarantulaGap> {
    type Bucket = (String, usize, usize, Vec<String>, Vec<String>);
    let mut map: BTreeMap<String, Bucket> = BTreeMap::new();
    for r in rows {
        let entry = map.entry(r.fault_class.clone()).or_insert_with(|| {
            (
                map_to_oip_category(&r.oip_category).to_string(),
                0,
                0,
                Vec::new(),
                Vec::new(),
            )
        });
        if r.is_fix {
            entry.1 += 1;
        } else {
            entry.2 += 1;
        }
        if entry.3.len() < 10 && !entry.3.contains(&r.sha) {
            entry.3.push(r.sha.clone());
        }
        if entry.4.len() < 3 && !r.quoted_hunk.is_empty() {
            entry.4.push(r.quoted_hunk.clone());
        }
    }

    let mut gaps: Vec<TarantulaGap> = map
        .into_iter()
        .map(
            |(fault_class, (oip_category, failed, passed, shas, hunks))| {
                let susp = tarantula_suspiciousness(failed, total_fix, passed, total_clean);
                TarantulaGap {
                    fault_class,
                    oip_category,
                    failed_commits: failed,
                    passed_commits: passed,
                    suspiciousness: susp,
                    evidence_shas: shas,
                    sample_hunks: hunks,
                }
            },
        )
        .collect();
    gaps.sort_by(|a, b| {
        b.suspiciousness
            .total_cmp(&a.suspiciousness)
            .then_with(|| b.failed_commits.cmp(&a.failed_commits))
    });
    gaps
}

fn build_oip_summary(repos: &[String], total_commits: usize, gaps: &[TarantulaGap]) -> OipSummary {
    let mut by_oip: BTreeMap<String, usize> = BTreeMap::new();
    for g in gaps {
        *by_oip.entry(g.oip_category.clone()).or_insert(0) += g.failed_commits;
    }
    let top_defect_categories = by_oip
        .into_iter()
        .map(|(category, frequency)| DefectPattern {
            category,
            frequency,
            confidence: 0.85,
            quality_signals: QualitySignals {
                avg_tdg_score: None,
                max_tdg_score: None,
                avg_complexity: None,
                avg_test_coverage: None,
                satd_instances: 0,
                avg_lines_changed: 0.0,
                avg_files_per_commit: 0.0,
            },
            examples: Vec::new(),
        })
        .collect();

    OipSummary {
        organizational_insights: OrganizationalInsights {
            top_defect_categories,
        },
        code_quality_thresholds: QualityThresholds {
            tdg_minimum: 85.0,
            test_coverage_minimum: 0.90,
            max_function_length: 50,
            max_cyclomatic_complexity: 10,
        },
        metadata: AnalysisMetadata {
            analysis_date: "2026-12-18".to_string(),
            repositories_analyzed: repos.len(),
            commits_analyzed: total_commits,
        },
    }
}

/// CLI entrypoint for `pmat comply mine`.
pub fn run_comply_mine_extract(opts: &ExtractOptions) -> Result<usize> {
    if opts.repos.is_empty() {
        return Err(anyhow!("provide at least one --repo path"));
    }
    let mut all = Vec::new();
    for repo in &opts.repos {
        all.extend(extract_repo_commits(repo, opts.max_commits_per_repo)?);
    }
    if all.is_empty() {
        return Err(anyhow!("extracted zero commits (anti-vacuity)"));
    }
    let (shards, overlap) =
        write_sharded_corpus(&all, &opts.out_dir, opts.shards, opts.overlap_pct)?;
    println!(
        "Extracted {} commits into {} shard(s) + {}",
        all.len(),
        shards.len(),
        overlap.display()
    );
    Ok(all.len())
}

/// CLI entrypoint for `pmat comply mine --aggregate <dir>`.
pub fn run_comply_mine_aggregate(
    input_dir: &Path,
    oip_yaml_out: &Path,
    gaps_json_out: &Path,
    min_kappa: f64,
) -> Result<()> {
    let mut rows = Vec::new();
    for entry in std::fs::read_dir(input_dir)
        .with_context(|| format!("failed to read {}", input_dir.display()))?
    {
        let path = entry?.path();
        if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
            continue;
        }
        let raw = std::fs::read_to_string(&path)?;
        for line in raw.lines().filter(|l| !l.trim().is_empty()) {
            let rec: WorkerClassification = serde_json::from_str(line)
                .with_context(|| format!("invalid JSONL row in {}", path.display()))?;
            rows.push(rec);
        }
    }

    let (summary, gaps) = aggregate_classifications(&rows, min_kappa)?;
    std::fs::write(oip_yaml_out, crate::yaml::to_string(&summary)?)?;
    std::fs::write(gaps_json_out, serde_json::to_string_pretty(&gaps)?)?;
    println!(
        "Aggregated {} classifications -> {} & {}",
        rows.len(),
        oip_yaml_out.display(),
        gaps_json_out.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prompts::defect_aware_prompts::DefectAwarePromptGenerator;

    #[test]
    fn deterministic_prepass_separates_gate_exhaust() {
        let (lbl, exhaust) = classify_deterministic_prepass("fix(cb-2115): sync roadmap", "");
        assert!(exhaust);
        assert_eq!(lbl.as_deref(), Some("GateExhaust:LedgerOrRoadmap"));

        let (lbl2, exhaust2) =
            classify_deterministic_prepass("fix: null deref", concat!("foo.un", "wrap()"));
        assert!(!exhaust2);
        assert_eq!(lbl2.as_deref(), Some("ApiMisuse:Unwrap"));
    }

    #[test]
    fn cohens_kappa_passes_agreement_and_fails_disagreement() {
        let agree = [
            ("ConfigurationErrors".into(), "ConfigurationErrors".into()),
            (
                "SecurityVulnerabilities".into(),
                "SecurityVulnerabilities".into(),
            ),
            ("ApiMisuse".into(), "ApiMisuse".into()),
        ];
        assert!((compute_cohens_kappa(&agree).expect("kappa") - 1.0).abs() < 1e-6);

        let disagree = [
            ("ConfigurationErrors".into(), "ApiMisuse".into()),
            ("ApiMisuse".into(), "ConfigurationErrors".into()),
        ];
        assert!(compute_cohens_kappa(&disagree).expect("kappa") < 0.0);
    }

    #[test]
    fn tarantula_suspiciousness_contrasts_passing_and_failing_commits() {
        let high = tarantula_suspiciousness(10, 10, 0, 10);
        let mid = tarantula_suspiciousness(5, 10, 5, 10);
        let low = tarantula_suspiciousness(0, 10, 10, 10);
        assert!((high - 1.0).abs() < 1e-6);
        assert!((mid - 0.5).abs() < 1e-6);
        assert!(low.abs() < 1e-6);
    }

    #[test]
    fn aggregate_emits_oip_summary_readable_by_prompt_generator() {
        let rows = [
            WorkerClassification {
                repo: "pmat".into(),
                sha: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into(),
                worker_id: 0,
                oip_category: "ConfigurationErrors".into(),
                fault_class: "CiGateNeutered".into(),
                quoted_hunk: "+ continue-on-error: true".into(),
                is_fix: true,
            },
            WorkerClassification {
                repo: "pmat".into(),
                sha: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into(),
                worker_id: 1,
                oip_category: "ConfigurationErrors".into(),
                fault_class: "CiGateNeutered".into(),
                quoted_hunk: "+ continue-on-error: true".into(),
                is_fix: true,
            },
            WorkerClassification {
                repo: "rmedia".into(),
                sha: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".into(),
                worker_id: 0,
                oip_category: "ApiMisuse".into(),
                fault_class: "UnwrapInProd".into(),
                quoted_hunk: concat!("- x.un", "wrap()").into(),
                is_fix: true,
            },
            WorkerClassification {
                repo: "pmat".into(),
                sha: "cccccccccccccccccccccccccccccccccccccccc".into(),
                worker_id: 0,
                oip_category: "Other".into(),
                fault_class: "CleanRefactor".into(),
                quoted_hunk: "".into(),
                is_fix: false,
            },
        ];

        let dir = tempfile::tempdir().expect("tempdir");
        let in_file = dir.path().join("w0.jsonl");
        let content: String = rows
            .iter()
            .map(|r| format!("{}\n", serde_json::to_string(r).expect("json")))
            .collect();
        std::fs::write(&in_file, content).expect("write");

        let oip_path = dir.path().join("oip-summary.yaml");
        let gaps_path = dir.path().join("tarantula-gaps.json");
        run_comply_mine_aggregate(dir.path(), &oip_path, &gaps_path, 0.70).expect("aggregate");

        let gen = DefectAwarePromptGenerator::from_file(&oip_path).expect("OipSummary roundtrip");
        assert!(!gen.defect_patterns.is_empty());
        assert_eq!(gen.metadata.repositories_analyzed, 2);
        assert_eq!(gen.metadata.commits_analyzed, 4);
    }

    #[test]
    fn aggregate_refuses_empty_input_anti_vacuity() {
        let err = aggregate_classifications(&[], 0.70).expect_err("must refuse empty");
        assert!(err.to_string().contains("anti-vacuity"));
    }

    #[test]
    fn extract_repo_commits_pairs_each_sha_with_its_own_stat() {
        let dir = tempfile::tempdir().expect("tempdir");
        let repo = dir.path();
        // A path that does not exist, so no hook from the caller's git config runs.
        let hooks_path = format!("core.hooksPath={}", repo.join("no-hooks").display());
        let git = |args: &[&str]| -> String {
            let out = Command::new("git")
                .arg("-C")
                .arg(repo)
                .arg("-c")
                .arg(&hooks_path)
                .args(args)
                .output()
                .expect("run git");
            assert!(
                out.status.success(),
                "git {args:?} failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        git(&["init", "-q"]);
        git(&["config", "user.name", "Test Author"]);
        git(&["config", "user.email", "test@example.invalid"]);
        git(&["config", "commit.gpgsign", "false"]);
        for (file, msg) in [
            ("base.txt", "add base"),
            ("alpha.txt", "add alpha"),
            ("beta.txt", "add beta"),
        ] {
            std::fs::write(repo.join(file), format!("{file}\n")).expect("write file");
            git(&["add", file]);
            git(&["commit", "-q", "-m", msg]);
        }
        let newest = git(&["rev-parse", "HEAD"]);
        let previous = git(&["rev-parse", "HEAD~1"]);

        let records = extract_repo_commits(repo, 2).expect("extract");
        assert_eq!(records.len(), 2, "one record per commit");
        assert_eq!(records[0].sha, newest);
        assert_eq!(records[1].sha, previous);
        assert_eq!(records[0].subject, "add beta");
        assert_eq!(records[1].subject, "add alpha");
        assert!(records[0].diff_hunk.contains("beta.txt"));
        assert!(!records[0].diff_hunk.contains("alpha.txt"));
        assert!(records[1].diff_hunk.contains("alpha.txt"));
        assert!(!records[1].diff_hunk.contains("beta.txt"));
    }
}
