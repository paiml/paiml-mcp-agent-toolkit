//! Embedded `aprender::classification::LogisticRegression` Decision Model (#2599, #2622)
//!
//! Contract: `contracts/ml-decision-model-v1.yaml`.
//! - `< 2 KB` schema-validated baked JSON prior (`BAKED_PRIOR_JSON`, cached in `OnceLock`)
//!   on 3 winsorized `log1p` features: `(relative_churn, bug_recency, complexity_density)`.
//! - Optional `< 2s` local calibration via `aprender::classification::LogisticRegression`
//!   when `!is_expired && commits >= 100 && actual_positive_labels >= 25` (fable52 Guardrail #7).
//! - Pure-Rust deterministic sigmoid returning `Option<DefectRiskDecision>` with both
//!   `probability: f32` and `probability_bps: u16` (`0..=10000`, `high_risk` decided on bps).
//! - Exact additive log-odds explainability (`intercept + sum(contributions) == logit`).
//! - Returns `None` (JSON `null`, per #657) on shallow, non-git, empty, expired, non-finite,
//!   or negative inputs.

use crate::services::jit_defect_signals::{
    analyze_git_jit_file_map, bug_recency_score, fetch_chronological_commits,
    is_strict_bugfix_commit, relative_churn, FileJitRisk, ParsedGitCommit, MIN_LOC_FLOOR,
};
use anyhow::{anyhow, Result};
use aprender::classification::LogisticRegression;
use aprender::primitives::Matrix;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;

/// Preserved high-risk threshold re-exported from `defect_prediction_facade` (#685).
pub use crate::services::facades::defect_prediction_facade::HIGH_RISK_PROBABILITY;
/// Canonical high-risk threshold in basis points (`6000 bps == 0.600`).
pub const HIGH_RISK_PROBABILITY_BPS: u16 = 6000;
/// Minimum total commits required to trigger local repo calibration.
pub const MIN_CALIBRATION_COMMITS: usize = 100;
/// Minimum actual positive bugfix labels required to trigger local repo calibration.
pub const MIN_CALIBRATION_FIX_COMMITS: usize = 25;
/// Winsorization caps for `(relative_churn, bug_recency, complexity_density)`.
pub const FEATURE_CAPS: [f64; 3] = [10.0, 20.0, 50.0];
/// Canonical schema version for serialized embedded models.
pub const MODEL_SCHEMA_VERSION: u32 = 1;
/// Required model family identifier.
pub const MODEL_FAMILY: &str = "aprender::classification::LogisticRegression";
/// Required canonical feature order.
pub const EXPECTED_FEATURES: [&str; 3] = ["relative_churn", "bug_recency", "complexity_density"];

/// Baked `< 2 KB` prior artifact (schema v1, hand-set uncalibrated prior pending v3.67.0 corpus fit).
pub const BAKED_PRIOR_JSON: &str = r#"{
  "schema_version": 1,
  "model_family": "aprender::classification::LogisticRegression",
  "features": ["relative_churn", "bug_recency", "complexity_density"],
  "weights": [0.95, 1.35, 0.45],
  "intercept": -2.15,
  "provenance": "hand_set_prior_v1_uncalibrated"
}"#;

static CACHED_BAKED_PRIOR: OnceLock<Result<EmbeddedLogisticModel, String>> = OnceLock::new();

/// Serialized coefficients for the embedded logistic decision model.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmbeddedLogisticModel {
    pub schema_version: u32,
    pub model_family: String,
    pub features: [String; 3],
    pub weights: [f64; 3],
    pub intercept: f64,
    pub provenance: String,
}

/// Raw 3-feature input vector for a file/commit under review.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct DecisionFeatures {
    pub relative_churn: f64,
    pub bug_recency: f64,
    pub complexity_density: f64,
}

/// Repository context gating whether the model emits a decision or `None` (JSON `null`).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct RepoDecisionContext {
    pub is_git_repo: bool,
    pub is_shallow: bool,
    pub commit_count: usize,
    pub strict_fix_commits: usize,
    pub is_expired: bool,
}

/// Reason `calibrate_local_model` fell back to the baked prior instead of fitting locally.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PriorFallbackReason {
    ShallowOrNonGit,
    ExpiredSnapshot,
    InsufficientCommits,
    InsufficientStrictFixes,
    SingleClassLabels,
    NonFiniteObservations,
    CoefficientShapeMismatch,
    ValidationLogLossNotImproved,
}

/// Explicit calibration outcome distinguishing locally fitted models from prior fallbacks.
#[derive(Debug, Clone)]
pub enum CalibrationOutcome {
    Calibrated(EmbeddedLogisticModel),
    Prior {
        model: EmbeddedLogisticModel,
        reason: PriorFallbackReason,
    },
}

impl CalibrationOutcome {
    /// Access the underlying logistic model regardless of calibration outcome.
    #[must_use]
    pub fn model(&self) -> &EmbeddedLogisticModel {
        match self {
            Self::Calibrated(m) | Self::Prior { model: m, .. } => m,
        }
    }

    /// Consume the outcome and return the underlying model.
    #[must_use]
    pub fn into_model(self) -> EmbeddedLogisticModel {
        match self {
            Self::Calibrated(m) | Self::Prior { model: m, .. } => m,
        }
    }
}

/// Exact per-feature additive log-odds contribution (`LogisticExplainable`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeatureContribution {
    pub feature: String,
    pub raw_value: f64,
    pub transformed_value: f64,
    pub log_odds_delta: f64,
}

/// Deterministic decision output for `analyze defect-prediction` and `pmat review` (LAB).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DefectRiskDecision {
    pub probability: f32,
    pub probability_bps: u16,
    pub high_risk: bool,
    pub logit: f64,
    pub intercept: f64,
    pub provenance: String,
    pub contributions: [FeatureContribution; 3],
}

/// Labeled training observation for local repo calibration.
#[derive(Debug, Clone, Copy)]
pub struct LabeledObservation {
    pub features: DecisionFeatures,
    pub loc: usize,
    pub is_bugfix: bool,
}

fn validate_model_schema(model: &EmbeddedLogisticModel) -> Result<()> {
    if model.schema_version != MODEL_SCHEMA_VERSION {
        return Err(anyhow!(
            "Unsupported model schema_version {} (expected {MODEL_SCHEMA_VERSION})",
            model.schema_version
        ));
    }
    if model.model_family != MODEL_FAMILY {
        return Err(anyhow!(
            "Unsupported model_family '{}' (expected '{MODEL_FAMILY}')",
            model.model_family
        ));
    }
    let order_matches = model
        .features
        .iter()
        .zip(EXPECTED_FEATURES.iter())
        .all(|(actual, expected)| actual == expected);
    if !order_matches {
        return Err(anyhow!("Unexpected feature order: {:?}", model.features));
    }
    if !model.intercept.is_finite() || !model.weights.iter().all(|w| w.is_finite()) {
        return Err(anyhow!("Model contains non-finite weights or intercept"));
    }
    Ok(())
}

fn parse_baked_prior() -> Result<EmbeddedLogisticModel, String> {
    if BAKED_PRIOR_JSON.len() >= 2048 {
        return Err(format!(
            "Baked prior exceeds 2048-byte budget ({} bytes)",
            BAKED_PRIOR_JSON.len()
        ));
    }
    let model: EmbeddedLogisticModel = serde_json::from_str(BAKED_PRIOR_JSON)
        .map_err(|e| format!("Failed to parse baked prior JSON: {e}"))?;
    validate_model_schema(&model).map_err(|e| e.to_string())?;
    Ok(model)
}

/// Load the schema-validated `< 2 KB` baked prior model (cached in a `OnceLock`).
#[provable_contracts_macros::contract(
    "ml-decision-model-v1.yaml",
    equation = "deterministic_logistic_inference"
)]
pub fn load_baked_prior() -> Result<EmbeddedLogisticModel> {
    match CACHED_BAKED_PRIOR.get_or_init(parse_baked_prior) {
        Ok(model) => Ok(model.clone()),
        Err(msg) => Err(anyhow!("{msg}")),
    }
}

/// Winsorize and `log1p`-transform the 3 raw features, returning `None` on non-finite or negative values.
#[must_use]
pub fn transform_features(f: DecisionFeatures) -> Option<[f64; 3]> {
    let raw = [f.relative_churn, f.bug_recency, f.complexity_density];
    if raw.iter().any(|v| !v.is_finite() || *v < 0.0) {
        return None;
    }
    Some([
        raw[0].min(FEATURE_CAPS[0]).ln_1p(),
        raw[1].min(FEATURE_CAPS[1]).ln_1p(),
        raw[2].min(FEATURE_CAPS[2]).ln_1p(),
    ])
}

/// Pure-Rust deterministic sigmoid (`1 / (1 + exp(-z))`), mapping `±inf -> 1/0` and propagating `NaN`.
#[must_use]
pub fn deterministic_sigmoid(z: f64) -> f64 {
    if z.is_nan() {
        return f64::NAN;
    }
    if z == f64::INFINITY {
        return 1.0;
    }
    if z == f64::NEG_INFINITY {
        return 0.0;
    }
    if z >= 0.0 {
        let e = (-z).exp();
        1.0 / (1.0 + e)
    } else {
        let e = z.exp();
        e / (1.0 + e)
    }
}

/// Evaluate the logistic model on `features`, returning `None` (JSON `null`) on
/// shallow, non-git, empty, expired, non-finite, or negative inputs (`#657`).
#[provable_contracts_macros::contract(
    "ml-decision-model-v1.yaml",
    equation = "deterministic_logistic_inference"
)]
#[must_use]
pub fn decide_with_context(
    model: &EmbeddedLogisticModel,
    features: DecisionFeatures,
    ctx: RepoDecisionContext,
) -> Option<DefectRiskDecision> {
    if !ctx.is_git_repo || ctx.is_shallow || ctx.commit_count == 0 || ctx.is_expired {
        return None;
    }
    infer_decision(model, features)
}

/// Pure deterministic inference with exact additive log-odds explanations.
/// Returns `None` if any feature, weight, intercept, or logit is non-finite or negative.
#[provable_contracts_macros::contract(
    "ml-decision-model-v1.yaml",
    equation = "deterministic_logistic_inference"
)]
#[must_use]
pub fn infer_decision(
    model: &EmbeddedLogisticModel,
    features: DecisionFeatures,
) -> Option<DefectRiskDecision> {
    if !model.intercept.is_finite() || !model.weights.iter().all(|w| w.is_finite()) {
        return None;
    }
    let raw = [
        features.relative_churn,
        features.bug_recency,
        features.complexity_density,
    ];
    let x = transform_features(features)?;
    let d0 = model.weights[0] * x[0];
    let d1 = model.weights[1] * x[1];
    let d2 = model.weights[2] * x[2];
    let logit = model.intercept + d0 + d1 + d2;
    if !logit.is_finite() {
        return None;
    }
    let prob64 = deterministic_sigmoid(logit).clamp(0.0, 1.0);
    let probability = prob64 as f32;
    let probability_bps = (prob64 * 10_000.0).round().clamp(0.0, 10_000.0) as u16;

    Some(DefectRiskDecision {
        probability,
        probability_bps,
        high_risk: probability_bps >= HIGH_RISK_PROBABILITY_BPS,
        logit,
        intercept: model.intercept,
        provenance: model.provenance.clone(),
        contributions: [
            FeatureContribution {
                feature: model.features[0].clone(),
                raw_value: raw[0],
                transformed_value: x[0],
                log_odds_delta: d0,
            },
            FeatureContribution {
                feature: model.features[1].clone(),
                raw_value: raw[1],
                transformed_value: x[1],
                log_odds_delta: d1,
            },
            FeatureContribution {
                feature: model.features[2].clone(),
                raw_value: raw[2],
                transformed_value: x[2],
                log_odds_delta: d2,
            },
        ],
    })
}

fn check_calibration_gate(
    ctx: RepoDecisionContext,
    positive_labels: usize,
    negative_labels: usize,
) -> Option<PriorFallbackReason> {
    if !ctx.is_git_repo || ctx.is_shallow {
        return Some(PriorFallbackReason::ShallowOrNonGit);
    }
    if ctx.is_expired {
        return Some(PriorFallbackReason::ExpiredSnapshot);
    }
    if ctx.commit_count < MIN_CALIBRATION_COMMITS {
        return Some(PriorFallbackReason::InsufficientCommits);
    }
    if ctx.strict_fix_commits < MIN_CALIBRATION_FIX_COMMITS
        || positive_labels < MIN_CALIBRATION_FIX_COMMITS
    {
        return Some(PriorFallbackReason::InsufficientStrictFixes);
    }
    if positive_labels == 0 || negative_labels == 0 {
        return Some(PriorFallbackReason::SingleClassLabels);
    }
    None
}

fn encode_observations(observations: &[LabeledObservation]) -> Option<(Vec<f32>, Vec<usize>)> {
    let mut flat = Vec::with_capacity(observations.len() * 3);
    let mut labels = Vec::with_capacity(observations.len());
    for obs in observations {
        let t = transform_features(obs.features)?;
        flat.extend_from_slice(&[t[0] as f32, t[1] as f32, t[2] as f32]);
        labels.push(usize::from(obs.is_bugfix));
    }
    Some((flat, labels))
}

fn prior_fallback(reason: PriorFallbackReason) -> Result<CalibrationOutcome> {
    Ok(CalibrationOutcome::Prior {
        model: load_baked_prior()?,
        reason,
    })
}

fn mean_log_loss(model: &EmbeddedLogisticModel, obs: &[LabeledObservation]) -> f64 {
    let sum: f64 = obs
        .iter()
        .filter_map(|o| {
            let d = infer_decision(model, o.features)?;
            let p = f64::from(d.probability).clamp(1e-7, 1.0 - 1e-7);
            let y = if o.is_bugfix { 1.0 } else { 0.0 };
            Some(-(y * p.ln() + (1.0 - y) * (1.0 - p).ln()))
        })
        .sum();
    sum / (obs.len().max(1) as f64)
}

fn fit_aprender_logreg(
    train: &[LabeledObservation],
    total_n: usize,
    total_pos: usize,
) -> Result<CalibrationOutcome> {
    let Some((flat, labels)) = encode_observations(train) else {
        return prior_fallback(PriorFallbackReason::NonFiniteObservations);
    };
    if !labels.contains(&1) || !labels.contains(&0) {
        return prior_fallback(PriorFallbackReason::SingleClassLabels);
    }
    let x = Matrix::from_vec(train.len(), 3, flat)
        .map_err(|e| anyhow!("Failed to construct calibration Matrix: {e}"))?;
    let mut lr = LogisticRegression::new()
        .with_learning_rate(0.15)
        .with_max_iter(400)
        .with_l2_penalty(0.05);
    lr.fit(&x, &labels)
        .map_err(|e| anyhow!("aprender LogisticRegression fit failed: {e}"))?;
    let [w0, w1, w2] = lr.coefficients().as_slice() else {
        return prior_fallback(PriorFallbackReason::CoefficientShapeMismatch);
    };
    Ok(CalibrationOutcome::Calibrated(EmbeddedLogisticModel {
        schema_version: MODEL_SCHEMA_VERSION,
        model_family: MODEL_FAMILY.to_string(),
        features: EXPECTED_FEATURES.map(str::to_string),
        weights: [f64::from(*w0), f64::from(*w1), f64::from(*w2)],
        intercept: f64::from(lr.intercept()),
        provenance: format!("local_aprender_lr_n{total_n}_pos{total_pos}"),
    }))
}

/// Locally calibrate an `aprender::classification::LogisticRegression` model on
/// `<= 3` winsorized `log1p` features when `ctx` and `observations` meet the
/// `(!is_expired, >=100 commits, >=25 actual positive labels)` gate, promoting
/// ONLY when held-out chronological 70/30 validation log-loss beats the baked prior.
#[provable_contracts_macros::contract(
    "ml-decision-model-v1.yaml",
    equation = "deterministic_logistic_inference"
)]
pub fn calibrate_local_model(
    observations: &[LabeledObservation],
    ctx: RepoDecisionContext,
) -> Result<CalibrationOutcome> {
    let pos = observations.iter().filter(|o| o.is_bugfix).count();
    let neg = observations.len().saturating_sub(pos);
    if let Some(reason) = check_calibration_gate(ctx, pos, neg) {
        return prior_fallback(reason);
    }
    let split = ((observations.len() * 7) / 10).max(1);
    let (train, val) = observations.split_at(split);
    let outcome = fit_aprender_logreg(train, observations.len(), pos)?;
    let CalibrationOutcome::Calibrated(candidate) = outcome else {
        return Ok(outcome);
    };
    if !val.is_empty() {
        let prior = load_baked_prior()?;
        if mean_log_loss(&candidate, val) >= mean_log_loss(&prior, val) {
            return prior_fallback(PriorFallbackReason::ValidationLogLossNotImproved);
        }
    }
    Ok(CalibrationOutcome::Calibrated(candidate))
}

fn count_bugs_within_budget(ranked: &[(f64, usize, bool)], budget: usize) -> usize {
    let mut spent = 0usize;
    let mut found = 0usize;
    for &(_, loc, is_bug) in ranked {
        let cost = loc.max(1);
        if spent + cost > budget {
            break;
        }
        spent += cost;
        found += usize::from(is_bug);
    }
    found
}

/// Compute effort-aware `recall@20%LOC` (proportion of defects found within 20% inspected LOC).
/// Drops non-finite scores, ranks by score descending, and breaks ties by LOC ascending.
#[provable_contracts_macros::contract(
    "ml-decision-model-v1.yaml",
    equation = "deterministic_logistic_inference"
)]
#[must_use]
pub fn recall_at_20pct_loc(scored: &[(f64, usize, bool)]) -> f64 {
    let valid: Vec<(f64, usize, bool)> = scored
        .iter()
        .copied()
        .filter(|(s, _, _)| s.is_finite())
        .collect();
    let total_loc: usize = valid.iter().map(|(_, loc, _)| (*loc).max(1)).sum();
    let total_bugs: usize = valid.iter().filter(|(_, _, b)| *b).count();
    if total_loc == 0 || total_bugs == 0 {
        return 0.0;
    }
    let budget = ((total_loc as f64) * 0.20).ceil() as usize;
    let mut ranked = valid;
    ranked.sort_by(|a, b| match b.0.total_cmp(&a.0) {
        Ordering::Equal => a.1.cmp(&b.1),
        other => other,
    });
    count_bugs_within_budget(&ranked, budget) as f64 / total_bugs as f64
}

/// Repository-wide snapshot produced by the shared feature extractor (used identically
/// by `pmat review`, `analyze defect-prediction`, and local calibration).
#[derive(Debug, Clone)]
pub struct RepoDecisionSnapshot {
    pub ctx: RepoDecisionContext,
    pub file_map: HashMap<String, FileJitRisk>,
    pub observations: Vec<LabeledObservation>,
}

fn is_branch_keyword(word: &str) -> bool {
    matches!(
        word,
        "if" | "elif" | "match" | "switch" | "case" | "for" | "while" | "loop" | "catch"
    )
}

fn count_line_decision_points(trimmed: &str) -> usize {
    if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with('#') {
        return 0;
    }
    let kw = trimmed
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|w| is_branch_keyword(w))
        .count();
    let ops = trimmed.matches("&&").count()
        + trimmed.matches("||").count()
        + trimmed.matches('?').count();
    kw + ops
}

/// Shared canonical complexity density (decision points per 100 non-blank code lines)
/// used identically by training/calibration, `pmat review`, and `analyze defect-prediction`.
#[must_use]
pub fn complexity_density_for_source(source: &str) -> f64 {
    let mut code_lines = 0usize;
    let mut decisions = 0usize;
    for line in source.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with("//") || t.starts_with('#') {
            continue;
        }
        code_lines += 1;
        decisions += count_line_decision_points(t);
    }
    let denom = code_lines.max(50) as f64;
    (decisions as f64 * 100.0) / denom
}

fn git_flag_true(repo_dir: &Path, args: &[&str]) -> bool {
    Command::new("git")
        .arg("-C")
        .arg(repo_dir)
        .args(args)
        .output()
        .ok()
        .is_some_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == "true")
}

/// Inspect repository git context (`is_git_repo`, `is_shallow`) without fabricating history.
#[must_use]
pub fn inspect_repo_context(
    repo_dir: &Path,
    commits_analyzed: usize,
    strict_fix_commits: usize,
) -> RepoDecisionContext {
    let is_git_repo = git_flag_true(repo_dir, &["rev-parse", "--is-inside-work-tree"]);
    let is_shallow =
        is_git_repo && git_flag_true(repo_dir, &["rev-parse", "--is-shallow-repository"]);
    RepoDecisionContext {
        is_git_repo,
        is_shallow,
        commit_count: commits_analyzed,
        strict_fix_commits,
        is_expired: false,
    }
}

/// Extract canonical 3-feature vector for a file from its `FileJitRisk` and on-disk source.
#[must_use]
pub fn extract_file_decision_features(
    repo_dir: &Path,
    jit_file: &FileJitRisk,
) -> Option<DecisionFeatures> {
    let source = std::fs::read_to_string(repo_dir.join(&jit_file.file)).ok()?;
    Some(DecisionFeatures {
        relative_churn: jit_file.relative_churn,
        bug_recency: jit_file.bug_recency,
        complexity_density: complexity_density_for_source(&source),
    })
}

#[derive(Default)]
struct FileWindowHistory {
    touches: Vec<(i64, usize, usize, bool)>,
}

fn prior_window_features(
    history: &FileWindowHistory,
    commit_ts: i64,
    window_days: u32,
    loc: usize,
    density: f64,
) -> DecisionFeatures {
    let window_secs = i64::from(window_days) * 86_400;
    let window_f = f64::from(window_days);
    let mut added = 0usize;
    let mut deleted = 0usize;
    let mut fix_ages = Vec::new();
    for &(ts, la, ld, is_fix) in &history.touches {
        let dt = commit_ts - ts;
        if dt > 0 && dt <= window_secs {
            added += la;
            deleted += ld;
            if is_fix {
                fix_ages.push((dt as f64) / 86_400.0);
            }
        }
    }
    DecisionFeatures {
        relative_churn: relative_churn(added, deleted, loc),
        bug_recency: bug_recency_score(&fix_ages, window_f),
        complexity_density: density,
    }
}

/// Build strictly chronological `(commit, file)` observations where each observation's
/// `(relative_churn, bug_recency)` uses ONLY prior commits within `window_days` before
/// that commit's timestamp — zero same-window or future label leakage (#2623, #2624).
#[must_use]
pub fn build_chronological_observations(
    repo_dir: &Path,
    commits: &[ParsedGitCommit],
    window_days: u32,
) -> Vec<LabeledObservation> {
    let mut density_cache: HashMap<String, Option<(usize, f64)>> = HashMap::new();
    let mut history_map: HashMap<String, FileWindowHistory> = HashMap::new();
    let mut observations = Vec::new();
    for c in commits {
        let is_fix = is_strict_bugfix_commit(&c.subject, c.files.len());
        for (file, la, ld) in &c.files {
            let cached = *density_cache.entry(file.clone()).or_insert_with(|| {
                let s = std::fs::read_to_string(repo_dir.join(file)).ok()?;
                Some((
                    s.lines().count().max(MIN_LOC_FLOOR),
                    complexity_density_for_source(&s),
                ))
            });
            let Some((loc, density)) = cached else {
                continue;
            };
            let hist = history_map.entry(file.clone()).or_default();
            let features = prior_window_features(hist, c.timestamp, window_days, loc, density);
            observations.push(LabeledObservation {
                features,
                loc,
                is_bugfix: is_fix,
            });
            hist.touches.push((c.timestamp, *la, *ld, is_fix));
        }
    }
    observations
}

/// Collect canonical git-history context, per-file JIT metrics, and leakage-free
/// chronological observations for `repo_dir` over `window_days`.
#[must_use]
pub fn collect_repo_decision_snapshot(repo_dir: &Path, window_days: u32) -> RepoDecisionSnapshot {
    if !git_flag_true(repo_dir, &["rev-parse", "--is-inside-work-tree"]) {
        return RepoDecisionSnapshot {
            ctx: RepoDecisionContext {
                is_git_repo: false,
                is_shallow: false,
                commit_count: 0,
                strict_fix_commits: 0,
                is_expired: false,
            },
            file_map: HashMap::new(),
            observations: Vec::new(),
        };
    }
    let Ok((commits_count, fixes, file_map)) = analyze_git_jit_file_map(repo_dir, window_days)
    else {
        return RepoDecisionSnapshot {
            ctx: inspect_repo_context(repo_dir, 0, 0),
            file_map: HashMap::new(),
            observations: Vec::new(),
        };
    };
    let ctx = inspect_repo_context(repo_dir, commits_count, fixes);
    let observations = fetch_chronological_commits(repo_dir, window_days)
        .map(|commits| build_chronological_observations(repo_dir, &commits, window_days))
        .unwrap_or_default();
    RepoDecisionSnapshot {
        ctx,
        file_map,
        observations,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_ctx() -> RepoDecisionContext {
        RepoDecisionContext {
            is_git_repo: true,
            is_shallow: false,
            commit_count: 200,
            strict_fix_commits: 40,
            is_expired: false,
        }
    }

    #[test]
    fn baked_prior_matches_golden_vectors_and_rejects_invalid_inputs() {
        assert!(BAKED_PRIOR_JSON.len() < 2048);
        let model = load_baked_prior().expect("valid baked prior");
        assert_eq!(model.provenance, "hand_set_prior_v1_uncalibrated");

        // Golden vectors: (relative_churn, bug_recency, complexity_density, expected_bps)
        let goldens = [
            (0.0, 0.0, 0.0, 1043u16),
            (2.5, 3.0, 4.0, 8370u16),
            (10.0, 20.0, 50.0, 9975u16),
            (1.0, 0.0, 10.0, 3983u16),
        ];
        for (rc, br, cd, expected_bps) in goldens {
            let f = DecisionFeatures {
                relative_churn: rc,
                bug_recency: br,
                complexity_density: cd,
            };
            let d = infer_decision(&model, f).expect("finite features");
            let diff = d.probability_bps.abs_diff(expected_bps);
            assert!(
                diff <= 1,
                "golden ({rc},{br},{cd}): got {}, want {expected_bps}",
                d.probability_bps
            );
            let sum_delta: f64 = d.contributions.iter().map(|c| c.log_odds_delta).sum();
            assert!(((d.intercept + sum_delta) - d.logit).abs() < 1e-9);
            assert_eq!(d.high_risk, d.probability_bps >= HIGH_RISK_PROBABILITY_BPS);
        }

        // Reject NaN, ±Inf, and negative features
        let invalid_features = [
            DecisionFeatures {
                relative_churn: f64::NAN,
                bug_recency: 1.0,
                complexity_density: 1.0,
            },
            DecisionFeatures {
                relative_churn: 1.0,
                bug_recency: f64::INFINITY,
                complexity_density: 1.0,
            },
            DecisionFeatures {
                relative_churn: 1.0,
                bug_recency: 1.0,
                complexity_density: f64::NEG_INFINITY,
            },
            DecisionFeatures {
                relative_churn: -0.1,
                bug_recency: 1.0,
                complexity_density: 1.0,
            },
        ];
        for bad in invalid_features {
            assert!(infer_decision(&model, bad).is_none());
        }

        // Reject every invalid RepoDecisionContext branch
        let f = DecisionFeatures {
            relative_churn: 2.5,
            bug_recency: 3.0,
            complexity_density: 4.0,
        };
        let bad_ctxs = [
            RepoDecisionContext {
                is_git_repo: false,
                ..valid_ctx()
            },
            RepoDecisionContext {
                is_shallow: true,
                ..valid_ctx()
            },
            RepoDecisionContext {
                commit_count: 0,
                ..valid_ctx()
            },
            RepoDecisionContext {
                is_expired: true,
                ..valid_ctx()
            },
        ];
        for ctx in bad_ctxs {
            assert!(decide_with_context(&model, f, ctx).is_none());
        }
    }

    #[test]
    fn calibration_gate_verifies_actual_positive_labels_and_expired_context() {
        // 24 negatives + 1 positive while caller falsely asserts strict_fix_commits = 25
        let mut obs: Vec<LabeledObservation> = (0..25)
            .map(|i| LabeledObservation {
                features: DecisionFeatures {
                    relative_churn: 1.0,
                    bug_recency: if i == 0 { 5.0 } else { 0.0 },
                    complexity_density: 2.0,
                },
                loc: 100,
                is_bugfix: i == 0,
            })
            .collect();
        let out = calibrate_local_model(&obs, valid_ctx()).expect("fallback");
        assert!(matches!(
            out,
            CalibrationOutcome::Prior {
                reason: PriorFallbackReason::InsufficientStrictFixes,
                ..
            }
        ));

        // Expired context must also fall back even with enough positives
        for o in &mut obs {
            o.is_bugfix = true;
        }
        let expired = RepoDecisionContext {
            is_expired: true,
            ..valid_ctx()
        };
        let out2 = calibrate_local_model(&obs, expired).expect("expired fallback");
        assert!(matches!(
            out2,
            CalibrationOutcome::Prior {
                reason: PriorFallbackReason::ExpiredSnapshot,
                ..
            }
        ));
    }

    #[test]
    fn recall_at_20pct_loc_is_order_independent_and_drops_nan() {
        let a = vec![
            (1.0, 200, false),
            (1.0, 50, true),
            (f64::NAN, 10, true),
            (0.2, 250, false),
        ];
        let b = vec![
            (0.2, 250, false),
            (1.0, 50, true),
            (1.0, 200, false),
            (f64::NAN, 10, true),
        ];
        // Tied score 1.0 breaks by LOC ascending (50 before 200); NaN dropped -> 1 of 1 valid bug found
        assert!((recall_at_20pct_loc(&a) - 1.0).abs() < 1e-12);
        assert!((recall_at_20pct_loc(&a) - recall_at_20pct_loc(&b)).abs() < 1e-12);
    }

    fn next_unit(state: &mut u64) -> f64 {
        *state ^= *state << 13;
        *state ^= *state >> 7;
        *state ^= *state << 17;
        ((*state >> 11) as f64) / ((1u64 << 53) as f64)
    }

    fn noisy_temporal_split() -> (Vec<LabeledObservation>, Vec<LabeledObservation>) {
        let mut rng = 0x5EED_CAFE_1234_5678u64;
        let obs: Vec<LabeledObservation> = (0..240)
            .map(|i| {
                let drift = (i as f64) * 0.002;
                let rc = (next_unit(&mut rng).powi(2) * 8.0 + drift).min(10.0);
                let br = (next_unit(&mut rng).powi(3) * 15.0 + drift).min(20.0);
                let cd = (next_unit(&mut rng).powi(2) * 30.0).min(50.0);
                let noise = (next_unit(&mut rng) - 0.5) * 0.8;
                let true_logit =
                    -3.0 - 0.8 * rc.ln_1p() + 2.4 * br.ln_1p() + 0.9 * cd.ln_1p() + noise;
                let is_bug = next_unit(&mut rng) < deterministic_sigmoid(true_logit);
                let loc = 50 + ((next_unit(&mut rng) * 1450.0) as usize);
                LabeledObservation {
                    features: DecisionFeatures {
                        relative_churn: rc,
                        bug_recency: br,
                        complexity_density: cd,
                    },
                    loc,
                    is_bugfix: is_bug,
                }
            })
            .collect();
        (obs[..168].to_vec(), obs[168..].to_vec())
    }

    fn log_loss_and_brier(
        model: &EmbeddedLogisticModel,
        test: &[LabeledObservation],
    ) -> (f64, f64) {
        let (ll, brier) = test.iter().fold((0.0, 0.0), |(la, ba), o| {
            let d = infer_decision(model, o.features).expect("finite");
            let p = f64::from(d.probability).clamp(1e-7, 1.0 - 1e-7);
            let y = if o.is_bugfix { 1.0 } else { 0.0 };
            (
                la - (y * p.ln() + (1.0 - y) * (1.0 - p).ln()),
                ba + (p - y).powi(2),
            )
        });
        let n = test.len().max(1) as f64;
        (ll / n, brier / n)
    }

    #[test]
    fn monotonicity_bounds_and_additivity_hold_across_seeded_inputs() {
        let model = load_baked_prior().expect("prior");
        let mut rng = 0xA1B2_C3D4_E5F6_0708u64;
        for _ in 0..100 {
            let base = DecisionFeatures {
                relative_churn: next_unit(&mut rng) * 8.0,
                bug_recency: next_unit(&mut rng) * 16.0,
                complexity_density: next_unit(&mut rng) * 40.0,
            };
            let d0 = infer_decision(&model, base).expect("finite");
            assert!((0.0..=1.0).contains(&d0.probability) && d0.probability_bps <= 10_000);
            let sum_d: f64 = d0.contributions.iter().map(|c| c.log_odds_delta).sum();
            assert!(((d0.intercept + sum_d) - d0.logit).abs() < 1e-12);
            let bumped = DecisionFeatures {
                bug_recency: (base.bug_recency + 1.0).min(20.0),
                ..base
            };
            assert!(infer_decision(&model, bumped).expect("finite").logit >= d0.logit);
        }
    }

    #[test]
    fn local_aprender_calibration_beats_baseline_on_temporal_split() {
        let (train, test) = noisy_temporal_split();
        let t0 = std::time::Instant::now();
        let outcome = calibrate_local_model(&train, valid_ctx()).expect("calibrate");
        assert!(t0.elapsed().as_millis() < 2000, "exceeded 2s budget");
        assert!(
            matches!(outcome, CalibrationOutcome::Calibrated(_)),
            "expected Calibrated outcome"
        );
        let calibrated = outcome.into_model();
        assert!(calibrated.provenance.starts_with("local_aprender_lr_"));

        let (ll, brier) = log_loss_and_brier(&calibrated, &test);
        let (ll_prior, _) = log_loss_and_brier(&load_baked_prior().expect("prior"), &test);
        assert!(
            ll < 0.55 && brier < 0.20,
            "poor calibration: ll={ll}, brier={brier}"
        );
        assert!(
            ll < ll_prior,
            "calibrated ll ({ll}) must beat prior ({ll_prior})"
        );

        let score_model: Vec<(f64, usize, bool)> = test
            .iter()
            .map(|o| {
                (
                    infer_decision(&calibrated, o.features)
                        .expect("finite")
                        .logit,
                    o.loc,
                    o.is_bugfix,
                )
            })
            .collect();
        let score_churn: Vec<(f64, usize, bool)> = test
            .iter()
            .map(|o| (o.features.relative_churn, o.loc, o.is_bugfix))
            .collect();
        let r_model = recall_at_20pct_loc(&score_model);
        let r_churn = recall_at_20pct_loc(&score_churn);
        assert!(
            r_model >= r_churn + 0.05,
            "calibrated recall@20%LOC ({r_model}) must beat churn ({r_churn}) by >=0.05"
        );
    }
}
