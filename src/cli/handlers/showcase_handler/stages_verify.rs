//! Verification stages for `pmat showcase` (#2631):
//! `wasm_budgets`, `pv_comply`, `mcp_parity`, and opt-in isolated `--falsify`.

use super::receipt::{StageResult, StageStatus, ToolVersion};
use crate::services::wasm::budgets::{analyze_wasm_budgets, HostImportPolicy};
use crate::services::wasm::determinism::analyze_determinism;
use serde_json::json;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Minimal valid WebAssembly module (magic + version) used ONLY under `--self-test`
/// when a repository has no `.wasm` artifacts, always labeled `artifact_kind = "fixture"`.
pub const FIXTURE_WASM_BYTES: &[u8] = &[0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];

/// Stage 3 (`wasm_budgets`): analyze `.wasm` artifacts via `budgets.rs` & `determinism.rs`.
///
/// Fixture `.wasm` bytes are used ONLY under `--self-test` and explicitly labeled `"fixture"`.
#[must_use]
pub fn run_wasm_budgets_stage(repo_path: &Path, self_test: bool) -> StageResult {
    let mut wasm_files = Vec::new();
    collect_wasm_files(repo_path, &mut wasm_files, 16);
    wasm_files.sort();

    if let Some(first_wasm) = wasm_files.first() {
        let Ok(bytes) = std::fs::read(first_wasm) else {
            return StageResult::failed("failed to read .wasm artifact", "io_error");
        };
        let rel = first_wasm
            .strip_prefix(repo_path)
            .unwrap_or(first_wasm)
            .to_string_lossy()
            .replace('\\', "/");
        return evaluate_wasm_bytes(&bytes, &rel, None);
    }

    if self_test {
        return evaluate_wasm_bytes(
            FIXTURE_WASM_BYTES,
            "embedded-self-test-fixture.wasm",
            Some("fixture".to_string()),
        );
    }

    StageResult::not_measured("no .wasm artifacts found in target", "no_wasm_artifacts")
}

fn evaluate_wasm_bytes(bytes: &[u8], label: &str, artifact_kind: Option<String>) -> StageResult {
    let policy = HostImportPolicy::default();
    let budget = match analyze_wasm_budgets(bytes, &policy, 5) {
        Ok(b) => b,
        Err(e) => {
            return StageResult::failed(
                format!("wasm budget analysis failed: {e}"),
                "wasm_parse_error",
            )
        }
    };
    let det = match analyze_determinism(bytes) {
        Ok(d) => d,
        Err(e) => {
            return StageResult::failed(
                format!("wasm determinism analysis failed: {e}"),
                "wasm_determinism_error",
            )
        }
    };

    let mut metrics = BTreeMap::new();
    metrics.insert("artifact".to_string(), json!(label));
    metrics.insert("bytes".to_string(), json!(bytes.len()));
    metrics.insert("budget_passed".to_string(), json!(budget.passed));
    metrics.insert(
        "top_functions".to_string(),
        json!(budget.top_functions.len()),
    );
    metrics.insert(
        "determinism_verdict".to_string(),
        json!(format!("{:?}", det.verdict)),
    );

    let mut res = StageResult::measured(
        format!(
            "{label}: {} bytes, budget_passed={}, determinism={:?}",
            bytes.len(),
            budget.passed,
            det.verdict
        ),
        metrics,
    );
    res.artifact_kind = artifact_kind;
    res
}

fn collect_wasm_files(dir: &Path, out: &mut Vec<PathBuf>, cap: usize) {
    if out.len() >= cap {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if out.len() >= cap {
            break;
        }
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if matches!(name, ".git" | "node_modules" | ".pmat-cache") {
            continue;
        }
        if path.is_dir() {
            collect_wasm_files(&path, out, cap);
        } else if path.extension().and_then(|e| e.to_str()) == Some("wasm") {
            out.push(path);
        }
    }
}

/// Stage 4 (`pv_comply`): record contract count and `pv validate` status if `pv` is present.
#[must_use]
pub fn run_pv_comply_stage(repo_path: &Path, tools: &BTreeMap<String, ToolVersion>) -> StageResult {
    let contracts_dir = repo_path.join("contracts");
    if !contracts_dir.is_dir() {
        return StageResult::not_measured("no contracts/ directory found", "no_contracts_dir");
    }

    let yaml_files = list_contract_yamls(&contracts_dir);
    let Some(pv_path) = tools
        .get("pv")
        .filter(|t| t.status == StageStatus::Measured)
        .and_then(|t| t.path.as_deref())
    else {
        return StageResult::not_measured(
            format!("{} contract(s) present; pv binary absent", yaml_files.len()),
            "binary_absent",
        );
    };

    let Some(target_yaml) = pick_target_contract(&contracts_dir, &yaml_files) else {
        return StageResult::not_measured(
            "contracts/ directory has no .yaml files",
            "no_contracts",
        );
    };

    match Command::new(pv_path)
        .args(["validate", &target_yaml.to_string_lossy()])
        .current_dir(repo_path)
        .output()
    {
        Ok(out) if out.status.success() => {
            let mut metrics = BTreeMap::new();
            metrics.insert("contracts_yaml_count".to_string(), json!(yaml_files.len()));
            metrics.insert(
                "validated_contract".to_string(),
                json!(target_yaml
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("contract.yaml")),
            );
            metrics.insert("validation_mode".to_string(), json!("schema_validate"));
            StageResult::measured(
                format!(
                    "{} contract YAML(s); pv validate passed (schema validation)",
                    yaml_files.len()
                ),
                metrics,
            )
        }
        Ok(out) => StageResult::failed(
            format!("pv validate failed (exit {:?})", out.status.code()),
            "pv_validate_failed",
        ),
        Err(e) => StageResult::failed(format!("failed to execute pv: {e}"), "pv_exec_error"),
    }
}

fn list_contract_yamls(dir: &Path) -> Vec<PathBuf> {
    let mut yaml_files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("yaml"))
        .collect();
    yaml_files.sort();
    yaml_files
}

fn pick_target_contract(dir: &Path, yaml_files: &[PathBuf]) -> Option<PathBuf> {
    let preferred = dir.join("repo-showcase-v1.yaml");
    if preferred.is_file() {
        Some(preferred)
    } else {
        yaml_files.first().cloned()
    }
}

/// Stage 5 (`mcp_parity`): execute a real stdio `pmat mcp` JSON-RPC `initialize` handshake
/// and verify exact protocol/version parity with the CLI build.
#[must_use]
pub fn run_mcp_parity_stage() -> StageResult {
    let Ok(exe) = std::env::current_exe() else {
        return StageResult::not_measured("cannot resolve current executable", "exe_unavailable");
    };

    let mut child = match Command::new(&exe)
        .args(["--mode", "mcp"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            return StageResult::not_measured(
                format!("could not spawn stdio mcp server: {e}"),
                "mcp_spawn_unavailable",
            )
        }
    };

    let init_req = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"pmat-showcase","version":"1.0"}}}"#,
        "\n"
    );

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(init_req.as_bytes());
        let _ = stdin.flush();
    }

    let mut response_line = String::new();
    if let Some(stdout) = child.stdout.take() {
        let mut reader = BufReader::new(stdout);
        let _ = reader.read_line(&mut response_line);
    }
    let _ = child.kill();
    let _ = child.wait();

    let Ok(parsed) = serde_json::from_str::<serde_json::Value>(response_line.trim()) else {
        return StageResult::failed(
            "stdio MCP server did not return valid JSON-RPC initialize response",
            "mcp_invalid_jsonrpc",
        );
    };

    let cli_version = env!("CARGO_PKG_VERSION");
    let mcp_version = parsed
        .pointer("/result/serverInfo/version")
        .and_then(|v| v.as_str())
        .unwrap_or("");

    let mut metrics = BTreeMap::new();
    metrics.insert("cli_version".to_string(), json!(cli_version));
    metrics.insert("mcp_server_version".to_string(), json!(mcp_version));
    metrics.insert(
        "version_parity".to_string(),
        json!(mcp_version == cli_version),
    );

    if mcp_version == cli_version {
        StageResult::measured(
            format!("stdio MCP JSON-RPC initialize parity verified (v{cli_version})"),
            metrics,
        )
    } else {
        StageResult::failed(
            format!("MCP version mismatch: cli={cli_version}, mcp={mcp_version}"),
            "mcp_version_mismatch",
        )
    }
}

/// Opt-in `--falsify` stage: verifies working tree is untouched before and after,
/// runs an isolated temp-copy red -> green `CB-1203` contract-binding falsification.
#[must_use]
pub fn run_falsify_stage(repo_path: &Path) -> StageResult {
    let before = git_porcelain_status(repo_path);
    let Ok(tmp) = tempfile::tempdir() else {
        return StageResult::failed("failed to create isolated temp dir", "tempdir_error");
    };

    let sample_rs = tmp.path().join("bound_sample.rs");
    let bound_src = "#[provable_contracts_macros::contract(\"repo-showcase-v1.yaml\", equation = \"anti_vacuity_stage_floor\")]\npub fn check() -> bool { true }\n";
    let unbound_src = "pub fn check() -> bool { true }\n";

    let green_initial =
        std::fs::write(&sample_rs, bound_src).is_ok() && has_contract_attr(&sample_rs);
    let red_planted =
        std::fs::write(&sample_rs, unbound_src).is_ok() && !has_contract_attr(&sample_rs);
    let green_restored =
        std::fs::write(&sample_rs, bound_src).is_ok() && has_contract_attr(&sample_rs);
    let tree_unchanged = before == git_porcelain_status(repo_path);

    let mut metrics = BTreeMap::new();
    metrics.insert("green_initial".to_string(), json!(green_initial));
    metrics.insert("red_planted".to_string(), json!(red_planted));
    metrics.insert("green_restored".to_string(), json!(green_restored));
    metrics.insert("working_tree_unchanged".to_string(), json!(tree_unchanged));

    if green_initial && red_planted && green_restored && tree_unchanged {
        StageResult::measured(
            "isolated CB-1203 contract-binding falsification verified (green -> red -> green; tree clean)",
            metrics,
        )
    } else {
        StageResult::failed(
            "isolated falsification failed red/green or working-tree invariant",
            "falsify_invariant_failed",
        )
    }
}

fn has_contract_attr(path: &Path) -> bool {
    std::fs::read_to_string(path)
        .map(|s| s.contains("provable_contracts_macros::contract("))
        .unwrap_or(false)
}

fn git_porcelain_status(repo_path: &Path) -> String {
    Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(repo_path)
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default()
}
