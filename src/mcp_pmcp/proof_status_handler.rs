#![cfg_attr(coverage_nightly, coverage(off))]
//! MCP `proof_status` tool handler (GH #2109).
//!
//! Delegates to `pv proof-status --format json` without re-implementing the
//! verification ladder. When `pv` is unavailable or returns non-zero, returns
//! an explicit `not_measured` payload (never fabricating a ladder level).

use crate::mcp_pmcp::tool_schemas::build_tool_info;
use async_trait::async_trait;
use pmcp::types::ToolInfo;
use pmcp::{Error, RequestHandlerExtra, Result, ToolHandler};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;

const PROOF_STATUS_DESC: &str = "Report contract verification ladder level (L1-L5) and proof status via `pv proof-status --format json`. Returns explicit `not_measured` when `pv` is unavailable; never fabricates a level.";

#[derive(Debug, Deserialize)]
struct ProofStatusArgs {
    #[serde(default = "default_project_path")]
    project_path: String,
    #[serde(default)]
    contract: Option<String>,
}

fn default_project_path() -> String {
    ".".to_string()
}

/// MCP tool handler exposing `pv proof-status --format json` (#2109).
pub struct ProofStatusTool;

impl ProofStatusTool {
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl Default for ProofStatusTool {
    fn default() -> Self {
        Self::new()
    }
}

fn not_measured_payload(reason: &str, contract: Option<&str>) -> Value {
    json!({
        "status": "not_measured",
        "level": Value::Null,
        "contract": contract,
        "reason": reason,
    })
}

fn parse_pv_proof_status(raw_json: &str, contract: Option<&str>) -> Value {
    let Ok(parsed) = serde_json::from_str::<Value>(raw_json) else {
        return not_measured_payload(
            "invalid JSON from `pv proof-status --format json`",
            contract,
        );
    };
    let Some(contracts) = parsed.get("contracts").and_then(Value::as_array) else {
        return not_measured_payload(
            "`pv proof-status` output missing `contracts` array",
            contract,
        );
    };
    if let Some(target) = contract {
        let wanted = target.trim_end_matches(".yaml");
        let found = contracts.iter().find(|c| {
            c.get("stem")
                .and_then(Value::as_str)
                .is_some_and(|s| s == wanted)
        });
        return match found {
            Some(entry) => json!({
                "status": "measured",
                "contract": wanted,
                "level": entry.get("proof_level").cloned().unwrap_or(Value::Null),
                "entry": entry,
            }),
            None => not_measured_payload(
                &format!("contract `{wanted}` not found in `pv proof-status` output"),
                Some(wanted),
            ),
        };
    }
    json!({
        "status": "measured",
        "contract_count": contracts.len(),
        "contracts": contracts,
    })
}

fn invoke_pv_proof_status(pv_bin: &str, root: &Path, contract: Option<&str>) -> Value {
    let contracts_dir = root.join("contracts");
    if !contracts_dir.is_dir() {
        return not_measured_payload("contracts/ directory not found", contract);
    }
    let mut cmd = Command::new(pv_bin);
    cmd.args(["proof-status", "--format", "json"]);
    let binding = contracts_dir.join("binding.yaml");
    if binding.is_file() {
        cmd.arg("--binding").arg(&binding);
    }
    cmd.arg(&contracts_dir);
    let output = match cmd.output() {
        Ok(out) => out,
        Err(e) => return not_measured_payload(&format!("`{pv_bin}` unavailable: {e}"), contract),
    };
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return not_measured_payload(
            &format!("`{pv_bin} proof-status` exited non-zero: {}", stderr.trim()),
            contract,
        );
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_pv_proof_status(&stdout, contract)
}

#[async_trait]
impl ToolHandler for ProofStatusTool {
    async fn handle(&self, args: Value, _extra: RequestHandlerExtra) -> Result<Value> {
        let params: ProofStatusArgs = serde_json::from_value(args)
            .map_err(|e| Error::validation(format!("Invalid arguments: {e}")))?;
        let root = crate::mcp_pmcp::tool_schemas::resolve_existing_root(&params.project_path)?;
        let contract = params.contract.clone();
        let payload = tokio::task::spawn_blocking(move || {
            invoke_pv_proof_status("pv", &root, contract.as_deref())
        })
        .await
        .map_err(|e| Error::internal(format!("proof_status worker failed: {e}")))?;
        Ok(payload)
    }

    fn metadata(&self) -> Option<ToolInfo> {
        Some(build_tool_info(
            "proof_status",
            PROOF_STATUS_DESC,
            json!({
                "type": "object",
                "properties": {
                    "project_path": {
                        "type": "string",
                        "description": "Path to repository containing contracts/ (default: '.')"
                    },
                    "contract": {
                        "type": "string",
                        "description": "Optional contract stem (e.g. 'pmat-core') to inspect"
                    }
                }
            }),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn parse_pv_json_extracts_exact_level_for_contract() {
        let raw = r#"{"schema_version":"1.0.0","contracts":[{"stem":"pmat-core","proof_level":"L3","obligations":5}]}"#;
        let out = parse_pv_proof_status(raw, Some("pmat-core.yaml"));
        assert_eq!(out["status"], "measured");
        assert_eq!(out["level"], "L3");
    }

    #[test]
    fn absent_pv_returns_explicit_not_measured_never_a_level() {
        let dir = TempDir::new().expect("tempdir");
        std::fs::create_dir_all(dir.path().join("contracts")).expect("mkdir contracts");
        let out =
            invoke_pv_proof_status("nonexistent-pv-binary-xyz", dir.path(), Some("pmat-core"));
        assert_eq!(out["status"], "not_measured");
        assert!(out["level"].is_null());
    }
}
