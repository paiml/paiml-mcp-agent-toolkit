#![cfg_attr(coverage_nightly, coverage(off))]
//! Embedded Hybrid `aprender::classification::LogisticRegression` Decision Model (#2599)
//!
//! Contract: `contracts/ml-decision-model-v1.yaml`.
//! - `< 2 KB` baked JSON prior (`BAKED_PRIOR_JSON`) calibrated on 3 winsorized
//!   `log1p` features: `(relative_churn, bug_recency, complexity_density)`.
//! - Optional `< 2s` local calibration via `aprender::classification::LogisticRegression`
//!   when `commits >= 100 && strict_fix_commits >= 25` (fable52 Guardrail #7).
//! - Pure-Rust deterministic sigmoid returning both `probability: f32` (preserving
//!   `HIGH_RISK_PROBABILITY = 0.6`) and `probability_bps: u16` (`0..=10000`).
//! - Exact additive log-odds explainability (`intercept + sum(contributions) == logit`).
//! - Returns `None` (JSON `null`, per #657) on shallow, non-git, or expired inputs.

use anyhow::{anyhow, Result};
use aprender::classification::LogisticRegression;
use aprender::primitives::Matrix;
use serde::{Deserialize, Serialize};

/// Preserved high-risk threshold for compatibility with existing defect prediction consumers.
pub const HIGH_RISK_PROBABILITY: f32 = 0.6;
/// Minimum total commits required to trigger local repo calibration.
pub const MIN_CALIBRATION_COMMITS: usize = 100;
/// Minimum strict bugfix commits required to trigger local repo calibration.
pub const MIN_CALIBRATION_FIX_COMMITS: usize = 25;
/// Winsorization caps for `(relative_churn, bug_recency, complexity_density)`.
pub const FEATURE_CAPS: [f64; 3] = [10.0, 20.0, 50.0];

/// Baked `< 2 KB` prior artifact (schema v1, 3 winsorized `log1p` features).
pub const BAKED_PRIOR_JSON: &str = r#"{
  "schema_version": 1,
  "model_family": "aprender::classification::LogisticRegression",
  "features": ["relative_churn", "bug_recency", "complexity_density"],
  "weights": [0.95, 1.35, 0.45],
  "intercept": -2.15,
  "provenance": "baked_prior_v1_kamei13_graves00"
}"#;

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

/// Load the baked `< 2 KB` prior model.
pub fn load_baked_prior() -> Result<EmbeddedLogisticModel> {
    if BAKED_PRIOR_JSON.len() >= 2048 {
        return Err(anyhow!(
            "Baked prior exceeds 2048-byte budget ({} bytes)",
            BAKED_PRIOR_JSON.len()
        ));
    }
    serde_json::from_str(BAKED_PRIOR_JSON)
        .map_err(|e| anyhow!("Failed to parse baked prior JSON: {e}"))
}

/// Winsorize and `log1p`-transform the 3 raw features.
#[must_use]
pub fn transform_features(f: DecisionFeatures) -> [f64; 3] {
    let raw = [f.relative_churn, f.bug_recency, f.complexity_density];
    [
        raw[0].clamp(0.0, FEATURE_CAPS[0]).ln_1p(),
        raw[1].clamp(0.0, FEATURE_CAPS[1]).ln_1p(),
        raw[2].clamp(0.0, FEATURE_CAPS[2]).ln_1p(),
    ]
}

/// Pure-Rust deterministic sigmoid (`1 / (1 + exp(-z))`), clamped to `[0.0, 1.0]`.
#[must_use]
pub fn deterministic_sigmoid(z: f64) -> f64 {
    if !z.is_finite() {
        return 0.5;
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
/// shallow, non-git, empty, or expired repository contexts (`#657`).
#[must_use]
pub fn decide_with_context(
    model: &EmbeddedLogisticModel,
    features: DecisionFeatures,
    ctx: RepoDecisionContext,
) -> Option<DefectRiskDecision> {
    if !ctx.is_git_repo || ctx.is_shallow || ctx.commit_count == 0 || ctx.is_expired {
        return None;
    }
    Some(infer_decision(model, features))
}

/// Pure deterministic inference with exact additive log-odds explanations.
#[must_use]
pub fn infer_decision(
    model: &EmbeddedLogisticModel,
    features: DecisionFeatures,
) -> DefectRiskDecision {
    let raw = [
        features.relative_churn,
        features.bug_recency,
        features.complexity_density,
    ];
    let x = transform_features(features);
    let d0 = model.weights[0] * x[0];
    let d1 = model.weights[1] * x[1];
    let d2 = model.weights[2] * x[2];
    let logit = model.intercept + d0 + d1 + d2;
    let prob64 = deterministic_sigmoid(logit).clamp(0.0, 1.0);
    let probability = prob64 as f32;
    let probability_bps = (prob64 * 10_000.0).round().clamp(0.0, 10_000.0) as u16;

    DefectRiskDecision {
        probability,
        probability_bps,
        high_risk: probability >= HIGH_RISK_PROBABILITY,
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
    }
}

fn meets_calibration_gate(ctx: RepoDecisionContext, n: usize) -> bool {
    ctx.is_git_repo
        && !ctx.is_shallow
        && ctx.commit_count >= MIN_CALIBRATION_COMMITS
        && ctx.strict_fix_commits >= MIN_CALIBRATION_FIX_COMMITS
        && n >= MIN_CALIBRATION_FIX_COMMITS
}

fn encode_observations(observations: &[LabeledObservation]) -> (Vec<f32>, Vec<usize>) {
    let mut flat = Vec::with_capacity(observations.len() * 3);
    let mut labels = Vec::with_capacity(observations.len());
    for obs in observations {
        let t = transform_features(obs.features);
        flat.extend_from_slice(&[t[0] as f32, t[1] as f32, t[2] as f32]);
        labels.push(usize::from(obs.is_bugfix));
    }
    (flat, labels)
}

/// Locally calibrate an `aprender::classification::LogisticRegression` model on
/// `<= 3` winsorized `log1p` features when `ctx` meets the `(>=100 commits, >=25 fixes)` gate.
pub fn calibrate_local_model(
    observations: &[LabeledObservation],
    ctx: RepoDecisionContext,
) -> Result<EmbeddedLogisticModel> {
    let n = observations.len();
    if !meets_calibration_gate(ctx, n) {
        return load_baked_prior();
    }
    let (flat, labels) = encode_observations(observations);
    if !labels.contains(&1) || !labels.contains(&0) {
        return load_baked_prior();
    }

    let x = Matrix::from_vec(n, 3, flat)
        .map_err(|e| anyhow!("Failed to construct calibration Matrix: {e}"))?;
    let mut lr = LogisticRegression::new()
        .with_learning_rate(0.15)
        .with_max_iter(400)
        .with_l2_penalty(0.05);
    lr.fit(&x, &labels)
        .map_err(|e| anyhow!("aprender LogisticRegression fit failed: {e}"))?;
    let [w0, w1, w2] = lr.coefficients().as_slice() else {
        return load_baked_prior();
    };
    Ok(EmbeddedLogisticModel {
        schema_version: 1,
        model_family: "aprender::classification::LogisticRegression".to_string(),
        features: [
            "relative_churn".to_string(),
            "bug_recency".to_string(),
            "complexity_density".to_string(),
        ],
        weights: [f64::from(*w0), f64::from(*w1), f64::from(*w2)],
        intercept: f64::from(lr.intercept()),
        provenance: format!("local_aprender_lr_n{n}"),
    })
}

fn count_bugs_within_budget(ranked: &[(f64, usize, bool)], budget: usize) -> usize {
    let mut spent = 0usize;
    let mut found = 0usize;
    for &(_, loc, is_bug) in ranked {
        let cost = loc.max(1);
        if spent > 0 && spent + cost > budget {
            break;
        }
        spent += cost;
        found += usize::from(is_bug);
        if spent >= budget {
            break;
        }
    }
    found
}

/// Compute effort-aware `Popt@20%LOC` (proportion of defects found in top 20% inspected LOC).
#[must_use]
pub fn compute_popt_at_20_loc(scored: &[(f64, usize, bool)]) -> f64 {
    let total_loc: usize = scored.iter().map(|(_, loc, _)| (*loc).max(1)).sum();
    let total_bugs: usize = scored.iter().filter(|(_, _, b)| *b).count();
    if total_loc == 0 || total_bugs == 0 {
        return 0.0;
    }
    let budget = ((total_loc as f64) * 0.20).ceil() as usize;
    let mut ranked = scored.to_vec();
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
    count_bugs_within_budget(&ranked, budget) as f64 / total_bugs as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baked_prior_is_small_deterministic_and_additive() {
        assert!(BAKED_PRIOR_JSON.len() < 2048);
        let model = load_baked_prior().expect("valid baked prior");
        let f = DecisionFeatures {
            relative_churn: 2.5,
            bug_recency: 3.0,
            complexity_density: 4.0,
        };
        let a = infer_decision(&model, f);
        let b = infer_decision(&model, f);
        assert_eq!(a.probability_bps, b.probability_bps);
        let sum_delta: f64 = a.contributions.iter().map(|c| c.log_odds_delta).sum();
        assert!(((a.intercept + sum_delta) - a.logit).abs() < 1e-9);

        let shallow_ctx = RepoDecisionContext {
            is_git_repo: true,
            is_shallow: true,
            commit_count: 500,
            strict_fix_commits: 50,
            is_expired: false,
        };
        assert!(decide_with_context(&model, f, shallow_ctx).is_none());
    }

    #[test]
    fn local_aprender_calibration_beats_baseline_on_temporal_split() {
        // Synthetic temporal dataset where bug_recency + complexity_density drive bugs
        // while high relative_churn alone is benign formatting churn.
        let mut train = Vec::new();
        let mut test = Vec::new();
        for i in 0..160 {
            let is_bug = i % 4 == 0;
            let obs = LabeledObservation {
                features: DecisionFeatures {
                    relative_churn: if is_bug { 0.8 } else { 4.5 },
                    bug_recency: if is_bug { 5.0 } else { 0.1 },
                    complexity_density: if is_bug { 12.0 } else { 1.0 },
                },
                loc: 100,
                is_bugfix: is_bug,
            };
            if i < 120 {
                train.push(obs);
            } else {
                test.push(obs);
            }
        }
        let ctx = RepoDecisionContext {
            is_git_repo: true,
            is_shallow: false,
            commit_count: 160,
            strict_fix_commits: 40,
            is_expired: false,
        };
        let calibrated = calibrate_local_model(&train, ctx).expect("calibrate");
        assert!(calibrated.provenance.starts_with("local_aprender_lr_"));

        let model_scored: Vec<(f64, usize, bool)> = test
            .iter()
            .map(|o| {
                let d = infer_decision(&calibrated, o.features);
                (f64::from(d.probability), o.loc, o.is_bugfix)
            })
            .collect();
        let churn_baseline: Vec<(f64, usize, bool)> = test
            .iter()
            .map(|o| (o.features.relative_churn, o.loc, o.is_bugfix))
            .collect();

        let popt_model = compute_popt_at_20_loc(&model_scored);
        let popt_churn = compute_popt_at_20_loc(&churn_baseline);
        assert!(
            popt_model > popt_churn,
            "calibrated Popt@20%LOC ({popt_model}) must beat churn baseline ({popt_churn})"
        );
    }
}
