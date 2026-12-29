#![cfg_attr(coverage_nightly, coverage(off))]
//! GitHub milestone, triage linkage & agent rule-file hygiene checks (`CB-2139..CB-2145`).
//!
//! Tracking issue: `paiml/paiml-mcp-agent-toolkit#2350`.
//!
//! - `CB-2139`: Milestone Naming Convention (`<prefix> — <Two Words>`)
//! - `CB-2140`: Non-Empty Milestone Description
//! - `CB-2141`: Zero Overdue or Empty Open Milestones
//! - `CB-2142`: Granular Binary-Cut Milestone Sizing
//! - `CB-2143`: 100% Open Issue & Open PR Milestone Linkage
//! - `CB-2144`: Canonical Triage Labels, Parent & Backlog Caps
//! - `CB-2145`: Agent Rule-File Parity & No-Bash-Hooks Policy

use super::types::{skip_check, CheckStatus, ComplianceCheck, Severity};
use regex::Regex;
use std::fs;
use std::path::Path;
use std::process::Command;

const CB2139_NAME: &str = "CB-2139: Milestone Naming Convention";
const CB2140_NAME: &str = "CB-2140: Non-Empty Milestone Description";
const CB2141_NAME: &str = "CB-2141: Zero Overdue or Empty Open Milestones";
const CB2142_NAME: &str = "CB-2142: Granular Binary-Cut Milestone Sizing";
const CB2143_NAME: &str = "CB-2143: 100% Open Issue & Open PR Milestone Linkage";
const CB2144_NAME: &str = "CB-2144: Canonical Triage Labels, Parent & Backlog Caps";
const CB2145_NAME: &str = "CB-2145: Agent Rule-File Parity & No-Bash-Hooks Policy";

const DEFAULT_TITLE_REGEX: &str = r"^(v[0-9]+\.[0-9]+\.[0-9]+|v-[a-z0-9-]+-[0-9]+\.[0-9]+\.[0-9]+|lane-[a-z0-9-]+) — [A-Za-z0-9-]+ [A-Za-z0-9-]+$";

#[derive(Debug, Clone)]
pub(crate) struct GitHubTriageConfig {
    pub enabled: bool,
    pub strict_github: bool,
    pub milestone_title_regex: String,
    pub min_milestone_description_chars: usize,
    pub forbid_overdue_milestones: bool,
    pub forbid_empty_milestones: bool,
    pub max_items_per_cut: usize,
    pub hard_max_items_per_cut: usize,
    pub require_issue_milestone: bool,
    pub require_pr_milestone: bool,
    pub max_open_issues: usize,
    pub max_open_prs: usize,
    pub required_label_prefixes: Vec<String>,
    pub forbidden_legacy_labels: Vec<String>,
    pub require_agents_md_parity: bool,
    pub forbid_bash_triage_hooks: bool,
}

impl Default for GitHubTriageConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            strict_github: false,
            milestone_title_regex: DEFAULT_TITLE_REGEX.to_string(),
            min_milestone_description_chars: 20,
            forbid_overdue_milestones: true,
            forbid_empty_milestones: true,
            max_items_per_cut: 25,
            hard_max_items_per_cut: 50,
            require_issue_milestone: true,
            require_pr_milestone: true,
            max_open_issues: 150,
            max_open_prs: 25,
            required_label_prefixes: vec!["priority:".into(), "type:".into(), "lane:".into()],
            forbidden_legacy_labels: vec![
                "bug".into(),
                "kind:defect".into(),
                "kind:enhancement".into(),
            ],
            require_agents_md_parity: true,
            forbid_bash_triage_hooks: true,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct MilestoneEntry {
    pub number: u64,
    pub title: String,
    pub description: String,
    pub due_on: Option<String>,
    pub open_issues: usize,
}

#[derive(Debug, Clone)]
pub(crate) struct IssueEntry {
    pub number: u64,
    pub is_pr: bool,
    pub milestone_number: Option<u64>,
    pub labels: Vec<String>,
    pub has_parent_or_epic: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct GitHubTriageSnapshot {
    pub milestones: Vec<MilestoneEntry>,
    pub items: Vec<IssueEntry>,
    pub now_rfc3339: String,
}

fn read_toml_str(table: &toml::Table, key: &str, default: &str) -> String {
    table
        .get(key)
        .and_then(toml::Value::as_str)
        .map_or_else(|| default.to_string(), str::to_string)
}

fn read_toml_bool(table: &toml::Table, key: &str, default: bool) -> bool {
    table
        .get(key)
        .and_then(toml::Value::as_bool)
        .unwrap_or(default)
}

fn read_toml_usize(table: &toml::Table, key: &str, default: usize) -> Result<usize, String> {
    let Some(val) = table.get(key) else {
        return Ok(default);
    };
    let Some(n) = val.as_integer() else {
        return Err(format!(
            "[github_triage].{key} must be a non-negative integer"
        ));
    };
    if n < 0 {
        return Err(format!("[github_triage].{key} cannot be negative ({n})"));
    }
    Ok(n as usize)
}

fn read_toml_str_list(table: &toml::Table, key: &str, default: Vec<String>) -> Vec<String> {
    let Some(arr) = table.get(key).and_then(toml::Value::as_array) else {
        return default;
    };
    arr.iter()
        .filter_map(toml::Value::as_str)
        .map(str::to_string)
        .collect()
}

pub(crate) fn load_config(project_path: &Path) -> Result<GitHubTriageConfig, String> {
    let mut cfg = GitHubTriageConfig::default();
    let path = project_path.join(".pmat-gates.toml");
    let Ok(raw) = fs::read_to_string(&path) else {
        return Ok(cfg);
    };
    let parsed: toml::Value =
        toml::from_str(&raw).map_err(|e| format!("Invalid .pmat-gates.toml: {e}"))?;
    let Some(tbl) = parsed.get("github_triage").and_then(toml::Value::as_table) else {
        return Ok(cfg);
    };
    cfg.enabled = read_toml_bool(tbl, "enabled", false);
    cfg.strict_github = read_toml_bool(tbl, "strict_github", false)
        || std::env::var("PMAT_STRICT_GITHUB").as_deref() == Ok("1");
    cfg.milestone_title_regex = read_toml_str(tbl, "milestone_title_regex", DEFAULT_TITLE_REGEX);
    Regex::new(&cfg.milestone_title_regex)
        .map_err(|e| format!("Invalid [github_triage].milestone_title_regex: {e}"))?;
    cfg.min_milestone_description_chars =
        read_toml_usize(tbl, "min_milestone_description_chars", 20)?;
    cfg.forbid_overdue_milestones = read_toml_bool(tbl, "forbid_overdue_milestones", true);
    cfg.forbid_empty_milestones = read_toml_bool(tbl, "forbid_empty_milestones", true);
    cfg.max_items_per_cut = read_toml_usize(tbl, "max_items_per_cut", 25)?;
    cfg.hard_max_items_per_cut = read_toml_usize(tbl, "hard_max_items_per_cut", 50)?;
    cfg.require_issue_milestone = read_toml_bool(tbl, "require_issue_milestone", true);
    cfg.require_pr_milestone = read_toml_bool(tbl, "require_pr_milestone", true);
    cfg.max_open_issues = read_toml_usize(tbl, "max_open_issues", 150)?;
    cfg.max_open_prs = read_toml_usize(tbl, "max_open_prs", 25)?;
    cfg.required_label_prefixes =
        read_toml_str_list(tbl, "required_label_prefixes", cfg.required_label_prefixes);
    cfg.forbidden_legacy_labels =
        read_toml_str_list(tbl, "forbidden_legacy_labels", cfg.forbidden_legacy_labels);
    cfg.require_agents_md_parity = read_toml_bool(tbl, "require_agents_md_parity", true);
    cfg.forbid_bash_triage_hooks = read_toml_bool(tbl, "forbid_bash_triage_hooks", true);
    Ok(cfg)
}

fn pass_check(name: &str, msg: String) -> ComplianceCheck {
    ComplianceCheck {
        name: name.into(),
        status: CheckStatus::Pass,
        message: msg,
        severity: Severity::Info,
    }
}

fn fail_check(name: &str, msg: String) -> ComplianceCheck {
    ComplianceCheck {
        name: name.into(),
        status: CheckStatus::Fail,
        message: msg,
        severity: Severity::Error,
    }
}

fn not_measured_check(name: &str, reason: &str, strict: bool) -> ComplianceCheck {
    if strict {
        return fail_check(name, format!("NOT_MEASURED (--strict-github): {reason}"));
    }
    ComplianceCheck {
        name: name.into(),
        status: CheckStatus::Skip,
        message: format!("NOT_MEASURED: {reason}"),
        severity: Severity::Info,
    }
}

/// Evaluate CB-2139 on a snapshot.
pub(crate) fn eval_cb2139(
    snap: &GitHubTriageSnapshot,
    cfg: &GitHubTriageConfig,
) -> ComplianceCheck {
    let Ok(re) = Regex::new(&cfg.milestone_title_regex) else {
        return fail_check(CB2139_NAME, "Invalid milestone_title_regex".into());
    };
    let bad: Vec<String> = snap
        .milestones
        .iter()
        .filter(|m| !re.is_match(&m.title))
        .map(|m| format!("#{} `{}`", m.number, m.title))
        .collect();
    if bad.is_empty() {
        return pass_check(
            CB2139_NAME,
            format!(
                "All {} open milestones match naming convention",
                snap.milestones.len()
            ),
        );
    }
    fail_check(
        CB2139_NAME,
        format!("Milestone naming violation(s): {}", bad.join(", ")),
    )
}

/// Evaluate CB-2140 on a snapshot.
pub(crate) fn eval_cb2140(
    snap: &GitHubTriageSnapshot,
    cfg: &GitHubTriageConfig,
) -> ComplianceCheck {
    let min_len = cfg.min_milestone_description_chars;
    let bad: Vec<String> = snap
        .milestones
        .iter()
        .filter(|m| m.description.trim().len() < min_len)
        .map(|m| {
            format!(
                "#{} `{}` ({} chars < {min_len})",
                m.number,
                m.title,
                m.description.trim().len()
            )
        })
        .collect();
    if bad.is_empty() {
        return pass_check(
            CB2140_NAME,
            "All open milestones have non-empty descriptions".into(),
        );
    }
    fail_check(
        CB2140_NAME,
        format!("Milestone description too short: {}", bad.join(", ")),
    )
}

fn is_milestone_overdue(due: &str, now_rfc3339: &str) -> bool {
    match (
        due.parse::<jiff::Timestamp>(),
        now_rfc3339.parse::<jiff::Timestamp>(),
    ) {
        (Ok(due_ts), Ok(now_ts)) => due_ts <= now_ts,
        _ => due <= now_rfc3339,
    }
}

/// Evaluate CB-2141 on a snapshot.
pub(crate) fn eval_cb2141(
    snap: &GitHubTriageSnapshot,
    cfg: &GitHubTriageConfig,
) -> ComplianceCheck {
    let mut bad = Vec::new();
    for m in &snap.milestones {
        if cfg.forbid_overdue_milestones {
            if let Some(due) = &m.due_on {
                if is_milestone_overdue(due, &snap.now_rfc3339) {
                    bad.push(format!("#{} `{}` overdue ({due})", m.number, m.title));
                }
            }
        }
        if cfg.forbid_empty_milestones && m.open_issues == 0 {
            bad.push(format!(
                "#{} `{}` is empty (0 open items)",
                m.number, m.title
            ));
        }
    }
    if bad.is_empty() {
        return pass_check(CB2141_NAME, "Zero overdue or empty open milestones".into());
    }
    fail_check(CB2141_NAME, bad.join("; "))
}

/// Evaluate CB-2142 on a snapshot.
pub(crate) fn eval_cb2142(
    snap: &GitHubTriageSnapshot,
    cfg: &GitHubTriageConfig,
) -> ComplianceCheck {
    let hard: Vec<String> = snap
        .milestones
        .iter()
        .filter(|m| m.open_issues > cfg.hard_max_items_per_cut)
        .map(|m| {
            format!(
                "#{} `{}` ({} > {})",
                m.number, m.title, m.open_issues, cfg.hard_max_items_per_cut
            )
        })
        .collect();
    if !hard.is_empty() {
        return fail_check(
            CB2142_NAME,
            format!("Oversized cut milestone(s): {}", hard.join(", ")),
        );
    }
    let soft: Vec<String> = snap
        .milestones
        .iter()
        .filter(|m| m.open_issues > cfg.max_items_per_cut)
        .map(|m| {
            format!(
                "#{} `{}` ({} > {})",
                m.number, m.title, m.open_issues, cfg.max_items_per_cut
            )
        })
        .collect();
    if !soft.is_empty() {
        return ComplianceCheck {
            name: CB2142_NAME.into(),
            status: CheckStatus::Warn,
            message: format!("Cut milestone(s) above target size: {}", soft.join(", ")),
            severity: Severity::Warning,
        };
    }
    pass_check(
        CB2142_NAME,
        "All open milestones within granular cut size".into(),
    )
}

/// Evaluate CB-2143 on a snapshot.
pub(crate) fn eval_cb2143(
    snap: &GitHubTriageSnapshot,
    cfg: &GitHubTriageConfig,
) -> ComplianceCheck {
    let mut bad = Vec::new();
    for item in &snap.items {
        let missing = item.milestone_number.is_none();
        if missing && !item.is_pr && cfg.require_issue_milestone {
            bad.push(format!("issue #{}", item.number));
        } else if missing && item.is_pr && cfg.require_pr_milestone {
            bad.push(format!("PR #{}", item.number));
        }
    }
    if bad.is_empty() {
        return pass_check(
            CB2143_NAME,
            "100% of open issues and PRs have milestones".into(),
        );
    }
    fail_check(
        CB2143_NAME,
        format!(
            "Missing milestone on {} item(s): {}",
            bad.len(),
            bad.join(", ")
        ),
    )
}

fn check_issue_labels(item: &IssueEntry, cfg: &GitHubTriageConfig) -> Vec<String> {
    let mut errs = Vec::new();
    for legacy in &cfg.forbidden_legacy_labels {
        if item.labels.iter().any(|l| l == legacy) {
            errs.push(format!("#{} has legacy label `{legacy}`", item.number));
        }
    }
    for prefix in &cfg.required_label_prefixes {
        if !item.labels.iter().any(|l| l.starts_with(prefix)) {
            errs.push(format!("#{} missing `{prefix}*` label", item.number));
        }
    }
    if !item.has_parent_or_epic {
        errs.push(format!("#{} missing epic or parent linkage", item.number));
    }
    errs
}

/// Evaluate CB-2144 on a snapshot.
pub(crate) fn eval_cb2144(
    snap: &GitHubTriageSnapshot,
    cfg: &GitHubTriageConfig,
) -> ComplianceCheck {
    let mut errs = Vec::new();
    let issue_count = snap.items.iter().filter(|i| !i.is_pr).count();
    let pr_count = snap.items.iter().filter(|i| i.is_pr).count();
    if issue_count > cfg.max_open_issues {
        errs.push(format!(
            "open issues {issue_count} > {}",
            cfg.max_open_issues
        ));
    }
    if pr_count > cfg.max_open_prs {
        errs.push(format!("open PRs {pr_count} > {}", cfg.max_open_prs));
    }
    for item in snap.items.iter().filter(|i| !i.is_pr) {
        errs.extend(check_issue_labels(item, cfg));
    }
    if errs.is_empty() {
        return pass_check(
            CB2144_NAME,
            "Canonical triage labels and backlog caps satisfied".into(),
        );
    }
    fail_check(CB2144_NAME, errs.join("; "))
}

fn hook_enforces_bash_triage(path: &Path) -> bool {
    let Ok(raw) = fs::read_to_string(path) else {
        return false;
    };
    let is_shell = raw.starts_with("#!/bin/sh")
        || raw.starts_with("#!/bin/bash")
        || raw.starts_with("#!/usr/bin/env bash");
    is_shell
        && (raw.contains("milestone")
            || raw.contains("gh issue")
            || raw.contains("triage-discipline"))
}

fn scan_bash_triage_hooks(project_path: &Path) -> Vec<String> {
    let mut hits = Vec::new();
    let hooks_dir = crate::services::hook_files::repository_hooks_dir(project_path);
    let tracked = project_path.join(".githooks");
    for dir in hooks_dir.into_iter().chain([tracked]) {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() && hook_enforces_bash_triage(&p) {
                hits.push(p.display().to_string());
            }
        }
    }
    hits
}

/// CB-2145: Agent Rule-File Parity & No-Bash-Hooks Policy (always offline-safe).
pub(crate) fn check_agent_rule_parity_and_hooks(project_path: &Path) -> ComplianceCheck {
    let cfg = match load_config(project_path) {
        Ok(c) => c,
        Err(e) => return fail_check(CB2145_NAME, e),
    };
    let mut errs = Vec::new();
    let claude_md = project_path.join("CLAUDE.md");
    let agents_md = project_path.join("AGENTS.md");
    if cfg.require_agents_md_parity && claude_md.exists() && !agents_md.exists() {
        errs.push("CLAUDE.md present without AGENTS.md parity file/symlink".to_string());
    }
    if cfg.forbid_bash_triage_hooks {
        for hook in scan_bash_triage_hooks(project_path) {
            errs.push(format!("bash triage hook forbidden: {hook}"));
        }
    }
    if errs.is_empty() {
        return pass_check(
            CB2145_NAME,
            "Agent rule-file parity & no-bash-triage-hooks satisfied".into(),
        );
    }
    fail_check(CB2145_NAME, errs.join("; "))
}

fn fetch_live_snapshot(project_path: &Path) -> Result<GitHubTriageSnapshot, String> {
    let ms_out = Command::new("gh")
        .args([
            "api",
            "repos/{owner}/{repo}/milestones?state=open&per_page=100",
        ])
        .current_dir(project_path)
        .output()
        .map_err(|e| format!("gh unavailable: {e}"))?;
    if !ms_out.status.success() {
        return Err("gh api milestones failed (offline or unauthenticated)".into());
    }
    let items_out = Command::new("gh")
        .args(["api", "repos/{owner}/{repo}/issues?state=open&per_page=100"])
        .current_dir(project_path)
        .output()
        .map_err(|e| format!("gh unavailable: {e}"))?;
    if !items_out.status.success() {
        return Err("gh api issues failed (offline or unauthenticated)".into());
    }
    parse_github_json(&ms_out.stdout, &items_out.stdout)
}

fn parse_github_json(ms_bytes: &[u8], items_bytes: &[u8]) -> Result<GitHubTriageSnapshot, String> {
    let ms_val: Vec<serde_json::Value> =
        serde_json::from_slice(ms_bytes).map_err(|e| format!("milestones JSON: {e}"))?;
    let items_val: Vec<serde_json::Value> =
        serde_json::from_slice(items_bytes).map_err(|e| format!("issues JSON: {e}"))?;
    let milestones = ms_val.iter().map(parse_milestone_json).collect();
    let items = items_val.iter().map(parse_issue_json).collect();
    let now_rfc3339 = jiff::Timestamp::now().to_string();
    Ok(GitHubTriageSnapshot {
        milestones,
        items,
        now_rfc3339,
    })
}

fn parse_milestone_json(v: &serde_json::Value) -> MilestoneEntry {
    MilestoneEntry {
        number: v
            .get("number")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0),
        title: v
            .get("title")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .into(),
        description: v
            .get("description")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .into(),
        due_on: v
            .get("due_on")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
        open_issues: v
            .get("open_issues")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0) as usize,
    }
}

fn parse_issue_json(v: &serde_json::Value) -> IssueEntry {
    let labels: Vec<String> = v
        .get("labels")
        .and_then(serde_json::Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|l| l.get("name").and_then(serde_json::Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let has_parent_or_epic = labels.iter().any(|l| l == "epic" || l.starts_with("epic:"));
    IssueEntry {
        number: v
            .get("number")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0),
        is_pr: v.get("pull_request").is_some(),
        milestone_number: v
            .get("milestone")
            .and_then(|m| m.get("number"))
            .and_then(serde_json::Value::as_u64),
        labels,
        has_parent_or_epic,
    }
}

/// Run all CB-2139..CB-2145 checks for a repository.
pub(crate) fn run_all_github_triage_checks(project_path: &Path) -> Vec<ComplianceCheck> {
    let cfg = match load_config(project_path) {
        Ok(c) => c,
        Err(e) => {
            return vec![
                fail_check(CB2139_NAME, e.clone()),
                fail_check(CB2140_NAME, e.clone()),
                fail_check(CB2141_NAME, e.clone()),
                fail_check(CB2142_NAME, e.clone()),
                fail_check(CB2143_NAME, e.clone()),
                fail_check(CB2144_NAME, e.clone()),
                fail_check(CB2145_NAME, e),
            ];
        }
    };
    let local = check_agent_rule_parity_and_hooks(project_path);
    let api_names = [
        CB2139_NAME,
        CB2140_NAME,
        CB2141_NAME,
        CB2142_NAME,
        CB2143_NAME,
        CB2144_NAME,
    ];
    if !cfg.enabled {
        let mut out: Vec<ComplianceCheck> = api_names
            .iter()
            .map(|n| {
                skip_check(
                    n,
                    "NOT_MEASURED: [github_triage] enabled = true not set in .pmat-gates.toml",
                )
            })
            .collect();
        out.push(local);
        return out;
    }
    match fetch_live_snapshot(project_path) {
        Ok(snap) => vec![
            eval_cb2139(&snap, &cfg),
            eval_cb2140(&snap, &cfg),
            eval_cb2141(&snap, &cfg),
            eval_cb2142(&snap, &cfg),
            eval_cb2143(&snap, &cfg),
            eval_cb2144(&snap, &cfg),
            local,
        ],
        Err(reason) => {
            let mut out: Vec<ComplianceCheck> = api_names
                .iter()
                .map(|n| not_measured_check(n, &reason, cfg.strict_github))
                .collect();
            out.push(local);
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn sample_cfg() -> GitHubTriageConfig {
        GitHubTriageConfig {
            enabled: true,
            ..GitHubTriageConfig::default()
        }
    }

    #[test]
    fn cb2139_to_cb2144_falsify_every_failure_mode() {
        let cfg = sample_cfg();
        let bad = GitHubTriageSnapshot {
            milestones: vec![
                MilestoneEntry {
                    number: 1,
                    title: "backlog".into(),
                    description: "short".into(),
                    due_on: Some("2025-01-01T00:00:00Z".into()),
                    open_issues: 60,
                },
                MilestoneEntry {
                    number: 2,
                    title: "v3.49.0 — Comply Gates".into(),
                    description: "Valid description exceeding twenty chars.".into(),
                    due_on: Some("2027-01-01T00:00:00Z".into()),
                    open_issues: 0,
                },
            ],
            items: vec![
                IssueEntry {
                    number: 10,
                    is_pr: false,
                    milestone_number: None,
                    labels: vec!["bug".into()],
                    has_parent_or_epic: false,
                },
                IssueEntry {
                    number: 11,
                    is_pr: true,
                    milestone_number: None,
                    labels: vec![],
                    has_parent_or_epic: false,
                },
            ],
            now_rfc3339: "2026-12-17T12:00:00Z".into(),
        };
        assert_eq!(eval_cb2139(&bad, &cfg).status, CheckStatus::Fail);
        assert_eq!(eval_cb2140(&bad, &cfg).status, CheckStatus::Fail);
        assert_eq!(eval_cb2141(&bad, &cfg).status, CheckStatus::Fail);
        assert_eq!(eval_cb2142(&bad, &cfg).status, CheckStatus::Fail);
        assert_eq!(eval_cb2143(&bad, &cfg).status, CheckStatus::Fail);
        assert_eq!(eval_cb2144(&bad, &cfg).status, CheckStatus::Fail);
    }

    #[test]
    fn cb2139_to_cb2144_pass_on_clean_snapshot() {
        let cfg = sample_cfg();
        let clean = GitHubTriageSnapshot {
            milestones: vec![MilestoneEntry {
                number: 11,
                title: "v3.49.0 — Comply Gates".into(),
                description: "Concrete release scope and binary-cut exit criteria.".into(),
                due_on: Some("2027-01-01T00:00:00Z".into()),
                open_issues: 5,
            }],
            items: vec![IssueEntry {
                number: 42,
                is_pr: false,
                milestone_number: Some(11),
                labels: vec![
                    "priority:p1".into(),
                    "type:feat".into(),
                    "lane:comply".into(),
                    "epic:1".into(),
                ],
                has_parent_or_epic: true,
            }],
            now_rfc3339: "2026-12-17T12:00:00Z".into(),
        };
        assert_eq!(eval_cb2139(&clean, &cfg).status, CheckStatus::Pass);
        assert_eq!(eval_cb2140(&clean, &cfg).status, CheckStatus::Pass);
        assert_eq!(eval_cb2141(&clean, &cfg).status, CheckStatus::Pass);
        assert_eq!(eval_cb2142(&clean, &cfg).status, CheckStatus::Pass);
        assert_eq!(eval_cb2143(&clean, &cfg).status, CheckStatus::Pass);
        assert_eq!(eval_cb2144(&clean, &cfg).status, CheckStatus::Pass);
    }

    #[test]
    fn cb2145_catches_missing_agents_md_and_bash_triage_hooks() {
        let dir = TempDir::new().expect("tempdir");
        fs::write(dir.path().join("CLAUDE.md"), "# Rules\n").expect("write claude");
        let missing = check_agent_rule_parity_and_hooks(dir.path());
        assert_eq!(missing.status, CheckStatus::Fail, "{}", missing.message);

        fs::write(dir.path().join("AGENTS.md"), "# Rules\n").expect("write agents");
        let pass = check_agent_rule_parity_and_hooks(dir.path());
        assert_eq!(pass.status, CheckStatus::Pass, "{}", pass.message);

        fs::create_dir_all(dir.path().join(".githooks")).expect("mkdir githooks");
        fs::write(
            dir.path().join(".githooks/pre-push.sh"),
            "#!/usr/bin/env bash\ngh issue list --milestone none\n",
        )
        .expect("write hook");
        let hook_fail = check_agent_rule_parity_and_hooks(dir.path());
        assert_eq!(hook_fail.status, CheckStatus::Fail, "{}", hook_fail.message);
    }

    #[test]
    fn cb2141_compares_due_on_by_parsed_timestamp_not_raw_text() {
        let cfg = sample_cfg();
        let make_snap = |due: &str, now: &str| GitHubTriageSnapshot {
            milestones: vec![MilestoneEntry {
                number: 12,
                title: "v3.77.0 — Jiff Migration".into(),
                description: "Concrete release scope and binary-cut exit criteria.".into(),
                due_on: Some(due.into()),
                open_issues: 3,
            }],
            items: vec![],
            now_rfc3339: now.into(),
        };

        // Future by 0.5s: `.` (46) < `Z` (90), so raw string compare falsely marked this overdue.
        assert_eq!(
            eval_cb2141(
                &make_snap("2026-12-29T00:00:00.5Z", "2026-12-29T00:00:00Z"),
                &cfg
            )
            .status,
            CheckStatus::Pass
        );
        // Past by 0.5s: `Z` (90) > `.` (46), so raw string compare missed this overdue milestone.
        assert_eq!(
            eval_cb2141(
                &make_snap("2026-12-29T00:00:00Z", "2026-12-29T00:00:00.5Z"),
                &cfg
            )
            .status,
            CheckStatus::Fail
        );
        // Exact equality with mixed `+00:00` vs `Z` is overdue (`<=`).
        assert_eq!(
            eval_cb2141(
                &make_snap("2026-12-29T00:00:00+00:00", "2026-12-29T00:00:00Z"),
                &cfg
            )
            .status,
            CheckStatus::Fail
        );
        // Non-UTC offset: 01:00+02:00 is 23:00Z the previous day -> overdue.
        assert_eq!(
            eval_cb2141(
                &make_snap("2026-12-29T01:00:00+02:00", "2026-12-29T00:00:00Z"),
                &cfg
            )
            .status,
            CheckStatus::Fail
        );
    }

    #[test]
    fn self_check_pmat_passes_cb2145_and_skips_unconfigured_api_checks() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR"));
        let checks = run_all_github_triage_checks(repo);
        assert_eq!(checks.len(), 7);
        for c in &checks[..6] {
            assert_eq!(c.status, CheckStatus::Skip, "{}: {}", c.name, c.message);
        }
        assert_eq!(checks[6].status, CheckStatus::Pass, "{}", checks[6].message);
    }
}
