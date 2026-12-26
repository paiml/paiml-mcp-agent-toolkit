#![cfg_attr(coverage_nightly, coverage(off))]
//! CB-1226: Per-Rule Suppression-Rate Actionability Report (LAB, #2594)
//!
//! For each rule that `.pmat.yaml` suppresses since 90 days or more: how many of its findings are
//! suppressed (fable52 Guardrail #8). A rule whose age or findings pmat cannot measure is named.
//!
//! Explicitly reports `suppression_rate` (NEVER labeled "FP rate", per #657).
//! Flags any mature rule (`age_days >= 90`) whose `suppression_rate > 0.10` as a
//! demotion / calibration candidate (Sadowski'15 Tricorder, Kang'22).

use crate::cli::handlers::comply_handlers::check_handlers::check_best_practices::check_of_rule;
use crate::cli::handlers::comply_handlers::check_handlers::types::{
    CheckStatus, ComplianceCheck, Severity,
};
use crate::models::comply_config::{ComplyConfig, FindingCounts};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

/// Minimum rule maturity in days before CB-1226 evaluates its suppression rate.
pub const MIN_RULE_AGE_DAYS: u64 = 90;
/// Maximum acceptable suppression rate before flagging a rule as a demotion candidate.
pub const MAX_SUPPRESSION_RATE: f64 = 0.10;

/// Per-rule actionability telemetry row.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuleActionabilityRow {
    pub rule_id: String,
    pub suppression_count: usize,
    pub observed_findings: usize,
    pub suppression_rate: f64,
    pub rule_age_days: u64,
    pub demotion_candidate: bool,
}

/// Complete CB-1226 actionability report.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuleActionabilityReport {
    pub mature_rules_evaluated: usize,
    pub demotion_candidates: Vec<RuleActionabilityRow>,
    pub rows: Vec<RuleActionabilityRow>,
    /// Rules without a row, and why (GH-2723)
    #[serde(default)]
    pub not_measured: BTreeMap<String, String>,
}

/// Compute `suppression_rate` per rule from observed findings, configured suppressions,
/// and per-rule age in days (only rules with `age_days >= MIN_RULE_AGE_DAYS` are evaluated).
#[must_use]
pub fn compute_rule_actionability(
    suppressions: &BTreeMap<String, usize>,
    observed_findings: &BTreeMap<String, usize>,
    rule_ages_days: &BTreeMap<String, u64>,
) -> RuleActionabilityReport {
    let mut all_rules: Vec<String> = suppressions
        .keys()
        .chain(observed_findings.keys())
        .cloned()
        .collect();
    all_rules.sort();
    all_rules.dedup();

    let mut rows = Vec::new();
    let mut demotion_candidates = Vec::new();
    let mut mature_rules_evaluated = 0usize;

    for rule_id in all_rules {
        let age_days = rule_ages_days.get(&rule_id).copied().unwrap_or(0);
        if age_days < MIN_RULE_AGE_DAYS {
            continue;
        }
        mature_rules_evaluated += 1;
        let sup = suppressions.get(&rule_id).copied().unwrap_or(0);
        let obs = observed_findings.get(&rule_id).copied().unwrap_or(0);
        let denom = sup + obs;
        let rate = if denom == 0 {
            0.0
        } else {
            ((sup as f64 / denom as f64) * 10000.0).round() / 10000.0
        };
        let is_candidate = denom > 0 && rate > MAX_SUPPRESSION_RATE;
        let row = RuleActionabilityRow {
            rule_id,
            suppression_count: sup,
            observed_findings: obs,
            suppression_rate: rate,
            rule_age_days: age_days,
            demotion_candidate: is_candidate,
        };
        if is_candidate {
            demotion_candidates.push(row.clone());
        }
        rows.push(row);
    }

    RuleActionabilityReport {
        mature_rules_evaluated,
        demotion_candidates,
        rows,
        not_measured: BTreeMap::new(),
    }
}

/// The CB-1226 report for the suppressions in `.pmat.yaml`.
///
/// GH-2723: every rule counted as one finding, whatever it had found. The checks of the rules
/// count now, and only for the rules that are old enough.
#[must_use]
pub fn build_repo_actionability_report(
    project_path: &Path,
    comply_config: &ComplyConfig,
) -> RuleActionabilityReport {
    let suppressed = comply_config.suppressions.iter().flat_map(|s| &s.rules);
    let rules: BTreeSet<String> = suppressed.map(|rule| rule.to_uppercase()).collect();
    let (mut ages, mut not_measured) = (BTreeMap::new(), BTreeMap::new());
    for rule in rules {
        match suppression_age_days(project_path, &rule) {
            Ok(days) => drop(ages.insert(rule, days)),
            Err(reason) => drop(not_measured.insert(rule, reason)),
        }
    }
    let mature: Vec<&String> = (ages.iter())
        .filter(|(_, days)| **days >= MIN_RULE_AGE_DAYS)
        .map(|(rule, _)| rule)
        .collect();
    let counts = count_findings(project_path, comply_config, &mature);
    let counts = counts.lock().unwrap_or_else(|e| e.into_inner());
    let (mut hidden, mut shown) = (BTreeMap::new(), BTreeMap::new());
    for rule in mature {
        if let Some((suppressed, all)) = counts.get(rule) {
            hidden.insert(rule.clone(), *suppressed);
            shown.insert(rule.clone(), all - suppressed);
        } else {
            let reason = "its check did not run here, or does not count its findings";
            not_measured.insert(rule.clone(), reason.to_string());
        }
    }
    RuleActionabilityReport {
        not_measured,
        ..compute_rule_actionability(&hidden, &shown, &ages)
    }
}

/// Runs the check of each rule once and returns what it counted.
fn count_findings(root: &Path, config: &ComplyConfig, rules: &[&String]) -> FindingCounts {
    let checks: BTreeMap<_, _> = rules
        .iter()
        .filter_map(|rule| check_of_rule(rule))
        .collect();
    let counts = FindingCounts::default();
    let counting = ComplyConfig {
        finding_counts: Some(counts.clone()),
        ..config.clone()
    };
    for check in checks.into_values() {
        check(root, Some(&counting));
    }
    counts
}

/// Days from the first commit that names the rule in `.pmat.yaml` to HEAD.
///
/// GH-2723: this was the age of the newest such commit, because git applies `-n 1` before
/// `--reverse`, and 0 when git failed.
fn suppression_age_days(project_path: &Path, rule: &str) -> Result<u64, String> {
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .args(args)
            .current_dir(project_path)
            .output();
        let out = out.map_err(|e| format!("git: {e}"))?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    if git(&["rev-parse", "--is-shallow-repository"])? == "true" {
        return Err("the clone is shallow, so the age of the suppression is unknown".to_string());
    }
    let names_rule = format!("-S{rule}");
    let files = [".pmat.yaml", ".pmat.yml"];
    let log = git(&[
        "log",
        "--format=%ct",
        "-i",
        &names_rule,
        "HEAD",
        "--",
        files[0],
        files[1],
    ])?;
    let head = git(&["log", "-1", "--format=%ct", "HEAD"])?;
    let time = |text: &str| text.parse::<u64>().ok();
    let head = time(&head).ok_or("git gave no date for HEAD")?;
    let first = log.lines().filter_map(time).min().unwrap_or(head);
    Ok(head.saturating_sub(first) / 86_400)
}

/// CB-1226 compliance check (LAB): reports mature rules (`>= 90d`) with `suppression_rate > 10%`.
#[must_use]
pub(crate) fn check_cb1226_rule_actionability(
    project_path: &Path,
    comply_config: &ComplyConfig,
) -> ComplianceCheck {
    let report = build_repo_actionability_report(project_path, comply_config);
    let unknown: String = (report.not_measured.iter())
        .map(|(rule, why)| format!("; not measured: {rule} ({why})"))
        .collect();
    if report.demotion_candidates.is_empty() {
        return ComplianceCheck {
            name: "CB-1226: Rule Suppression-Rate Actionability (LAB)".to_string(),
            status: if report.rows.is_empty() && !unknown.is_empty() {
                CheckStatus::Skip
            } else {
                CheckStatus::Pass
            },
            message: format!(
                "Evaluated {} mature rules (>= {}d); 0 rules exceed {:.0}% suppression_rate{unknown}",
                report.mature_rules_evaluated,
                MIN_RULE_AGE_DAYS,
                MAX_SUPPRESSION_RATE * 100.0
            ),
            severity: Severity::Info,
        };
    }
    let summary: Vec<String> = report
        .demotion_candidates
        .iter()
        .map(|r| {
            format!(
                "{} (suppression_rate={:.1}%, sup={}, obs={}, age={}d)",
                r.rule_id,
                r.suppression_rate * 100.0,
                r.suppression_count,
                r.observed_findings,
                r.rule_age_days
            )
        })
        .collect();
    ComplianceCheck {
        name: "CB-1226: Rule Suppression-Rate Actionability (LAB)".to_string(),
        status: CheckStatus::Warn,
        message: format!(
            "[Advisory] {} mature rule(s) exceed {:.0}% suppression_rate (demotion candidates): {}{unknown}",
            report.demotion_candidates.len(),
            MAX_SUPPRESSION_RATE * 100.0,
            summary.join("; ")
        ),
        severity: Severity::Warning,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cb1226_flags_mature_rule_above_10pct_and_skips_young_rules() {
        let mut sup = BTreeMap::new();
        sup.insert("CB-500".to_string(), 3);
        sup.insert("CB-1220".to_string(), 5);
        sup.insert("CB-200".to_string(), 1);

        let mut obs = BTreeMap::new();
        obs.insert("CB-500".to_string(), 10); // 3/13 = 23.1% > 10% -> candidate
        obs.insert("CB-1220".to_string(), 5); // young (<90d) -> skipped
        obs.insert("CB-200".to_string(), 19); // 1/20 = 5.0% <= 10% -> ok

        let mut ages = BTreeMap::new();
        ages.insert("CB-500".to_string(), 180);
        ages.insert("CB-1220".to_string(), 10);
        ages.insert("CB-200".to_string(), 200);

        let report = compute_rule_actionability(&sup, &obs, &ages);
        assert_eq!(report.mature_rules_evaluated, 2);
        assert_eq!(report.demotion_candidates.len(), 1);
        assert_eq!(report.demotion_candidates[0].rule_id, "CB-500");
        assert!(report.demotion_candidates[0].suppression_rate > 0.20);
    }

    /// GH-2723: the report counted one finding for every rule, and no age when git failed.
    #[test]
    fn the_report_counts_the_findings_and_the_age() {
        let dir = tempfile::tempdir().expect("tempdir");
        let config = "comply:\n  suppressions:\n    - rules: [\"cb-950\", \"CB-1400\"]\n      files: [\"*a.yaml\"]\n      reason: \"test\"\n";
        for (file, text) in [
            (".pmat.yaml", config),
            ("a.yaml", "one: yes\n"),
            ("b.yaml", "two: yes\nthree: no\nfour: on\n"),
        ] {
            std::fs::write(dir.path().join(file), text).expect("write");
        }
        let load = crate::models::comply_config::PmatYamlConfig::load(dir.path());
        let config = load.expect("config").comply;
        let report = build_repo_actionability_report(dir.path(), &config);
        assert_eq!(report.not_measured.len(), 2, "no repository: {report:?}");

        let git = |date: &str, args: &[&str]| {
            let mut git = Command::new("git");
            git.args([
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "commit.gpgsign=false",
            ]);
            git.args(["-c", "user.name=T", "-c", "user.email=t@example.invalid"]);
            git.args(args)
                .env("GIT_COMMITTER_DATE", date)
                .current_dir(dir.path());
            assert!(git.output().expect("git").status.success(), "git {args:?}");
        };
        let (old, new) = ("2026-01-01T00:00:00Z", "2026-06-01T00:00:00Z");
        git(old, &["init", "-q"]);
        git(old, &["add", "."]);
        git(old, &["commit", "-q", "-m", "first"]);
        git(new, &["commit", "-q", "--allow-empty", "-m", "second"]);

        let report = build_repo_actionability_report(dir.path(), &config);
        let [row] = report.rows.as_slice() else {
            unreachable!("only CB-950 has a check that counts: {report:?}")
        };
        assert_eq!((row.rule_id.as_str(), row.rule_age_days), ("CB-950", 151));
        assert_eq!((row.suppression_count, row.observed_findings), (1, 3));
        assert!(row.demotion_candidate && row.suppression_rate == 0.25);
        assert!(report.not_measured.contains_key("CB-1400"));
    }
}
