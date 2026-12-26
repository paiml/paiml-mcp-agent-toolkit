//! Verification stages for `pmat showcase` (#2631):
//! `wasm_budgets`, `pv_comply`, `mcp_parity`, and opt-in isolated `--falsify`.

use super::receipt::{StageResult, StageStatus, ToolVersion};
use crate::services::git_snapshot::uncommitted_changes;
#[cfg(feature = "wasm-ast")]
use crate::services::wasm::budgets::{analyze_wasm_budgets, HostImportPolicy};
#[cfg(feature = "wasm-ast")]
use crate::services::wasm::determinism::{analyze_determinism, WasmDeterminismVerdict};
use serde_json::json;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Minimal valid WebAssembly module (magic + version) used ONLY under `--self-test`
/// when a repository has no `.wasm` artifacts, always labeled `artifact_kind = "fixture"`.
pub const FIXTURE_WASM_BYTES: &[u8] = &[0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];

/// Stage 3 (`wasm_budgets`): analyze every `.wasm` artifact (excluding `target/`)
/// via `budgets.rs` & `determinism.rs`. Fails if one of them fails its budget.
#[must_use]
pub fn run_wasm_budgets_stage(repo_path: &Path, self_test: bool) -> StageResult {
    let mut paths = Vec::new();
    collect_wasm_files(repo_path, &mut paths);
    paths.sort();
    let mut files = Vec::new();
    for path in paths {
        let label = path.strip_prefix(repo_path).unwrap_or(&path);
        let label = label.to_string_lossy().replace('\\', "/");
        let Ok(bytes) = std::fs::read(&path) else {
            return StageResult::failed(format!("failed to read {label}"), "io_error");
        };
        files.push((label, bytes));
    }
    if !files.is_empty() {
        return evaluate_wasm_files(&files, None);
    }
    if self_test {
        let fixture = "embedded-self-test-fixture.wasm".to_string();
        let files = [(fixture, FIXTURE_WASM_BYTES.to_vec())];
        return evaluate_wasm_files(&files, Some("fixture".to_string()));
    }

    StageResult::not_measured("no .wasm artifacts found in target", "no_wasm_artifacts")
}

/// The number of top functions of one file and its determinism, or what is wrong and the reason.
#[cfg(feature = "wasm-ast")]
fn check_wasm(bytes: &[u8]) -> Result<(usize, WasmDeterminismVerdict), (String, &'static str)> {
    let budget = analyze_wasm_budgets(bytes, &HostImportPolicy::default(), 5).map_err(|e| {
        (
            format!("wasm budget analysis failed: {e}"),
            "wasm_parse_error",
        )
    })?;
    let determinism = analyze_determinism(bytes).map_err(|e| {
        let what = format!("wasm determinism analysis failed: {e}");
        (what, "wasm_determinism_error")
    })?;
    if !budget.passed {
        let what = format!(
            "wasm budget gate failed ({} findings)",
            budget.findings.len()
        );
        return Err((what, "wasm_budget_failed"));
    }
    Ok((budget.top_functions.len(), determinism.verdict))
}

/// One result for all files. Only the first one was checked (GH-2739).
#[cfg(feature = "wasm-ast")]
fn evaluate_wasm_files(files: &[(String, Vec<u8>)], artifact_kind: Option<String>) -> StageResult {
    let (mut failures, mut first_reason) = (Vec::new(), None);
    let (mut size, mut top_functions) = (0, 0);
    let mut nondeterministic = false;
    for (label, bytes) in files {
        size += bytes.len();
        match check_wasm(bytes) {
            Ok((functions, found)) => {
                top_functions += functions;
                nondeterministic |= found == WasmDeterminismVerdict::Nondeterministic;
            }
            Err((what, reason)) => {
                failures.push(format!("{label}: {what}"));
                first_reason.get_or_insert(reason);
            }
        }
    }
    if let Some(reason) = first_reason {
        return StageResult::failed(failures.join("; "), reason);
    }

    let names: Vec<&str> = files.iter().map(|(label, _)| label.as_str()).collect();
    let names = names.join(", ");
    let verdict = match nondeterministic {
        true => WasmDeterminismVerdict::Nondeterministic,
        false => WasmDeterminismVerdict::Deterministic,
    };
    let verdict = format!("{verdict:?}");
    let facts = format!("{size} bytes, budget_passed=true, determinism={verdict}");
    let summary = match files.len() {
        1 => format!("{names}: {facts}"),
        n => format!("{n} files, {facts}: {names}"),
    };
    let metrics = BTreeMap::from([
        ("artifact".to_string(), json!(names)),
        ("artifacts".to_string(), json!(files.len())),
        ("bytes".to_string(), json!(size)),
        ("budget_passed".to_string(), json!(true)),
        ("top_functions".to_string(), json!(top_functions)),
        ("determinism_verdict".to_string(), json!(verdict)),
    ]);
    let mut res = StageResult::measured(summary, metrics);
    res.artifact_kind = artifact_kind;
    res
}

#[cfg(not(feature = "wasm-ast"))]
fn evaluate_wasm_files(_: &[(String, Vec<u8>)], _: Option<String>) -> StageResult {
    StageResult::not_measured("wasm-ast feature not enabled", "feature_disabled")
}

fn collect_wasm_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Some(paths) = read_sorted_wasm_entries(dir) else {
        return;
    };
    for path in paths {
        visit_wasm_entry(&path, out);
    }
}

fn read_sorted_wasm_entries(dir: &Path) -> Option<Vec<PathBuf>> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| !is_ignored_wasm_dir(p))
        .collect();
    paths.sort();
    Some(paths)
}

fn is_ignored_wasm_dir(path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    name.starts_with('.')
        || matches!(
            name,
            "target" | "node_modules" | "dist" | "build" | "vendor" | "worktrees"
        )
}

fn visit_wasm_entry(path: &Path, out: &mut Vec<PathBuf>) {
    if path.is_dir() {
        if path.join(".git").exists() {
            return;
        }
        collect_wasm_files(path, out);
    } else if path.extension().and_then(|e| e.to_str()) == Some("wasm")
        && has_wasm_magic_header(path)
    {
        out.push(path.to_path_buf());
    }
}

fn has_wasm_magic_header(path: &Path) -> bool {
    use std::io::Read;
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 4];
    f.read_exact(&mut magic).is_ok() && magic == [0x00, 0x61, 0x73, 0x6d]
}

/// Stage 4 (`pv_comply`): validate ALL `contracts/*.yaml` schemas with `pv validate`.
#[must_use]
pub fn run_pv_comply_stage(repo_path: &Path, tools: &BTreeMap<String, ToolVersion>) -> StageResult {
    let contracts_dir = repo_path.join("contracts");
    if !contracts_dir.is_dir() {
        return StageResult::not_measured("no contracts/ directory found", "no_contracts_dir");
    }
    let yaml_files = list_contract_yamls(&contracts_dir);
    if yaml_files.is_empty() {
        return StageResult::not_measured(
            "contracts/ directory has no .yaml files",
            "no_contracts",
        );
    }
    let pv_ready = tools
        .get("pv")
        .is_some_and(|t| t.status == StageStatus::Measured);
    if !pv_ready {
        return StageResult::not_measured(
            format!("{} contract(s) present; pv binary absent", yaml_files.len()),
            "binary_absent",
        );
    }
    validate_all_contracts(repo_path, &yaml_files)
}

pub(crate) fn validate_all_contracts(repo_path: &Path, yaml_files: &[PathBuf]) -> StageResult {
    let mut passed = 0usize;
    let mut skipped_non_contracts = 0usize;
    let mut failed_names = Vec::new();
    for yaml in yaml_files {
        if is_non_contract_yaml(yaml) {
            skipped_non_contracts += 1;
            continue;
        }
        if pv_validate_single(repo_path, yaml) {
            passed += 1;
        } else {
            let name = yaml
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("contract.yaml");
            failed_names.push(name.to_string());
        }
    }
    build_pv_comply_result(passed, skipped_non_contracts, failed_names)
}

/// Skip non-contract metadata/ontology YAML files (`binding.yaml`, `ontology.yaml`,
/// `schema: ont-sigma-v1`, or files without a top-level `metadata:` block) (#2639).
pub(crate) fn is_non_contract_yaml(path: &Path) -> bool {
    let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if matches!(fname, "binding.yaml" | "ontology.yaml") {
        return true;
    }
    let Ok(content) = std::fs::read_to_string(path) else {
        return false;
    };
    let head: Vec<&str> = content.lines().take(40).collect();
    if head
        .iter()
        .any(|l| l.trim().starts_with("schema: ont-sigma-v1"))
    {
        return true;
    }
    !content.lines().any(|l| l.starts_with("metadata:"))
}

pub(crate) fn build_pv_comply_result(
    passed: usize,
    skipped_non_contracts: usize,
    failed_names: Vec<String>,
) -> StageResult {
    let total = passed + failed_names.len();
    if !failed_names.is_empty() {
        return StageResult::failed(
            format!(
                "pv validate failed on {}/{} contract(s): {}",
                failed_names.len(),
                total,
                failed_names.join(", ")
            ),
            "pv_validate_failed",
        );
    }
    if total == 0 {
        return StageResult::not_measured("no contract to validate in contracts/", "no_contracts");
    }
    let metrics = BTreeMap::from([
        ("contracts_validated".to_string(), json!(total)),
        ("contracts_passed".to_string(), json!(passed)),
        (
            "skipped_non_contracts".to_string(),
            json!(skipped_non_contracts),
        ),
        ("validation_mode".to_string(), json!("schema_validate_all")),
    ]);
    StageResult::measured(
        format!(
            "{passed}/{total} contract YAML(s) passed pv validate ({skipped_non_contracts} non-contract YAML skipped)"
        ),
        metrics,
    )
}

fn pv_validate_single(repo_path: &Path, yaml: &Path) -> bool {
    Command::new("pv")
        .args(["validate", &yaml.to_string_lossy()])
        .current_dir(repo_path)
        .output()
        .is_ok_and(|o| o.status.success())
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

/// Stage 5 (`mcp_parity`): execute a real stdio `pmat --mode mcp` JSON-RPC `initialize`
/// handshake and verify both protocolVersion and serverInfo.version parity.
#[must_use]
pub fn run_mcp_parity_stage() -> StageResult {
    let Ok(exe) = std::env::current_exe() else {
        return StageResult::not_measured("cannot resolve current executable", "exe_unavailable");
    };
    let response_line = match exchange_mcp_initialize(&exe) {
        Ok(line) => line,
        Err(msg) => return StageResult::not_measured(msg, "mcp_spawn_unavailable"),
    };
    evaluate_mcp_initialize_response(&response_line)
}

fn exchange_mcp_initialize(exe: &Path) -> Result<String, String> {
    let mut child = Command::new(exe)
        .args(["--mode", "mcp"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("could not spawn stdio mcp server: {e}"))?;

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
        let _ = BufReader::new(stdout).read_line(&mut response_line);
    }
    let _ = child.kill();
    let _ = child.wait();
    Ok(response_line)
}

fn evaluate_mcp_initialize_response(response_line: &str) -> StageResult {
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
    let protocol_version = parsed
        .pointer("/result/protocolVersion")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let parity = mcp_version == cli_version && !protocol_version.is_empty();
    let metrics = BTreeMap::from([
        ("cli_version".to_string(), json!(cli_version)),
        ("mcp_server_version".to_string(), json!(mcp_version)),
        ("protocol_version".to_string(), json!(protocol_version)),
        ("parity".to_string(), json!(parity)),
    ]);
    if parity {
        StageResult::measured(
            format!("stdio MCP JSON-RPC initialize parity verified (v{cli_version}, proto {protocol_version})"),
            metrics,
        )
    } else {
        StageResult::failed(
            format!("MCP parity mismatch: cli={cli_version}, mcp={mcp_version}, proto={protocol_version}"),
            "mcp_parity_mismatch",
        )
    }
}

/// Opt-in `--falsify` stage: a self-check of pmat's own `analyze_wasm_budgets` on an embedded
/// fixture in a temp directory, asserting valid -> GREEN, corrupt -> RED, restored -> GREEN,
/// and that the target git working tree is unchanged. It reads no contract and no code of the
/// target, and is labeled `artifact_kind = "fixture"` for that reason.
#[must_use]
pub fn run_falsify_stage(repo_path: &Path) -> StageResult {
    let before = uncommitted_changes(repo_path);
    let Ok(tmp) = tempfile::tempdir() else {
        return StageResult::failed("failed to create isolated temp dir", "tempdir_error");
    };

    // Real parser/analyzer falsification on isolated WASM bytes: valid -> corrupt magic -> restored.
    let wasm_path = tmp.path().join("isolated.wasm");
    let corrupt_bytes: &[u8] = &[0xde, 0xad, 0xbe, 0xef, 0x00, 0x00, 0x00, 0x00];
    let policy = HostImportPolicy::default();

    let green_initial = std::fs::write(&wasm_path, FIXTURE_WASM_BYTES).is_ok()
        && std::fs::read(&wasm_path)
            .ok()
            .and_then(|b| analyze_wasm_budgets(&b, &policy, 5).ok())
            .is_some_and(|r| r.passed);
    let red_planted = std::fs::write(&wasm_path, corrupt_bytes).is_ok()
        && std::fs::read(&wasm_path)
            .ok()
            .is_some_and(|b| analyze_wasm_budgets(&b, &policy, 5).is_err());
    let green_restored = std::fs::write(&wasm_path, FIXTURE_WASM_BYTES).is_ok()
        && std::fs::read(&wasm_path)
            .ok()
            .and_then(|b| analyze_wasm_budgets(&b, &policy, 5).ok())
            .is_some_and(|r| r.passed);

    let after = uncommitted_changes(repo_path);
    let tree_unchanged = before == after;

    let mut metrics = BTreeMap::new();
    metrics.insert("green_initial".to_string(), json!(green_initial));
    metrics.insert("red_planted".to_string(), json!(red_planted));
    metrics.insert("green_restored".to_string(), json!(green_restored));
    metrics.insert("git_repo_checked".to_string(), json!(before.is_some()));
    metrics.insert("working_tree_unchanged".to_string(), json!(tree_unchanged));

    if green_initial && red_planted && green_restored && tree_unchanged {
        let mut stage = StageResult::measured(
            "self-check of pmat's WASM check on a fixture: it rejects a corrupt one (nothing in this project was falsified)",
            metrics,
        );
        stage.artifact_kind = Some("fixture".to_string());
        stage
    } else {
        StageResult::failed(
            "isolated falsification failed red/green or working-tree invariant",
            "falsify_invariant_failed",
        )
    }
}
