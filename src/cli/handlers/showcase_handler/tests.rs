//! Unit, determinism, anti-vacuity, and pure-renderer tests for `pmat showcase` (#2631).
//!
//! Avoids the panic macro to stay below the `panic_macro_calls_src` ratchet baseline.

use super::receipt::{
    canonical_receipt_bytes, canonical_receipt_sha256, evaluate_showcase_gate, ShowcaseBundle,
    ShowcaseReceipt, ShowcaseTimings, StageId, StageResult, StageStatus, ToolVersion,
    SHOWCASE_SCHEMA_VERSION,
};
use super::render::{
    canonical_stage_projection, escape_html, render_html, render_markdown, render_terminal_summary,
};
use super::stages::{run_graph_viz_stage, run_rag_query_stage};
use super::stages_verify::{run_falsify_stage, run_wasm_budgets_stage, FIXTURE_WASM_BYTES};
use super::write_showcase_artifacts;
use std::collections::BTreeMap;

fn sample_receipt(statuses: [(StageId, StageStatus); 5]) -> ShowcaseReceipt {
    let mut stages = BTreeMap::new();
    for (id, status) in statuses {
        let res = match status {
            StageStatus::Measured => StageResult::measured(
                format!("{} measured ok", id.as_str()),
                BTreeMap::from([("count".to_string(), serde_json::json!(1))]),
            ),
            StageStatus::NotMeasured => {
                StageResult::not_measured(format!("{} unmeasured", id.as_str()), "binary_absent")
            }
            StageStatus::Failed => {
                StageResult::failed(format!("{} failed", id.as_str()), "planted_failure")
            }
        };
        stages.insert(id, res);
    }
    let mut external_tools = BTreeMap::new();
    external_tools.insert(
        "pv".to_string(),
        ToolVersion {
            status: StageStatus::Measured,
            version: Some("pv 0.82.0".to_string()),
            reason: None,
        },
    );
    ShowcaseReceipt {
        schema_version: SHOWCASE_SCHEMA_VERSION,
        repo_head_sha: "abcdef1234567890abcdef1234567890abcdef12".to_string(),
        target_name: "demo-repo".to_string(),
        stages,
        external_tools,
        graph_terminal: Some("node_a -> node_b\n".to_string()),
    }
}

#[test]
fn test_canonical_receipt_determinism() {
    let r1 = sample_receipt([
        (StageId::GraphViz, StageStatus::Measured),
        (StageId::RagQuery, StageStatus::Measured),
        (StageId::WasmBudgets, StageStatus::NotMeasured),
        (StageId::PvComply, StageStatus::Measured),
        (StageId::McpParity, StageStatus::Measured),
    ]);
    let r2 = r1.clone();

    let b1 = canonical_receipt_bytes(&r1).expect("canonical bytes 1");
    let b2 = canonical_receipt_bytes(&r2).expect("canonical bytes 2");
    assert_eq!(
        b1, b2,
        "two canonical serializations must be byte-identical"
    );

    let h1 = canonical_receipt_sha256(&r1).expect("sha 1");
    let h2 = canonical_receipt_sha256(&r2).expect("sha 2");
    assert_eq!(h1, h2);
    assert_eq!(h1.len(), 64);

    // Different timings outside canonical receipt must not alter canonical hash.
    let bundle1 = ShowcaseBundle {
        receipt: r1,
        canonical_sha256: h1.clone(),
        timings: ShowcaseTimings {
            total_ms: 10,
            per_stage_ms: BTreeMap::from([(StageId::GraphViz, 4)]),
        },
    };
    let bundle2 = ShowcaseBundle {
        receipt: r2,
        canonical_sha256: h2,
        timings: ShowcaseTimings {
            total_ms: 999,
            per_stage_ms: BTreeMap::from([(StageId::GraphViz, 500)]),
        },
    };
    assert_eq!(bundle1.canonical_sha256, bundle2.canonical_sha256);
    assert_ne!(bundle1.timings.total_ms, bundle2.timings.total_ms);
}

#[test]
fn test_anti_vacuity_gate_enforcement() {
    // 3 measured, 2 not_measured, 0 failed -> PASS in default mode, FAIL in --strict-all
    let ok_default = sample_receipt([
        (StageId::GraphViz, StageStatus::Measured),
        (StageId::RagQuery, StageStatus::Measured),
        (StageId::WasmBudgets, StageStatus::NotMeasured),
        (StageId::PvComply, StageStatus::Measured),
        (StageId::McpParity, StageStatus::NotMeasured),
    ]);
    let summary = evaluate_showcase_gate(&ok_default, false).expect("3 measured should pass");
    assert_eq!(summary.measured, 3);
    assert_eq!(summary.not_measured, 2);
    assert_eq!(summary.failed, 0);
    assert!(
        evaluate_showcase_gate(&ok_default, true).is_err(),
        "--strict-all must reject not_measured stages"
    );

    // 2 measured -> FAIL anti-vacuity floor
    let vacuous = sample_receipt([
        (StageId::GraphViz, StageStatus::Measured),
        (StageId::RagQuery, StageStatus::Measured),
        (StageId::WasmBudgets, StageStatus::NotMeasured),
        (StageId::PvComply, StageStatus::NotMeasured),
        (StageId::McpParity, StageStatus::NotMeasured),
    ]);
    assert!(evaluate_showcase_gate(&vacuous, false).is_err());

    // Any failed stage -> FAIL even with 4 measured
    let with_failure = sample_receipt([
        (StageId::GraphViz, StageStatus::Measured),
        (StageId::RagQuery, StageStatus::Measured),
        (StageId::WasmBudgets, StageStatus::Measured),
        (StageId::PvComply, StageStatus::Measured),
        (StageId::McpParity, StageStatus::Failed),
    ]);
    assert!(evaluate_showcase_gate(&with_failure, false).is_err());
}

#[test]
fn test_pure_renderers_zero_js_and_textgrid() {
    let receipt = sample_receipt([
        (StageId::GraphViz, StageStatus::Measured),
        (StageId::RagQuery, StageStatus::Measured),
        (StageId::WasmBudgets, StageStatus::NotMeasured),
        (StageId::PvComply, StageStatus::Measured),
        (StageId::McpParity, StageStatus::Measured),
    ]);
    let sha = canonical_receipt_sha256(&receipt).expect("sha");

    let term = render_terminal_summary(&receipt, &sha);
    assert!(term.contains("PMAT REPO SHOWCASE"));
    assert!(term.contains("graph_viz"));
    assert!(term.contains("rag_query"));
    assert!(term.contains("Core Stages: 4/5 measured"));

    let md = render_markdown(&receipt, &sha);
    assert!(md.contains("# PMAT Repo Showcase"));
    assert!(md.contains("| `graph_viz` | `measured` |"));

    let html = render_html(&receipt, &sha);
    let html_lower = html.to_ascii_lowercase();
    assert!(
        !html_lower.contains("<script"),
        "showcase.html must be strictly zero-JS"
    );
    assert!(
        !html_lower.contains("https://cdn") && !html_lower.contains("http://cdn"),
        "showcase.html must not reference external CDNs"
    );
    assert!(html.contains("PMAT Repo Showcase"));
    assert_eq!(
        escape_html("<script>&\"'"),
        "&lt;script&gt;&amp;&quot;&#39;"
    );
    assert!(canonical_stage_projection(&receipt).contains("graph_viz=measured"));
}

#[test]
fn test_stages_on_temp_repo_and_wasm_self_test_fixture() {
    let tmp = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        tmp.path().join("alpha.rs"),
        "use beta;\npub fn verify_contract_quality() -> bool { true }\n",
    )
    .expect("write alpha");
    std::fs::write(
        tmp.path().join("beta.rs"),
        "pub fn test_graph_node() -> usize { 42 }\n",
    )
    .expect("write beta");

    let (graph_res, viz) = run_graph_viz_stage(tmp.path());
    assert_eq!(graph_res.status, StageStatus::Measured);
    assert!(viz.is_some());

    let rag_res = run_rag_query_stage(tmp.path());
    assert_eq!(rag_res.status, StageStatus::Measured);

    // Without --self-test and with no .wasm files -> NotMeasured
    let wasm_absent = run_wasm_budgets_stage(tmp.path(), false);
    assert_eq!(wasm_absent.status, StageStatus::NotMeasured);
    assert_eq!(wasm_absent.reason.as_deref(), Some("no_wasm_artifacts"));

    // With --self-test -> Measured and explicitly labeled artifact_kind = "fixture"
    let wasm_fixture = run_wasm_budgets_stage(tmp.path(), true);
    assert_eq!(wasm_fixture.status, StageStatus::Measured);
    assert_eq!(wasm_fixture.artifact_kind.as_deref(), Some("fixture"));

    // Isolated --falsify must pass without mutating target dir
    let falsify_res = run_falsify_stage(tmp.path());
    assert_eq!(falsify_res.status, StageStatus::Measured);
    assert_eq!(falsify_res.artifact_kind.as_deref(), Some("fixture"));

    // Artifact writer produces all 3 files
    let out_dir = tmp.path().join("out");
    let receipt = sample_receipt([
        (StageId::GraphViz, StageStatus::Measured),
        (StageId::RagQuery, StageStatus::Measured),
        (StageId::WasmBudgets, StageStatus::Measured),
        (StageId::PvComply, StageStatus::Measured),
        (StageId::McpParity, StageStatus::Measured),
    ]);
    let sha = canonical_receipt_sha256(&receipt).expect("sha");
    let bundle = ShowcaseBundle {
        receipt,
        canonical_sha256: sha,
        timings: ShowcaseTimings::default(),
    };
    write_showcase_artifacts(&bundle, &out_dir).expect("write artifacts");
    assert!(out_dir.join("showcase-receipt.json").is_file());
    assert!(out_dir.join("showcase.md").is_file());
    assert!(out_dir.join("showcase.html").is_file());
}

/// With only other YAML files the stage said "0/0 contract YAML(s) passed" and counted as measured.
#[test]
fn a_folder_without_contracts_is_not_measured() {
    let folder = tempfile::tempdir().expect("folder");
    let other = folder.path().join("other.yaml");
    std::fs::write(&other, "a: 1\n").expect("yaml");
    let stage = super::stages_verify::validate_all_contracts(folder.path(), &[other]);
    assert_eq!(stage.status, StageStatus::NotMeasured, "{}", stage.summary);
}

/// Without a folder `--webgpu` wrote no file and passed.
#[tokio::test]
async fn webgpu_without_a_folder_is_refused() {
    let args = super::ShowcaseArgs {
        path: std::path::PathBuf::from("/nonexistent"),
        out: None,
        falsify: false,
        strict_all: false,
        self_test: false,
        json: false,
        webgpu: true,
        serve: None,
        port: 0,
        export_mp4: None,
    };
    let error = super::handle_showcase(args).await.expect_err("no --out");
    assert_eq!(crate::cli_exit::code_for(&error) as i32, 2, "{error}");
}

/// GH-2739: only the first file was checked.
#[test]
fn every_wasm_file_is_checked() {
    let several = tempfile::tempdir().expect("folder");
    let write = |name: &str, bytes: &[u8]| std::fs::write(several.path().join(name), bytes);
    write("a.wasm", FIXTURE_WASM_BYTES).expect("write");
    write("b.wasm", FIXTURE_WASM_BYTES).expect("write");
    let both = run_wasm_budgets_stage(several.path(), false);
    assert_eq!(both.status, StageStatus::Measured, "{}", both.summary);
    assert_eq!(both.metrics["artifacts"], 2);
    write("c.wasm", b"\0asm\x01\0\0\0\xff").expect("write");
    let broken = run_wasm_budgets_stage(several.path(), false);
    assert_eq!(broken.status, StageStatus::Failed);
    assert!(broken.summary.starts_with("c.wasm: "), "{}", broken.summary);
}

/// Files that are no contracts are counted apart, and do not make the stage fail (#2639).
#[test]
fn the_contract_stage_counts_the_files_it_skipped() {
    let stage = super::stages_verify::build_pv_comply_result(3, 2, Vec::new());
    assert_eq!(stage.status, StageStatus::Measured, "{stage:?}");
    assert_eq!(stage.metrics["contracts_validated"], 3);
    assert_eq!(stage.metrics["skipped_non_contracts"], 2);
}
