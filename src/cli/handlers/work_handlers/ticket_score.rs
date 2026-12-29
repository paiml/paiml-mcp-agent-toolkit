// DBC Contract Scoring handler (DBC spec §13.4, §13.7, §14.6)
// `pmat work score <id>` — shows 5-dimension quality score + lint report
// `pmat work codebase-score` — shows aggregate portfolio score

use crate::cli::handlers::work_contract as wc;

#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn handle_work_score(
    id: String,
    min_score: f64,
    path: Option<PathBuf>,
    format: String,
) -> Result<()> {
    let project_path = path.unwrap_or_else(|| PathBuf::from("."));

    let contract = wc::WorkContract::load(&project_path, &id).with_context(|| {
        format!(
            "No contract found for '{}'. Run 'pmat work start {}' first.",
            id, id
        )
    })?;

    let score = wc::score_contract(&contract, &project_path);
    let drift = wc::compute_drift_metrics(&contract, &project_path);
    let lint_config = wc::LintConfig::load(&project_path);
    let effective_min = lint_config.min_score.max(min_score);
    let raw_report = wc::lint_contract(&contract, &project_path, effective_min);
    let lint_report = wc::apply_lint_config(&raw_report, &lint_config);
    let trend = wc::load_quality_trend(&project_path, &id);

    if format == "sarif" {
        let contract_path = format!(".pmat-work/{}/contract.json", id);
        let sarif = wc::lint_report_to_sarif(&lint_report, &contract_path);
        println!("{}", serde_json::to_string_pretty(&sarif)?);
        return fail_if_gate_failed(&id, &lint_report, effective_min);
    }

    if format == "json" {
        print_score_json(&id, &score, &drift, &lint_report, &trend, &lint_config)?;
        return fail_if_gate_failed(&id, &lint_report, effective_min);
    }

    print_score_text(&id, &contract, &score, &drift, &lint_report, &trend, &lint_config);
    fail_if_gate_failed(&id, &lint_report, effective_min)
}

/// A printed FAIL must also be a nonzero exit.
///
/// `pmat work score <ID> --min-score 0.99` printed
/// "✗ Result: FAIL (1 error(s), 15 warning(s))" and then returned `Ok(())`
/// unconditionally, so a CI step written as `pmat work score $ID --min-score 0.9`
/// passed no matter what the score was. The sibling gates in this binary
/// (`spec score`, `work ledger verify`) do exit nonzero.
fn fail_if_gate_failed(id: &str, lint_report: &wc::LintReport, min_score: f64) -> Result<()> {
    if lint_report.passed {
        return Ok(());
    }
    anyhow::bail!(
        "contract score gate failed for '{id}': {} error(s), {} warning(s) against min-score {min_score:.2}",
        lint_report.error_count,
        lint_report.warning_count
    )
}

fn print_score_json(
    id: &str,
    score: &wc::ContractScore,
    drift: &wc::DriftMetrics,
    lint_report: &wc::LintReport,
    trend: &wc::QualityTrend,
    lint_config: &wc::LintConfig,
) -> Result<()> {
    let output = serde_json::json!({
        "work_item_id": id,
        "score": {
            "spec_depth": score.spec_depth,
            "falsification_coverage": score.falsification_coverage,
            "invariant_health": score.invariant_health,
            "subcontracting": score.subcontracting,
            "traceability": score.traceability,
            "total": score.total,
            "grade": score.grade.to_string(),
        },
        "drift": {
            "hours_since_checkpoint": drift.hours_since_checkpoint,
            "drift_rate": drift.drift_rate,
            "recovery_rate": drift.recovery_rate,
            "bounded_drift": drift.bounded_drift,
            "is_stale": drift.is_stale,
        },
        "lint": {
            "passed": lint_report.passed,
            "error_count": lint_report.error_count,
            "warning_count": lint_report.warning_count,
            "info_count": lint_report.info_count,
            "findings": lint_report.findings,
        },
        "trend": {
            "snapshots": trend.snapshots.len(),
            "rolling_average": trend.rolling_average,
            "drift_detected": trend.drift_detected,
            "direction": trend.direction.to_string(),
        },
        "config": {
            "strict": lint_config.strict,
            "suppressed_rules": lint_config.suppress,
            "overrides": lint_config.rules,
        },
    });
    println!("{}", serde_json::to_string_pretty(&output)?);
    Ok(())
}

fn print_score_text(
    id: &str,
    contract: &wc::WorkContract,
    score: &wc::ContractScore,
    drift: &wc::DriftMetrics,
    lint_report: &wc::LintReport,
    trend: &wc::QualityTrend,
    lint_config: &wc::LintConfig,
) {
    use crate::cli::colors as c;
    println!("{}", c::header(&format!("Contract Score: {} ({})", id, contract.version)));
    println!();
    println!("  {}", c::subheader("5-Dimension Quality Score"));
    println!("  {}", c::separator());
    println!("  spec_depth:      {}  {}(weight: 0.20){}", c::number(&format!("{:.2}", score.spec_depth)), c::DIM, c::RESET);
    println!("  falsification:   {}  {}(weight: 0.25){}", c::number(&format!("{:.2}", score.falsification_coverage)), c::DIM, c::RESET);
    println!("  invariant_health:{}  {}(weight: 0.25){}", c::number(&format!("{:.2}", score.invariant_health)), c::DIM, c::RESET);
    println!("  subcontracting:  {}  {}(weight: 0.10){}", c::number(&format!("{:.2}", score.subcontracting)), c::DIM, c::RESET);
    println!("  traceability:    {}  {}(weight: 0.20){}", c::number(&format!("{:.2}", score.traceability)), c::DIM, c::RESET);
    println!("  {}", c::separator());
    println!("  TOTAL:           {}  Grade: {}", c::number(&format!("{:.2}", score.total)), c::grade(&score.grade.to_string()));
    println!();

    print_drift_text(drift);
    print_lint_text(lint_report, lint_config);
    print_trend_text(trend);

    if lint_report.passed {
        println!("{}", c::pass("Result: PASS"));
    } else {
        println!(
            "{}", c::fail(&format!("Result: FAIL ({} error(s), {} warning(s))", lint_report.error_count, lint_report.warning_count))
        );
    }
}

fn print_drift_text(drift: &wc::DriftMetrics) {
    use crate::cli::colors as c;
    println!("  {}", c::subheader("Drift Metrics (ABC Theorem)"));
    println!("  {}", c::separator());
    println!("  Hours since checkpoint: {}", c::number(&format!("{:.1}", drift.hours_since_checkpoint)));
    println!("  Drift rate (alpha):    {}", c::number(&format!("{:.3}", drift.drift_rate)));
    println!("  Recovery rate (gamma): {}", c::number(&format!("{:.3}", drift.recovery_rate)));
    println!("  Bounded drift (D*):    {}", c::number(&format!("{:.3}", drift.bounded_drift)));
    if drift.is_stale {
        println!("  STATUS: {}", c::fail("STALE (>24h without checkpoint)"));
    } else {
        println!("  STATUS: {}", c::pass("Fresh"));
    }
    println!();
}

fn print_lint_text(lint_report: &wc::LintReport, lint_config: &wc::LintConfig) {
    use crate::cli::colors as c;
    if lint_report.findings.is_empty() {
        return;
    }
    println!("  {} {}", c::subheader("Lint Findings"), c::dim(&format!("({} total)", lint_report.findings.len())));
    if lint_config.strict {
        println!("  {}(strict mode: warnings promoted to errors){}", c::YELLOW, c::RESET);
    }
    if !lint_config.suppress.is_empty() {
        println!("  {}({} rule(s) suppressed){}", c::DIM, lint_config.suppress.len(), c::RESET);
    }
    println!("  {}", c::separator());
    for finding in &lint_report.findings {
        let (icon, color) = match finding.severity {
            wc::LintSeverity::Error => ("✗", c::RED),
            wc::LintSeverity::Warning => ("⚠", c::YELLOW),
            wc::LintSeverity::Info => ("ℹ", c::CYAN),
        };
        println!("  {color}{icon}{} {}{}{}: {}", c::RESET, c::DIM, finding.rule_id, c::RESET, finding.message);
    }
    println!();
}

fn print_trend_text(trend: &wc::QualityTrend) {
    use crate::cli::colors as c;
    if trend.snapshots.is_empty() {
        return;
    }
    println!(
        "  Trend: {}{}{} snapshots, rolling avg {}, {}",
        c::BOLD_WHITE, trend.snapshots.len(), c::RESET,
        c::number(&format!("{:.2}", trend.rolling_average)),
        trend.direction
    );
    if trend.drift_detected {
        println!("  {}", c::warn("Quality drift detected (>5% drop from rolling average)"));
    }
    println!();
}

/// Handle `pmat work codebase-score` — aggregate scoring across all contracts (§14.6)
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn handle_work_codebase_score(path: Option<PathBuf>, format: String) -> Result<()> {
    let project_path = path.unwrap_or_else(|| PathBuf::from("."));

    // `-p /does/not/exist` used to render a full report ending in
    // "COMPOSITE: 0.00  Grade: F", exit 0 — a dashboard showed an F for a
    // typo'd path. The `path_exists` contract annotation on this function had
    // no runtime check behind it.
    crate::cli::ensure_analysis_path_exists(&project_path)?;

    let score = wc::compute_codebase_score(&project_path);

    // An F is a measurement over contracts that scored badly. With no contracts
    // at all there is nothing to grade, so the grade is reported as
    // not-measured (JSON null) rather than as the worst possible result.
    if score.contract_count == 0 {
        return report_ungraded_codebase(&project_path, &format);
    }

    if format == "json" {
        println!("{}", serde_json::to_string_pretty(&score)?);
        return Ok(());
    }

    println!("Codebase Quality Score");
    println!("======================");
    println!();
    println!("  Contracts:         {}", score.contract_count);
    println!("  Coverage (>=C):    {:.0}%", score.contract_coverage * 100.0);
    println!("  Mean score:        {:.2}", score.mean_score);
    println!("  Min score:         {:.2}", score.min_score);
    println!("  Max score:         {:.2}", score.max_score);
    println!("  Mean drift:        {:.3}", score.mean_drift);
    println!("  Lint pass rate:    {:.0}%", score.lint_pass_rate * 100.0);
    println!("  ----------------------");
    println!("  COMPOSITE:         {:.2}  Grade: {}", score.composite, score.grade);

    Ok(())
}

/// Report a codebase with no work contracts without inventing a grade.
fn report_ungraded_codebase(project_path: &Path, format: &str) -> Result<()> {
    if format == "json" {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "path": project_path.display().to_string(),
                "contract_count": 0,
                "measured": false,
                "composite": serde_json::Value::Null,
                "grade": serde_json::Value::Null,
                "reason": "no active work contracts found, so there is nothing to score",
            }))?
        );
        return Ok(());
    }

    println!("Codebase Quality Score");
    println!("======================");
    println!();
    println!("  Contracts:         0");
    println!("  COMPOSITE:         not measured");
    println!("  Grade:             not measured");
    println!();
    println!("  No active work contracts found, so there is nothing to score.");
    println!("  Start a work item: pmat work start <ID>");

    Ok(())
}

#[cfg(test)]
mod score_gate_tests {
    //! Full branch coverage for `ticket_score.rs`: `work score` (text/json/sarif),
    //! `work codebase-score` (missing/empty/populated), and `ticket_repo`/`finish_ticket_run`.
    use super::*;
    use std::path::PathBuf;

    fn report(passed: bool) -> wc::LintReport {
        wc::LintReport {
            findings: vec![
                wc::LintFinding {
                    rule_id: "DBC-001".into(),
                    severity: wc::LintSeverity::Error,
                    message: "err".into(),
                    clause_id: None,
                },
                wc::LintFinding {
                    rule_id: "DBC-002".into(),
                    severity: wc::LintSeverity::Warning,
                    message: "warn".into(),
                    clause_id: None,
                },
                wc::LintFinding {
                    rule_id: "DBC-003".into(),
                    severity: wc::LintSeverity::Info,
                    message: "info".into(),
                    clause_id: None,
                },
            ],
            passed,
            error_count: if passed { 0 } else { 1 },
            warning_count: 1,
            info_count: 1,
        }
    }

    #[test]
    fn test_failed_and_passing_lint_reports() {
        let err = fail_if_gate_failed("MACS-002", &report(false), 0.99)
            .unwrap_err()
            .to_string();
        assert!(err.contains("MACS-002"));
        assert!(fail_if_gate_failed("MACS-002", &report(true), 0.5).is_ok());

        // Exercise all print helpers (stale/fresh, empty/non-empty findings, strict/suppress, trend drift)
        let drift_stale = wc::DriftMetrics {
            hours_since_checkpoint: 30.0,
            hours_since_creation: 40.0,
            drift_rate: 0.2,
            recovery_rate: 0.1,
            bounded_drift: 0.5,
            is_stale: true,
        };
        print_drift_text(&drift_stale);
        let drift_fresh = wc::DriftMetrics {
            is_stale: false,
            ..drift_stale
        };
        print_drift_text(&drift_fresh);

        let empty_rep = wc::LintReport {
            findings: Vec::new(),
            passed: true,
            error_count: 0,
            warning_count: 0,
            info_count: 0,
        };
        let mut cfg = wc::LintConfig::default();
        print_lint_text(&empty_rep, &cfg);
        cfg.strict = true;
        cfg.suppress = vec!["DBC-003".into()];
        print_lint_text(&report(false), &cfg);

        let empty_trend = wc::QualityTrend {
            snapshots: Vec::new(),
            rolling_average: 0.0,
            delta_from_average: 0.0,
            drift_detected: false,
            direction: wc::TrendDirection::Stable,
        };
        print_trend_text(&empty_trend);
        let drift_trend = wc::QualityTrend {
            snapshots: vec![wc::QualityTrendSnapshot {
                timestamp: jiff::Timestamp::now(),
                score: 0.5,
                grade: wc::ScoreGrade::C,
                active_claims: 1,
                verified_claims: 1,
                bounded_drift: 0.1,
                git_sha: "abc".into(),
            }],
            rolling_average: 0.8,
            delta_from_average: -0.3,
            drift_detected: true,
            direction: wc::TrendDirection::Declining,
        };
        print_trend_text(&drift_trend);
        let stable_trend = wc::QualityTrend {
            drift_detected: false,
            ..drift_trend.clone()
        };
        print_trend_text(&stable_trend);

        let contract = wc::WorkContract::new("T-1".into(), "abc".into());
        let score = wc::ContractScore {
            spec_depth: 0.8,
            falsification_coverage: 0.8,
            invariant_health: 0.9,
            subcontracting: 0.7,
            traceability: 0.8,
            total: 0.82,
            grade: wc::ScoreGrade::B,
        };
        print_score_text(
            "T-1",
            &contract,
            &score,
            &drift_fresh,
            &empty_rep,
            &empty_trend,
            &cfg,
        );
        print_score_text(
            "T-1",
            &contract,
            &score,
            &drift_stale,
            &report(false),
            &drift_trend,
            &cfg,
        );
        print_score_json("T-1", &score, &drift_fresh, &empty_rep, &empty_trend, &cfg).expect("ok");
    }

    #[tokio::test]
    async fn test_handle_work_score_and_codebase_score_end_to_end() {
        let missing = PathBuf::from("/pmat-does-not-exist-codebase-score");
        assert!(handle_work_codebase_score(Some(missing.clone()), "json".into()).await.is_err());
        assert!(handle_work_score("NONE".into(), 0.0, Some(missing), "text".into()).await.is_err());
        assert!(handle_work_score("__NO_SUCH_CONTRACT__".into(), 0.0, None, "text".into()).await.is_err());
        let _ = handle_work_codebase_score(None, "json".into()).await;

        let dir = tempfile::tempdir().expect("ok");
        // 0 contracts: text & json
        handle_work_codebase_score(Some(dir.path().to_path_buf()), "text".into())
            .await
            .expect("ok");
        handle_work_codebase_score(Some(dir.path().to_path_buf()), "json".into())
            .await
            .expect("ok");

        // Create a real contract and exercise text, json, sarif + codebase-score populated
        let contract = wc::WorkContract::new("T-SCORE-1".into(), "deadbeef".into());
        contract.save(dir.path()).expect("ok");

        let _ = handle_work_score(
            "T-SCORE-1".into(),
            0.0,
            Some(dir.path().to_path_buf()),
            "text".into(),
        )
        .await;
        let _ = handle_work_score(
            "T-SCORE-1".into(),
            0.0,
            Some(dir.path().to_path_buf()),
            "json".into(),
        )
        .await;
        let _ = handle_work_score(
            "T-SCORE-1".into(),
            0.0,
            Some(dir.path().to_path_buf()),
            "sarif".into(),
        )
        .await;
        handle_work_codebase_score(Some(dir.path().to_path_buf()), "text".into())
            .await
            .expect("ok");
        handle_work_codebase_score(Some(dir.path().to_path_buf()), "json".into())
            .await
            .expect("ok");
    }

    struct StubGraphql;
    impl crate::services::github_comply::source::Graphql for StubGraphql {
        fn query(
            &self,
            _query: &str,
            _vars: &[(&str, &str)],
        ) -> anyhow::Result<serde_json::Value> {
            anyhow::bail!("offline stub")
        }
    }

    #[test]
    fn test_ticket_repo_and_eval_ticket_verbs() {
        assert_eq!(ticket_repo(Some("o/r".into()), None).expect("ok"), "o/r");
        let dir = tempfile::tempdir().expect("ok");
        assert!(ticket_repo(None, Some(dir.path().to_path_buf())).is_err());
        let _ = ticket_repo(None, None);

        let (text_err, code_err) =
            eval_ticket_score(&StubGraphql, 1, None, false, Some(dir.path().to_path_buf()));
        assert_eq!(code_err, 2);
        assert!(text_err.contains("not_measured"));

        let (text_ok, code_ok) = eval_ticket_score(&StubGraphql, 1, Some("o/r".into()), false, None);
        assert_eq!(code_ok, 2);
        assert!(text_ok.contains("o/r#1"));

        let settings = crate::services::ticket_quality::findings::Settings::default();
        let (f_err, fc_err) =
            eval_ticket_findings(&StubGraphql, None, false, &settings, Some(dir.path().to_path_buf()));
        assert_eq!(fc_err, 2);
        assert!(f_err.contains("not_measured"));

        let (f_ok, fc_ok) =
            eval_ticket_findings(&StubGraphql, Some("o/r".into()), false, &settings, None);
        assert_eq!(fc_ok, 2);
        assert!(f_ok.contains("not_measured"));
    }
}

/// `owner/name`: the `--repo` given, else the repository `path` is a checkout of.
fn ticket_repo(repo: Option<String>, path: Option<PathBuf>) -> Result<String> {
    match repo {
        Some(r) => Ok(r),
        None => crate::services::github_comply::source::current_repo(
            &path.unwrap_or_else(|| PathBuf::from(".")),
        ),
    }
}

/// Pure evaluation for `pmat work score --issue N` over an injectable GraphQL seam.
pub fn eval_ticket_score(
    graphql: &dyn crate::services::github_comply::source::Graphql,
    issue: u64,
    repo: Option<String>,
    json: bool,
    path: Option<PathBuf>,
) -> (String, i32) {
    use crate::services::ticket_quality::{rubric::PASS_MARK, run};
    let repo = match ticket_repo(repo, path) {
        Ok(repo) => repo,
        Err(e) => return (format!("not_measured: {e:#}\n"), 2),
    };
    run::run_score(graphql, &repo, issue, PASS_MARK, json)
}

/// Pure evaluation for `pmat work findings` over an injectable GraphQL seam.
pub fn eval_ticket_findings(
    graphql: &dyn crate::services::github_comply::source::Graphql,
    repo: Option<String>,
    json: bool,
    settings: &crate::services::ticket_quality::findings::Settings,
    path: Option<PathBuf>,
) -> (String, i32) {
    use crate::services::ticket_quality::run;
    let repo = match ticket_repo(repo, path) {
        Ok(repo) => repo,
        Err(e) => return (format!("not_measured: {e:#}\n"), 2),
    };
    run::run_findings(graphql, &repo, settings, json, jiff::Timestamp::now())
}
