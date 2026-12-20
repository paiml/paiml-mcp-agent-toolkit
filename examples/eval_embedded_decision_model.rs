//! Reproducible offline temporal-split evaluation of `embedded_decision_model`
//! using the EXACT production `collect_repo_decision_snapshot` + `calibrate_local_model`
//! pipeline on public non-pmat git repositories (#2624).
//!
//! Usage:
//!   cargo run --release --example eval_embedded_decision_model -- /path/to/aprender /path/to/bashrs /path/to/depyler

use pmat::services::embedded_decision_model::{
    calibrate_local_model, collect_repo_decision_snapshot, infer_decision, load_baked_prior,
    recall_at_20pct_loc, CalibrationOutcome, EmbeddedLogisticModel, LabeledObservation,
};
use pmat::services::jit_defect_signals::DEFAULT_JIT_WINDOW_DAYS;
use serde::Serialize;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

#[derive(Serialize)]
struct RankerMetrics {
    recall_at_20pct_loc: f64,
    log_loss: Option<f64>,
    brier_score: Option<f64>,
}

#[derive(Serialize)]
struct RepoEvalReceipt {
    repo: String,
    head_sha: String,
    window_days: u32,
    commits_analyzed: usize,
    train_observations: usize,
    train_positives: usize,
    test_observations: usize,
    test_positives: usize,
    fit_ms: u128,
    outcome_kind: String,
    calibrated_provenance: String,
    calibrated_weights: [f64; 3],
    calibrated_intercept: f64,
    calibrated: RankerMetrics,
    uncalibrated_prior: RankerMetrics,
    churn_descending: RankerMetrics,
    manual_up_loc_ascending: RankerMetrics,
}

fn eval_model(model: &EmbeddedLogisticModel, obs: &[LabeledObservation]) -> RankerMetrics {
    let mut scored = Vec::with_capacity(obs.len());
    let mut ll_sum = 0.0f64;
    let mut brier_sum = 0.0f64;
    for o in obs {
        let d = infer_decision(model, o.features).expect("finite");
        let p = f64::from(d.probability).clamp(1e-7, 1.0 - 1e-7);
        let y = if o.is_bugfix { 1.0 } else { 0.0 };
        ll_sum += -(y * p.ln() + (1.0 - y) * (1.0 - p).ln());
        brier_sum += (p - y).powi(2);
        scored.push((d.logit, o.loc, o.is_bugfix));
    }
    let n = obs.len().max(1) as f64;
    RankerMetrics {
        recall_at_20pct_loc: recall_at_20pct_loc(&scored),
        log_loss: Some(ll_sum / n),
        brier_score: Some(brier_sum / n),
    }
}

fn eval_repo(repo: &Path) -> RepoEvalReceipt {
    let head_out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["rev-parse", "HEAD"])
        .output()
        .expect("rev-parse");
    let head_sha = String::from_utf8_lossy(&head_out.stdout).trim().to_string();
    let repo_name = repo.file_name().map_or_else(
        || "unknown".to_string(),
        |n| format!("paiml/{}", n.to_string_lossy()),
    );

    let snapshot = collect_repo_decision_snapshot(repo, DEFAULT_JIT_WINDOW_DAYS);
    let split = ((snapshot.observations.len() * 7) / 10).max(1);
    let (train, test) = snapshot.observations.split_at(split);
    let train_pos = train.iter().filter(|o| o.is_bugfix).count();
    let test_pos = test.iter().filter(|o| o.is_bugfix).count();

    let t0 = Instant::now();
    let outcome = calibrate_local_model(train, snapshot.ctx).expect("calibrate");
    let fit_ms = t0.elapsed().as_millis();
    let (outcome_kind, cal_model) = match outcome {
        CalibrationOutcome::Calibrated(m) => ("calibrated".to_string(), m),
        CalibrationOutcome::Prior { model, reason } => {
            (format!("prior_fallback:{reason:?}"), model)
        }
    };
    let prior = load_baked_prior().expect("prior");
    let churn_scored: Vec<(f64, usize, bool)> = test
        .iter()
        .map(|o| (o.features.relative_churn, o.loc, o.is_bugfix))
        .collect();
    let loc_scored: Vec<(f64, usize, bool)> = test
        .iter()
        .map(|o| (-(o.loc as f64), o.loc, o.is_bugfix))
        .collect();

    RepoEvalReceipt {
        repo: repo_name,
        head_sha,
        window_days: DEFAULT_JIT_WINDOW_DAYS,
        commits_analyzed: snapshot.ctx.commit_count,
        train_observations: train.len(),
        train_positives: train_pos,
        test_observations: test.len(),
        test_positives: test_pos,
        fit_ms,
        outcome_kind,
        calibrated_provenance: cal_model.provenance.clone(),
        calibrated_weights: cal_model.weights,
        calibrated_intercept: cal_model.intercept,
        calibrated: eval_model(&cal_model, test),
        uncalibrated_prior: eval_model(&prior, test),
        churn_descending: RankerMetrics {
            recall_at_20pct_loc: recall_at_20pct_loc(&churn_scored),
            log_loss: None,
            brier_score: None,
        },
        manual_up_loc_ascending: RankerMetrics {
            recall_at_20pct_loc: recall_at_20pct_loc(&loc_scored),
            log_loss: None,
            brier_score: None,
        },
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("Usage: eval_embedded_decision_model <repo_path>...");
        std::process::exit(2);
    }
    let receipts: Vec<RepoEvalReceipt> = args.iter().map(|p| eval_repo(Path::new(p))).collect();
    println!("{}", serde_json::to_string_pretty(&receipts).expect("json"));
}
