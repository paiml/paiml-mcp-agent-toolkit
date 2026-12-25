#![cfg_attr(coverage_nightly, coverage(off))]
//! Kaizen Handler - Autonomous continuous improvement (Toyota Way)
//!
//! Orchestrates deterministic fixes (clippy --fix, cargo fmt) and optional
//! AI sub-agent delegation for complex issues. One-shot by default:
//! scan -> fix -> report -> exit.

pub mod fixing;
pub mod git_ops;
pub mod prioritization;
pub mod reporting;
pub mod scanning;

#[cfg(test)]
mod fixing_tests;

use crate::cli::commands::KaizenOutputFormat;
use crate::cli::handlers::comply_handlers::cross_crate_handlers::discover_workspace_crates;
use crate::services::git_snapshot::RUST_FILES;
use anyhow::Result;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Command;

// Re-export submodule items used within the crate
pub(crate) use fixing::{apply_safe_fixes, commit_since, is_fixable, spawn_agents, undo_point};
pub(crate) use git_ops::{create_github_issues, push_changes};
pub(crate) use prioritization::{enrich_with_tarantula, sort_findings};
pub(crate) use reporting::output_report;
pub(crate) use scanning::scan_crate;

/// Starts a command by program name. Tests put scripts in the place of `cargo` and `claude`.
pub(crate) type Tools<'a> = &'a dyn Fn(&str) -> Command;

/// The program of that name on this system.
pub(crate) fn system_tool(name: &str) -> Command {
    Command::new(name)
}

/// Configuration for a kaizen run
pub struct KaizenConfig {
    pub path: PathBuf,
    pub dry_run: bool,
    pub commit: bool,
    pub create_issues: bool,
    pub push: bool,
    pub auto_agent: bool,
    pub max_agents: usize,
    pub format: KaizenOutputFormat,
    pub output: Option<PathBuf>,
    pub skip_clippy: bool,
    pub skip_fmt: bool,
    pub skip_comply: bool,
    pub skip_github: bool,
    pub skip_defects: bool,
    pub cross_stack: bool,
}

/// Source of a kaizen finding
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingSource {
    Clippy,
    Rustfmt,
    Comply,
    Defects,
    CoverageGap,
    GitHubIssue,
}

/// Severity of a kaizen finding
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingSeverity {
    Low,
    Medium,
    High,
    Critical,
}

/// A single finding from a kaizen scan
#[derive(Debug, Clone, Serialize)]
pub struct KaizenFinding {
    pub source: FindingSource,
    pub severity: FindingSeverity,
    pub category: String,
    pub message: String,
    pub file: Option<String>,
    pub auto_fixable: bool,
    pub agent_fixable: bool,
    pub fix_applied: bool,
    pub agent_prompt: Option<String>,
    /// Tarantula suspiciousness score (0.0-1.0), if coverage data available
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suspiciousness_score: Option<f32>,
    /// Which crate this finding belongs to (set in cross-stack mode)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crate_name: Option<String>,
}

/// A GitHub issue created by kaizen for an unfixed finding
#[derive(Debug, Clone, Serialize)]
pub struct GithubIssueRef {
    pub number: u64,
    pub url: String,
    pub finding_category: String,
}

/// Report from a kaizen run
#[derive(Debug, Clone, Serialize)]
pub struct KaizenReport {
    pub findings: Vec<KaizenFinding>,
    pub auto_fixed_count: usize,
    pub agent_fixed_count: usize,
    pub remaining_count: usize,
    pub issues_created: Vec<GithubIssueRef>,
    pub commit_hash: Option<String>,
    pub pushed: bool,
    /// Crates scanned (populated in cross-stack mode)
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub crates_scanned: Vec<String>,
}

/// Result of applying fix/commit/agent/issues/push phases
struct PhaseResult {
    fixed: Fixed,
    issues_created: Vec<GithubIssueRef>,
    issue_problem: Option<String>,
    pushed: bool,
}

/// What the fix, commit and agent phases did for one crate
#[derive(Default)]
pub(crate) struct Fixed {
    auto: usize,
    agent: usize,
    /// The last commit kaizen made
    commit: Option<String>,
    /// Whether git refused one, so that fixes are left uncommitted
    commit_failed: bool,
}

/// Accumulator for cross-stack phase results
#[derive(Default)]
struct CrossStackAccumulator {
    auto_fixed: usize,
    agent_fixed: usize,
    last_commit: Option<String>,
    issues: Vec<GithubIssueRef>,
    pushed: bool,
    not_pushed: Vec<String>,
}

// ---------------------------------------------------------------------------
// Entry point and orchestration
// ---------------------------------------------------------------------------

/// Main kaizen handler entry point
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub async fn handle_kaizen(config: KaizenConfig) -> Result<()> {
    let path = config.path.canonicalize().unwrap_or(config.path.clone());

    if config.cross_stack {
        handle_kaizen_cross_stack(&path, &config).await
    } else {
        handle_kaizen_single(&path, &config).await
    }
}

/// Single-project kaizen (original behavior)
async fn handle_kaizen_single(path: &Path, config: &KaizenConfig) -> Result<()> {
    eprintln!("Kaizen: scanning {} ...", path.display());

    // Phase 1: Scan for findings
    let mut findings = scan_crate(path, None, config)?;

    // Phase 2: Enrich with tarantula suspiciousness from coverage data
    enrich_with_tarantula(path, &mut findings);

    // Phase 2b: Sort by composite priority (severity * suspiciousness)
    sort_findings(&mut findings);

    let total_found = findings.len();
    eprintln!("Kaizen: found {} issues", total_found);

    // Phase 3-7: Fix, commit, agent, issues, push
    let result = apply_phases(path, &mut findings, config)?;
    let problem = (config.push).then(|| push_problem(&result.fixed, result.pushed));

    // Build report
    let remaining = findings.iter().filter(|f| !f.fix_applied).count();
    let report = KaizenReport {
        findings,
        auto_fixed_count: result.fixed.auto,
        agent_fixed_count: result.fixed.agent,
        remaining_count: remaining,
        issues_created: result.issues_created,
        commit_hash: result.fixed.commit,
        pushed: result.pushed,
        crates_scanned: Vec::new(),
    };

    output_report(&report, config)?;
    let problems = result.issue_problem.into_iter();
    let problems: Vec<_> = problems
        .chain(problem.flatten().map(str::to_string))
        .collect();
    anyhow::ensure!(problems.is_empty(), "{}", problems.join("; "));
    Ok(())
}

/// What `--push` asked for and did not get.
fn push_problem(fixed: &Fixed, pushed: bool) -> Option<&'static str> {
    match fixed.commit {
        Some(_) if !pushed => Some("the fixes are committed, but not pushed"),
        _ if fixed.commit_failed => Some("a commit failed, so not every fix is pushed"),
        None if fixed.auto + fixed.agent > 0 => {
            Some("kaizen made no commit of the fixes, so nothing was pushed")
        }
        _ => None,
    }
}

/// Cross-stack kaizen: discover all batuta stack crates, scan each, fix per-crate
async fn handle_kaizen_cross_stack(path: &Path, config: &KaizenConfig) -> Result<()> {
    eprintln!("Kaizen: cross-stack mode, discovering crates ...");

    let mut crates = discover_workspace_crates(path, None);
    eprintln!(
        "Kaizen: discovered {} crates: {}",
        crates.len(),
        crates
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    );

    // Phase 1: Scan all crates. One that cannot be scanned does not stop the others.
    let mut all_findings = Vec::new();
    let mut not_scanned = Vec::new();
    crates.retain(|ci| {
        eprintln!("\nKaizen: scanning {} ({}) ...", ci.name, ci.path.display());
        match scan_crate(&ci.path, Some(&ci.name), config) {
            Ok(mut crate_findings) => {
                enrich_with_tarantula(&ci.path, &mut crate_findings);
                eprintln!("  {} findings in {}", crate_findings.len(), ci.name);
                all_findings.extend(crate_findings);
                true
            }
            Err(e) => {
                eprintln!("  not scanned: {e:#}");
                not_scanned.push(ci.name.clone());
                false
            }
        }
    });

    sort_findings(&mut all_findings);
    eprintln!(
        "\nKaizen: found {} total issues across stack",
        all_findings.len()
    );

    // Phase 3-7: Apply fixes, commit, agent, per-crate
    let mut accum = CrossStackAccumulator::default();

    for ci in &crates {
        process_crate_phases(ci, config, &mut all_findings, &mut accum)?;
    }

    // GitHub issues (filed from the primary project)
    let mut issue_problem = None;
    if !config.dry_run && config.create_issues {
        let unfixed: Vec<&KaizenFinding> = all_findings.iter().filter(|f| !f.fix_applied).collect();
        if !unfixed.is_empty() {
            eprintln!(
                "Kaizen: filing {} GitHub issues for unfixed findings",
                unfixed.len()
            );
            (accum.issues, issue_problem) = create_github_issues(path, &unfixed, &system_tool);
        }
    }

    // Build report
    let remaining = all_findings.iter().filter(|f| !f.fix_applied).count();
    let report = KaizenReport {
        findings: all_findings,
        auto_fixed_count: accum.auto_fixed,
        agent_fixed_count: accum.agent_fixed,
        remaining_count: remaining,
        issues_created: accum.issues,
        commit_hash: accum.last_commit,
        pushed: accum.pushed,
        crates_scanned: crates.iter().map(|c| c.name.clone()).collect(),
    };

    output_report(&report, config)?;
    let mut failed = Vec::from_iter(issue_problem);
    for (what, crates) in [
        ("not scanned", not_scanned),
        ("not pushed", accum.not_pushed),
    ] {
        if !crates.is_empty() {
            failed.push(format!("{what}: {}", crates.join(", ")));
        }
    }
    if !failed.is_empty() {
        anyhow::bail!("{}", failed.join("; "));
    }
    Ok(())
}

/// Push what kaizen committed in a crate, and note what is not pushed.
fn push_crate(path: &Path, name: &str, fixed: &Fixed, accum: &mut CrossStackAccumulator) {
    let pushed = fixed.commit.is_some()
        && push_changes(path).unwrap_or_else(|e| {
            eprintln!("Kaizen: {name}: {e:#}");
            false
        });
    if pushed {
        accum.pushed = true;
        eprintln!("Kaizen: pushed changes for {name}");
    }
    if let Some(problem) = push_problem(fixed, pushed) {
        accum.not_pushed.push(format!("{name} ({problem})"));
    }
}

/// Process fix/commit/agent/push phases for a single crate in cross-stack mode
fn process_crate_phases(
    ci: &crate::cli::handlers::comply_handlers::cross_crate_handlers::CrateInfo,
    config: &KaizenConfig,
    findings: &mut [KaizenFinding],
    accum: &mut CrossStackAccumulator,
) -> Result<()> {
    let fixed = fix_crate(&ci.path, Some(&ci.name), findings, config, &system_tool)?;
    accum.auto_fixed += fixed.auto;
    accum.agent_fixed += fixed.agent;
    if config.push {
        push_crate(&ci.path, &ci.name, &fixed, accum);
    }
    accum.last_commit = fixed.commit.or(accum.last_commit.take());
    Ok(())
}

/// Phases 3-5: apply the safe fixes, commit them, and delegate the rest to agents
fn fix_crate(
    path: &Path,
    crate_name: Option<&str>,
    findings: &mut [KaizenFinding],
    config: &KaizenConfig,
    tools: Tools,
) -> Result<Fixed> {
    let mut fixed = Fixed::default();
    if config.dry_run {
        return Ok(fixed);
    }
    let place = crate_name.map_or_else(String::new, |name| format!(" in {name}"));

    if findings.iter().any(|f| is_fixable(f, crate_name)) {
        if let Some(before) = undo_point(path, RUST_FILES) {
            fixed.auto = apply_safe_fixes(path, crate_name, findings, &before, tools)?;
            if fixed.auto > 0 {
                eprintln!("Kaizen: auto-fixed {} issues{place}", fixed.auto);
                if config.commit {
                    let message = format!("kaizen: auto-fix {} issues{place}", fixed.auto);
                    commit_since(&before, &message, &mut fixed);
                }
            }
        }
    }

    if config.auto_agent {
        spawn_agents(path, crate_name, findings, config, tools, &mut fixed)?;
    }
    Ok(fixed)
}

/// Apply phases 3-7 for a single project (non-cross-stack)
fn apply_phases(
    path: &Path,
    findings: &mut Vec<KaizenFinding>,
    config: &KaizenConfig,
) -> Result<PhaseResult> {
    let fixed = fix_crate(path, None, findings, config, &system_tool)?;

    // Phase 6: GitHub issues
    let mut issues_created = Vec::new();
    let mut issue_problem = None;
    if !config.dry_run && config.create_issues {
        let unfixed: Vec<&KaizenFinding> = findings.iter().filter(|f| !f.fix_applied).collect();
        if !unfixed.is_empty() {
            eprintln!(
                "Kaizen: filing {} GitHub issues for unfixed findings",
                unfixed.len()
            );
            (issues_created, issue_problem) = create_github_issues(path, &unfixed, &system_tool);
        }
    }

    // Phase 7: Push, but only what kaizen committed
    let pushed = config.push && fixed.commit.is_some() && push_changes(path)?;

    Ok(PhaseResult {
        fixed,
        issues_created,
        issue_problem,
        pushed,
    })
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// A refused commit left nothing to push, and that passed as if everything was pushed.
    #[test]
    fn a_push_that_did_not_happen_is_a_failure() {
        let fixed = |auto, commit: Option<&str>, commit_failed| Fixed {
            auto,
            agent: 0,
            commit: commit.map(str::to_string),
            commit_failed,
        };
        for (fixed, pushed, expected) in [
            (fixed(0, None, false), false, "none"), // nothing to fix
            (fixed(1, Some("abc"), false), true, "none"),
            (fixed(1, Some("abc"), false), false, "but not pushed"),
            (fixed(1, None, false), false, "made no commit"),
            (fixed(1, None, true), false, "a commit failed"),
            (fixed(2, Some("abc"), true), true, "a commit failed"),
        ] {
            let problem = push_problem(&fixed, pushed).unwrap_or("none");
            assert!(problem.contains(expected), "{problem}");
        }

        let mut accum = CrossStackAccumulator::default();
        let nowhere = Path::new("/nonexistent");
        push_crate(nowhere, "a", &fixed(1, None, true), &mut accum);
        push_crate(nowhere, "b", &fixed(1, Some("abc"), false), &mut accum);
        push_crate(nowhere, "c", &fixed(0, None, false), &mut accum);
        assert!(!accum.pushed);
        let names: Vec<_> = accum.not_pushed.iter().map(|text| &text[..1]).collect();
        assert_eq!(names, ["a", "b"]);
    }

    #[test]
    fn test_finding_crate_name_serialization() {
        let finding = KaizenFinding {
            source: FindingSource::Clippy,
            severity: FindingSeverity::Medium,
            category: "test".to_string(),
            message: "test".to_string(),
            file: None,
            auto_fixable: false,
            agent_fixable: false,
            fix_applied: false,
            agent_prompt: None,
            suspiciousness_score: None,
            crate_name: Some("pmat".to_string()),
        };
        let json = serde_json::to_string(&finding).unwrap();
        assert!(json.contains("\"crate_name\":\"pmat\""));

        // None should be omitted
        let finding_no_crate = KaizenFinding {
            crate_name: None,
            ..finding
        };
        let json2 = serde_json::to_string(&finding_no_crate).unwrap();
        assert!(!json2.contains("crate_name"));
    }
}
