//! Canonical deterministic receipt and anti-vacuity gate for `pmat showcase` (#2631).
//!
//! Wall-clock timings live strictly outside `ShowcaseReceipt` so two runs on the
//! same repository HEAD SHA produce byte-identical canonical JSON receipts.

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

/// Schema version for `showcase-receipt.json`.
pub const SHOWCASE_SCHEMA_VERSION: u32 = 1;

/// Minimum number of core stages that must be `Measured` for the showcase to pass.
pub const MIN_MEASURED_CORE_STAGES: usize = 3;

/// Ordered stage identifiers (BTreeMap key order is deterministic).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageId {
    GraphViz,
    RagQuery,
    WasmBudgets,
    PvComply,
    McpParity,
    Falsify,
}

impl StageId {
    /// The 5 core stages evaluated by the anti-vacuity floor.
    pub const CORE: [StageId; 5] = [
        StageId::GraphViz,
        StageId::RagQuery,
        StageId::WasmBudgets,
        StageId::PvComply,
        StageId::McpParity,
    ];

    /// Stable wire name for CLI, Markdown, HTML, and JSON projections.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::GraphViz => "graph_viz",
            Self::RagQuery => "rag_query",
            Self::WasmBudgets => "wasm_budgets",
            Self::PvComply => "pv_comply",
            Self::McpParity => "mcp_parity",
            Self::Falsify => "falsify",
        }
    }

    /// True if this stage counts toward the 5-stage core anti-vacuity floor.
    #[must_use]
    pub const fn is_core(self) -> bool {
        !matches!(self, Self::Falsify)
    }
}

/// Measurement status for a single showcase stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageStatus {
    Measured,
    NotMeasured,
    Failed,
}

impl StageStatus {
    /// Stable lowercase label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Measured => "measured",
            Self::NotMeasured => "not_measured",
            Self::Failed => "failed",
        }
    }
}

/// Deterministic output for a single showcase stage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageResult {
    pub status: StageStatus,
    pub summary: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub metrics: BTreeMap<String, serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_kind: Option<String>,
}

impl StageResult {
    /// Construct a `Measured` stage result.
    #[must_use]
    pub fn measured(
        summary: impl Into<String>,
        metrics: BTreeMap<String, serde_json::Value>,
    ) -> Self {
        Self {
            status: StageStatus::Measured,
            summary: summary.into(),
            metrics,
            reason: None,
            artifact_kind: None,
        }
    }

    /// Construct a `NotMeasured` stage result with an explicit machine-readable reason.
    #[must_use]
    pub fn not_measured(summary: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            status: StageStatus::NotMeasured,
            summary: summary.into(),
            metrics: BTreeMap::new(),
            reason: Some(reason.into()),
            artifact_kind: None,
        }
    }

    /// Construct a `Failed` stage result with an explicit failure reason.
    #[must_use]
    pub fn failed(summary: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            status: StageStatus::Failed,
            summary: summary.into(),
            metrics: BTreeMap::new(),
            reason: Some(reason.into()),
            artifact_kind: None,
        }
    }
}

/// External binary provenance recorded in the canonical receipt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolVersion {
    pub status: StageStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Canonical deterministic receipt body (strictly free of wall-clock timings).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShowcaseReceipt {
    pub schema_version: u32,
    pub repo_head_sha: String,
    pub target_name: String,
    pub stages: BTreeMap<StageId, StageResult>,
    pub external_tools: BTreeMap<String, ToolVersion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graph_terminal: Option<String>,
}

/// Separate wall-clock timings block stored outside the canonical hashed body.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ShowcaseTimings {
    pub total_ms: u64,
    pub per_stage_ms: BTreeMap<StageId, u64>,
}

/// Complete JSON envelope written to `showcase-receipt.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShowcaseBundle {
    pub receipt: ShowcaseReceipt,
    pub canonical_sha256: String,
    pub timings: ShowcaseTimings,
}

/// Serialize `ShowcaseReceipt` into canonical pretty-printed UTF-8 JSON bytes.
///
/// Bound to `contracts/repo-showcase-v1.yaml::deterministic_receipt_canonicalization`.
#[provable_contracts_macros::contract(
    "repo-showcase-v1.yaml",
    equation = "deterministic_receipt_canonicalization"
)]
pub fn canonical_receipt_bytes(receipt: &ShowcaseReceipt) -> Result<Vec<u8>> {
    let json = serde_json::to_vec_pretty(receipt)?;
    Ok(json)
}

/// Compute the hex-encoded SHA-256 digest of the canonical receipt bytes.
pub fn canonical_receipt_sha256(receipt: &ShowcaseReceipt) -> Result<String> {
    let bytes = canonical_receipt_bytes(receipt)?;
    let digest = Sha256::digest(&bytes);
    let mut hex = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    Ok(hex)
}

/// Summary counts over the 5 core stages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GateSummary {
    pub measured: usize,
    pub not_measured: usize,
    pub failed: usize,
}

/// Count statuses across the 5 core stages (plus any failed opt-in stage).
#[must_use]
pub fn summarize_core_stages(receipt: &ShowcaseReceipt) -> GateSummary {
    let mut measured = 0usize;
    let mut not_measured = 0usize;
    let mut failed = 0usize;
    for stage in StageId::CORE {
        match receipt.stages.get(&stage).map(|r| r.status) {
            Some(StageStatus::Measured) => measured += 1,
            Some(StageStatus::NotMeasured) | None => not_measured += 1,
            Some(StageStatus::Failed) => failed += 1,
        }
    }
    if receipt
        .stages
        .get(&StageId::Falsify)
        .is_some_and(|r| r.status == StageStatus::Failed)
    {
        failed += 1;
    }
    GateSummary {
        measured,
        not_measured,
        failed,
    }
}

/// Enforce the anti-vacuity floor on `ShowcaseReceipt`.
///
/// Bound to `contracts/repo-showcase-v1.yaml::anti_vacuity_stage_floor`.
#[provable_contracts_macros::contract(
    "repo-showcase-v1.yaml",
    equation = "anti_vacuity_stage_floor"
)]
pub fn evaluate_showcase_gate(receipt: &ShowcaseReceipt, strict_all: bool) -> Result<GateSummary> {
    let summary = summarize_core_stages(receipt);
    if summary.failed > 0 {
        bail!(
            "showcase gate failed: {} stage(s) failed (measured={}, not_measured={})",
            summary.failed,
            summary.measured,
            summary.not_measured
        );
    }
    if summary.measured < MIN_MEASURED_CORE_STAGES {
        bail!(
            "showcase anti-vacuity gate failed: only {}/{} core stages measured (minimum {})",
            summary.measured,
            StageId::CORE.len(),
            MIN_MEASURED_CORE_STAGES
        );
    }
    if strict_all && summary.not_measured > 0 {
        bail!(
            "showcase --strict-all gate failed: {} core stage(s) not_measured",
            summary.not_measured
        );
    }
    Ok(summary)
}
