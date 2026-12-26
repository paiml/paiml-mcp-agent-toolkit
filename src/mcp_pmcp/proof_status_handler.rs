//! MCP `proof_status` tool handler (GH #2109, #2457).
//!
//! Delegates to `pv proof-status --format json` without re-implementing the
//! verification ladder. When `pv` is unavailable, times out, returns non-zero,
//! or omits a contract's `proof_level`, returns an explicit `not_measured`
//! payload (never fabricating a ladder level).

use crate::mcp_pmcp::tool_schemas::build_tool_info;
use crate::utils::bounded_command::run_with_timeout;
use async_trait::async_trait;
use pmcp::types::ToolInfo;
use pmcp::{Error, RequestHandlerExtra, Result, ToolHandler};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

const PROOF_STATUS_DESC: &str = "Report contract verification ladder level (L1-L5) and proof status via `pv proof-status --format json`. Returns explicit `not_measured` when `pv` is unavailable; never fabricates a level.";
const PV_TIMEOUT: Duration = Duration::from_secs(30);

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

fn extract_contract_payload(contracts: &[Value], target: &str) -> Value {
    let wanted = target.trim_end_matches(".yaml");
    let found = contracts.iter().find(|c| {
        c.get("stem")
            .and_then(Value::as_str)
            .is_some_and(|s| s == wanted)
    });
    let Some(entry) = found else {
        return not_measured_payload(
            &format!("contract `{wanted}` not found in `pv proof-status` output"),
            Some(wanted),
        );
    };
    let Some(level) = entry.get("proof_level").filter(|v| !v.is_null()) else {
        return not_measured_payload(
            &format!("contract `{wanted}` has no `proof_level` in `pv proof-status` output"),
            Some(wanted),
        );
    };
    json!({
        "status": "measured",
        "contract": wanted,
        "level": level,
        "entry": entry,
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
        return extract_contract_payload(contracts, target);
    }
    json!({
        "status": "measured",
        "contract_count": contracts.len(),
        "contracts": contracts,
    })
}

fn proof_status_command(pv_bin: &str, contracts_dir: &Path) -> Command {
    let mut cmd = Command::new(pv_bin);
    cmd.args(["proof-status", "--format", "json"]);
    let binding = contracts_dir.join("binding.yaml");
    if binding.is_file() {
        cmd.arg("--binding").arg(&binding);
    }
    cmd.arg(contracts_dir);
    cmd
}

fn invoke_pv_proof_status_with_timeout(
    pv_bin: &str,
    root: &Path,
    contract: Option<&str>,
    timeout: Duration,
) -> Value {
    let contracts_dir = root.join("contracts");
    if !contracts_dir.is_dir() {
        return not_measured_payload("contracts/ directory not found", contract);
    }
    let reason = match run_with_timeout(&mut proof_status_command(pv_bin, &contracts_dir), timeout)
    {
        Err(e) => format!("`{pv_bin}` unavailable: {e}"),
        Ok(None) => format!(
            "`{pv_bin} proof-status` timed out after {}ms",
            timeout.as_millis()
        ),
        Ok(Some(output)) if !output.status.success() => format!(
            "`{pv_bin} proof-status` exited non-zero: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ),
        Ok(Some(output)) => {
            return parse_pv_proof_status(&String::from_utf8_lossy(&output.stdout), contract)
        }
    };
    not_measured_payload(&reason, contract)
}

#[async_trait]
impl ToolHandler for ProofStatusTool {
    #[cfg_attr(coverage_nightly, coverage(off))]
    async fn handle(&self, args: Value, _extra: RequestHandlerExtra) -> Result<Value> {
        let params: ProofStatusArgs = serde_json::from_value(args)
            .map_err(|e| Error::validation(format!("Invalid arguments: {e}")))?;
        let root = crate::mcp_pmcp::tool_schemas::resolve_existing_root(&params.project_path)?;
        let contract = params.contract.clone();
        let payload = tokio::task::spawn_blocking(move || {
            invoke_pv_proof_status_with_timeout("pv", &root, contract.as_deref(), PV_TIMEOUT)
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
                        "description": "Name of one contract to inspect, such as pmat-core (default: all contracts)"
                    }
                }
            }),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absent_pv_returns_explicit_not_measured_never_a_level() {
        let tmp = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(tmp.path().join("contracts")).expect("contracts dir");
        let payload = invoke_pv_proof_status_with_timeout(
            "definitely-nonexistent-pv-binary-xyz",
            tmp.path(),
            Some("pmat-core"),
            PV_TIMEOUT,
        );
        assert_eq!(payload["status"], "not_measured");
        assert!(payload["level"].is_null());
    }

    #[test]
    fn parse_pv_json_extracts_exact_level_for_contract() {
        let sample = r#"{"contracts":[{"stem":"pmat-core","proof_level":"L3","equations":5}]}"#;
        let payload = parse_pv_proof_status(sample, Some("pmat-core.yaml"));
        assert_eq!(payload["status"], "measured");
        assert_eq!(payload["level"], "L3");
        assert_eq!(payload["contract"], "pmat-core");
    }

    #[test]
    fn parse_pv_json_handles_all_error_and_summary_branches() {
        let invalid = parse_pv_proof_status("not json", None);
        assert_eq!(invalid["status"], "not_measured");

        let missing_array = parse_pv_proof_status(r#"{"ok":true}"#, None);
        assert_eq!(missing_array["status"], "not_measured");

        let missing_contract = parse_pv_proof_status(
            r#"{"contracts":[{"stem":"other","proof_level":"L2"}]}"#,
            Some("pmat-core"),
        );
        assert_eq!(missing_contract["status"], "not_measured");

        let null_level =
            parse_pv_proof_status(r#"{"contracts":[{"stem":"pmat-core"}]}"#, Some("pmat-core"));
        assert_eq!(null_level["status"], "not_measured");
        assert!(null_level["level"].is_null());

        let summary = parse_pv_proof_status(
            r#"{"contracts":[{"stem":"a","proof_level":"L1"},{"stem":"b","proof_level":"L4"}]}"#,
            None,
        );
        assert_eq!(summary["status"], "measured");
        assert_eq!(summary["contract_count"], 2);
    }

    /// What the tool answers when `pv` is this shell script.
    #[cfg(unix)]
    fn with_fake_pv(script: &str, timeout: Duration) -> Value {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(tmp.path().join("contracts")).expect("contracts dir");
        let fake_pv = tmp.path().join("fake-pv.sh");
        std::fs::write(&fake_pv, format!("#!/bin/sh\n{script}\n")).expect("write fake pv");
        std::fs::set_permissions(&fake_pv, std::fs::Permissions::from_mode(0o755))
            .expect("chmod fake pv");
        let pv = fake_pv.to_str().expect("utf8 path");
        invoke_pv_proof_status_with_timeout(pv, tmp.path(), Some("pmat-core"), timeout)
    }

    /// 200 KB: far more than a pipe holds, as in a project with many contracts.
    #[cfg(unix)]
    #[test]
    fn a_long_answer_of_pv_is_read_whole() {
        let script = r#"printf '{"contracts":[{"stem":"pmat-core","proof_level":"L4","pad":"'
head -c 200000 /dev/zero | tr '\0' x
printf '"}]}'"#;
        let payload = with_fake_pv(script, Duration::from_secs(10));
        assert_eq!(payload["status"], "measured", "{}", payload["reason"]);
        assert_eq!(payload["level"], "L4");
    }

    #[cfg(unix)]
    #[test]
    fn hung_pv_process_times_out_and_returns_not_measured() {
        let payload = with_fake_pv("sleep 5", Duration::from_millis(50));
        assert_eq!(payload["status"], "not_measured");
        assert!(payload["level"].is_null());
        assert!(
            payload["reason"]
                .as_str()
                .is_some_and(|r| r.contains("timed out")),
            "expected timeout reason, got: {payload}"
        );
    }
}
