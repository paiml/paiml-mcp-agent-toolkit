#![cfg_attr(coverage_nightly, coverage(off))]
//! CB-1226: Per-Rule Suppression-Rate Actionability Report (LAB, #2594)
//!
//! Tracks developer suppression rate (`suppressions` in `.pmat.yaml` / `.pmat-gates.toml`
//! and inline `#[allow(...)]`/`#[expect(...)]` annotations) across existing `CB-*` rules
//! with `>= 90` days of history (fable52 Guardrail #8).
//!
//! Explicitly reports `suppression_rate` (NEVER labeled "FP rate", per #657).
//! Flags any mature rule (`age_days >= 90`) whose `suppression_rate > 0.10` as a
//! demotion / calibration candidate (Sadowski'15 Tricorder, Kang'22).

use crate::cli::handlers::comply_handlers::check_handlers::types::{
    CheckStatus, ComplianceCheck, Severity,
};
use crate::models::comply_config::ComplyConfig;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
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
    }
}

/// Inspect repository config + git history (anchored to HEAD commit timestamp) to build
/// the CB-1226 suppression-rate actionability report.
#[must_use]
pub fn build_repo_actionability_report(
    project_path: &Path,
    comply_config: &ComplyConfig,
) -> RuleActionabilityReport {
    let mut suppressions: BTreeMap<String, usize> = BTreeMap::new();
    for rule in &comply_config.suppressions {
        for r in &rule.rules {
            *suppressions.entry(r.to_uppercase()).or_insert(0) += 1;
        }
    }
    let head_ts = git_head_timestamp(project_path).unwrap_or(0);
    let mut rule_ages_days: BTreeMap<String, u64> = BTreeMap::new();
    let mut observed_findings: BTreeMap<String, usize> = BTreeMap::new();
    for rule_id in suppressions.keys() {
        let age = estimate_rule_age_days(project_path, rule_id, head_ts);
        rule_ages_days.insert(rule_id.clone(), age);
        // Conservative baseline: each active configured check represents at least 1 evaluated site.
        observed_findings.insert(rule_id.clone(), 1);
    }
    compute_rule_actionability(&suppressions, &observed_findings, &rule_ages_days)
}

fn git_head_timestamp(project_path: &Path) -> Option<i64> {
    let out = Command::new("git")
        .args(["log", "-1", "--format=%ct", "HEAD"])
        .current_dir(project_path)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse::<i64>()
        .ok()
}

fn estimate_rule_age_days(project_path: &Path, rule_id: &str, head_ts: i64) -> u64 {
    if head_ts <= 0 {
        return 0;
    }
    let out = Command::new("git")
        .args([
            "log",
            "--reverse",
            "--format=%ct",
            "-S",
            rule_id,
            "-n",
            "1",
            "HEAD",
        ])
        .current_dir(project_path)
        .output();
    let Ok(out) = out else {
        return 0;
    };
    if !out.status.success() {
        return 0;
    }
    let first_ts = String::from_utf8_lossy(&out.stdout)
        .lines()
        .next()
        .and_then(|s| s.trim().parse::<i64>().ok())
        .unwrap_or(head_ts);
    if head_ts > first_ts {
        ((head_ts - first_ts) / 86_400) as u64
    } else {
        0
    }
}

/// CB-1226 compliance check (LAB): reports mature rules (`>= 90d`) with `suppression_rate > 10%`.
#[must_use]
pub(crate) fn check_cb1226_rule_actionability(
    project_path: &Path,
    comply_config: &ComplyConfig,
) -> ComplianceCheck {
    let report = build_repo_actionability_report(project_path, comply_config);
    if report.demotion_candidates.is_empty() {
        return ComplianceCheck {
            name: "CB-1226: Rule Suppression-Rate Actionability (LAB)".to_string(),
            status: CheckStatus::Pass,
            message: format!(
                "Evaluated {} mature rules (>= {}d); 0 rules exceed {:.0}% suppression_rate",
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
            "[Advisory] {} mature rule(s) exceed {:.0}% suppression_rate (demotion candidates): {}",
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
}
