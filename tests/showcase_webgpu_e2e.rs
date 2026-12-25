//! End-to-end integration & regression tests for PMAT 3D Repo Showcase (#2632, #2639-#2643):
//! - Real module-path dependency graph, comment-only SATD, contract/Lean proof indexing
//! - #2639: `pv_comply` skips non-contract `contracts/ontology.yaml` (`ont-sigma-v1`)
//! - #2640: `wasm_budgets` & source walkers ignore `.claude/worktrees/` and hidden dot-dirs
//! - #2641: `top_actions` demotes generated/vendored files (`generated_*.rs`, `*.min.js`, `@generated`)
//! - #2642: `boot.js` 3-tier `webgpu -> webgl2 -> canvas2d` fallback + diagnostics
//! - #2643: Rust workspace cross-crate `crates/<crate>/src/...` + `use <crate>::...` edge resolution
//! - `probar` / `probador` playbook schema integrity (`playbooks/showcase-webgpu-e2e.yaml`)

use pmat::cli::handlers::showcase_handler::receipt::{StageStatus, ToolVersion};
use pmat::cli::handlers::showcase_handler::stages::collect_source_files_ranked;
use pmat::cli::handlers::showcase_handler::stages_verify::{
    run_pv_comply_stage, run_wasm_budgets_stage,
};
use pmat::services::showcase_graph_metrics::build_real_codebase_graph_3d_with_total;
use pmat::services::showcase_serve::{mime_type_for_path, safe_resolve_static_path};
use pmat::services::showcase_webgpu_bundle::write_webgpu_explorer_files;
use std::collections::BTreeMap;
use std::path::Path;

#[test]
fn test_showcase_real_graph_contracts_and_satd_e2e() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path();
    std::fs::create_dir_all(root.join("src/core")).expect("mkdir src/core");
    std::fs::create_dir_all(root.join("contracts/lean")).expect("mkdir contracts/lean");

    let hub = root.join("src/core/hub.rs");
    let caller = root.join("src/core/caller.rs");
    std::fs::write(
        &hub,
        "#[provable_contracts_macros::contract(\"demo-v1\", equation = \"eq1\")]\n\
         pub fn core_hub() -> usize { 1 }\n\
         // Real comment TODO: clean up\n\
         #[cfg(test)]\nmod tests {\n// TODO: ignored inside cfg(test)\n}\n",
    )
    .expect("write hub");
    std::fs::write(
        &caller,
        "use crate::core::hub;\n\
         pub fn run() -> usize { let _s = \"TODO: string literal ignored\"; hub::core_hub() }\n",
    )
    .expect("write caller");
    std::fs::write(
        root.join("contracts/demo-v1.yaml"),
        "metadata:\n  lean_theorem: Theorems.Demo\nsource: src/core/hub.rs\n",
    )
    .expect("write contract yaml");
    std::fs::write(
        root.join("contracts/lean/Demo.lean"),
        "theorem demo_ok : True := trivial\n",
    )
    .expect("write lean");

    let graph = build_real_codebase_graph_3d_with_total(root, &[hub, caller], 42);
    assert_eq!(graph.total_files, 2);
    assert_eq!(graph.total_repo_files, 42);
    assert_eq!(graph.total_edges, 1);
    assert_eq!(graph.edge_count, 1);
    assert_eq!(graph.contract_bound_count, 1);
    assert_eq!(graph.lean_proven_count, 1);

    let hub_node = graph
        .nodes_insights
        .iter()
        .find(|n| n.path == "src/core/hub.rs")
        .expect("hub node");
    assert_eq!(hub_node.satd, 1, "only non-test comment TODO counts");
    assert!(hub_node.contract_bound);
    assert!(hub_node.lean_proven);
    assert!(hub_node.contracts.iter().any(|c| c == "demo-v1"));

    let caller_node = graph
        .nodes_insights
        .iter()
        .find(|n| n.path == "src/core/caller.rs")
        .expect("caller node");
    assert_eq!(caller_node.satd, 0, "string literal TODO must not count");
    assert!(!caller_node.is_test);

    let out_dir = root.join("bundle");
    std::fs::create_dir_all(&out_dir).expect("mkdir bundle");
    write_webgpu_explorer_files(&out_dir, &graph.target_name, "<svg></svg>").expect("write bundle");
    let html = std::fs::read_to_string(out_dir.join("index.html")).expect("read index.html");
    let boot = std::fs::read_to_string(out_dir.join("boot.js")).expect("read boot.js");
    let wasm_js =
        std::fs::read_to_string(out_dir.join("pmat_showcase_wasm.js")).expect("read wasm js");
    assert!(html.contains("boot.js"));
    // #2663: pure-Rust WASM cockpit powered by aprender-present-{scene3d,core,widgets}
    assert!(boot.contains("mount_showcase"));
    assert!(wasm_js.contains("mount_showcase"));
    assert!(out_dir.join("pmat_showcase_wasm_bg.wasm").is_file());
    assert!(out_dir.join("pmat_showcase_wasm.js").is_file());
}

#[test]
fn test_issue_2639_pv_comply_skips_non_contract_ontology_yaml() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let contracts = tmp.path().join("contracts");
    std::fs::create_dir_all(&contracts).expect("mkdir contracts");
    std::fs::write(
        contracts.join("ontology.yaml"),
        "schema: ont-sigma-v1\nversion: 1\nentities: []\n",
    )
    .expect("write ontology.yaml");
    std::fs::write(
        contracts.join("custom-schema.yaml"),
        "schema: ont-sigma-v1\nnodes: []\n",
    )
    .expect("write custom-schema.yaml");

    let mut tools = BTreeMap::new();
    tools.insert(
        "pv".to_string(),
        ToolVersion {
            status: StageStatus::Measured,
            version: Some("pv 0.1.0".to_string()),
            reason: None,
        },
    );
    // Neither file is a contract, so nothing failed, and nothing was measured (#2738).
    let res = run_pv_comply_stage(tmp.path(), &tools);
    assert_eq!(res.status, StageStatus::NotMeasured, "{res:?}");
    assert_eq!(res.reason.as_deref(), Some("no_contracts"), "{res:?}");
}

#[test]
fn test_issue_2640_wasm_budgets_ignores_claude_worktrees() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let wt = tmp.path().join(".claude/worktrees/5843-feeder/pkg");
    std::fs::create_dir_all(&wt).expect("mkdir worktree");
    std::fs::write(
        wt.join("stale.wasm"),
        [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00],
    )
    .expect("write hidden wasm");

    let res = run_wasm_budgets_stage(tmp.path(), false);
    assert_eq!(
        res.status,
        StageStatus::NotMeasured,
        "hidden .claude/worktrees/*.wasm must be ignored: {res:?}"
    );
}

#[test]
fn test_issue_2641_and_2643_generated_demoted_and_workspace_edges_resolved() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path();
    std::fs::create_dir_all(root.join("crates/alpha-core/src")).expect("mkdir alpha");
    std::fs::create_dir_all(root.join("crates/beta-cli/src")).expect("mkdir beta");

    let alpha_lib = root.join("crates/alpha-core/src/lib.rs");
    let alpha_math = root.join("crates/alpha-core/src/math.rs");
    let alpha_gen = root.join("crates/alpha-core/src/generated_contracts.rs");
    let beta_main = root.join("crates/beta-cli/src/main.rs");

    std::fs::write(&alpha_math, "pub fn add(a: i32, b: i32) -> i32 { a + b }\n").expect("write");
    std::fs::write(
        &alpha_lib,
        "pub mod math;\nuse crate::math;\npub fn run() -> i32 { math::add(1, 2) }\n",
    )
    .expect("write");
    // Huge generated file that would otherwise dominate top_actions (#2641)
    let mut big_gen = String::from("// @generated DO NOT EDIT\n");
    for i in 0..300 {
        big_gen.push_str(&format!(
            "pub fn g_{i}(x: i32) -> i32 {{ if x > 0 {{ x }} else {{ 0 }} }}\n"
        ));
    }
    std::fs::write(&alpha_gen, big_gen).expect("write gen");
    // Cross-crate import from beta-cli -> alpha-core (#2643)
    std::fs::write(
        &beta_main,
        "use alpha_core::math;\nfn main() { let _ = math::add(1, 2); }\n",
    )
    .expect("write beta");

    let (ranked_files, total) = collect_source_files_ranked(root, 160);
    assert_eq!(total, 4);

    let graph = build_real_codebase_graph_3d_with_total(root, &ranked_files, total);
    assert!(
        graph.total_edges >= 2,
        "must resolve both intra-crate (alpha_lib -> alpha_math) and cross-crate (beta_main -> alpha_math) edges; got {}",
        graph.total_edges
    );
    let top_path = &graph.nodes_insights[graph.top_actions[0]].path;
    assert!(
        !top_path.contains("generated_contracts.rs"),
        "generated_contracts.rs must be demoted below hand-written files in top_actions; got {top_path}"
    );
}

#[test]
fn test_showcase_serve_security_helpers_e2e() {
    let tmp = tempfile::tempdir().expect("tempdir");
    assert_eq!(mime_type_for_path(Path::new("x.wasm")), "application/wasm");
    assert_eq!(mime_type_for_path(Path::new("x.mp4")), "video/mp4");
    assert!(safe_resolve_static_path(tmp.path(), "/index.html").is_some());
    assert!(safe_resolve_static_path(tmp.path(), "/../etc/passwd").is_none());
    assert!(safe_resolve_static_path(tmp.path(), "/%2e%2e/secret").is_none());
    assert!(safe_resolve_static_path(tmp.path(), "/a\\b").is_none());
}

/// GH-2739: the grade is not the one of `pmat tdg`, and no Lean proof is checked.
#[test]
fn the_page_names_what_was_measured() {
    let folder = tempfile::tempdir().expect("folder");
    write_webgpu_explorer_files(folder.path(), "demo", "<svg/>").expect("page");
    for file in ["index.html", "pmat_showcase_wasm_bg.wasm"] {
        let bytes = std::fs::read(folder.path().join(file)).expect(file);
        let text = String::from_utf8_lossy(&bytes).to_lowercase();
        for claim in [
            "lean proven",
            "proven:",
            "tdg:",
            "tdg risk",
            "tdg quality",
            ">tdg <",
        ] {
            assert!(!text.contains(claim), "{file} says {claim:?}");
        }
        assert!(text.contains("grade"), "{file} has no grade");
    }
}

/// From v3.73.0 on, most sliders and buttons did nothing (GH-2758). This test only finds a control
/// that the program does not know. `tests/showcase_controls.mjs` operates them all in a browser.
#[test]
fn every_control_of_the_page_is_in_its_program() {
    let folder = tempfile::tempdir().expect("folder");
    write_webgpu_explorer_files(folder.path(), "demo", "<svg/>").expect("page");
    let page = std::fs::read_to_string(folder.path().join("index.html")).expect("page");
    let program = std::fs::read(folder.path().join("pmat_showcase_wasm_bg.wasm")).expect("wasm");
    let program = String::from_utf8_lossy(&program);
    let model = Path::new(env!("CARGO_MANIFEST_DIR")).join("crates/pmat-showcase-wasm/src");
    let model = std::fs::read_to_string(model.join("models.rs")).expect("model");
    let sliders = model.split("pub const SLIDERS").nth(1).expect("sliders");
    let sliders = sliders.lines().next().expect("sliders");

    let control =
        regex::Regex::new(r#"<(?:input|select|button)\s[^>]*?\bid="([^"]+)""#).expect("regex");
    let ids: Vec<&str> = control
        .captures_iter(&page)
        .map(|found| found.get(1).expect("id").as_str())
        .collect();
    assert!(ids.len() >= 18, "{ids:?}");
    for id in ids {
        let known = match id.strip_suffix("-slider") {
            Some(name) => sliders.contains(&format!("\"{name}\"")),
            None => program.contains(id),
        };
        assert!(known, "nothing happens at {id}");
    }
}

#[test]
fn test_probar_playbook_has_required_states_and_invariants() {
    let playbook = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("playbooks/showcase-webgpu-e2e.yaml"),
    )
    .expect("read probar playbook");
    for required in [
        "rag_subgraph_filtered",
        "proof_filtered",
        "mp4_exported",
        "logs_exported",
        "boot_event_retained == true",
    ] {
        assert!(
            playbook.contains(required),
            "playbooks/showcase-webgpu-e2e.yaml missing {required}"
        );
    }
}

#[test]
fn test_issue_2647_wasm_budgets_ignores_makefile_wasm_text() {
    let tmp = tempfile::tempdir().expect("tempdir");
    std::fs::write(tmp.path().join("Makefile.wasm"), "all:\n\tcargo build\n")
        .expect("write Makefile.wasm");
    let res = run_wasm_budgets_stage(tmp.path(), false);
    assert_eq!(
        res.status,
        StageStatus::NotMeasured,
        "text Makefile.wasm without \\0asm magic must be ignored: {res:?}"
    );
}

#[test]
fn test_issues_2648_2649_2650_2651_2652_fleet_showcase_hardening() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path();
    // #2648: nested git worktree must be ignored
    let nested_wt = root.join("src/wt-nested");
    std::fs::create_dir_all(&nested_wt).expect("mkdir nested wt");
    std::fs::write(
        nested_wt.join(".git"),
        "gitdir: ../.git/worktrees/wt-nested",
    )
    .expect("gitfile");
    std::fs::write(nested_wt.join("leaked.rs"), "pub fn leaked() {}\n").expect("leaked");
    // #2649 + #2650: small src/ stub triggers secondary scripts/machines .sh discovery + contract binding
    std::fs::create_dir_all(root.join("src")).expect("mkdir src");
    std::fs::write(root.join("src/lib.rs"), "pub fn ok() {}\n").expect("lib");
    std::fs::create_dir_all(root.join("machines/clean-room")).expect("mkdir machines");
    std::fs::write(
        root.join("machines/clean-room/gate.sh"),
        "#!/usr/bin/env bash\nset -euo pipefail\necho ok\n",
    )
    .expect("gate.sh");
    std::fs::create_dir_all(root.join("contracts")).expect("mkdir contracts");
    std::fs::write(
        root.join("contracts/infra-gate-v1.yaml"),
        "references:\n  - machines/clean-room/gate.sh\n",
    )
    .expect("contract yaml");
    // #2651: *_generated.rs demoted below hand-written code
    let big_gen: String = (0..180)
        .map(|i| format!("pub const K{i}: u32 = {i};\n"))
        .collect();
    std::fs::write(root.join("src/table_generated.rs"), big_gen).expect("table_generated");
    // #2652: integration tests excluded from top_actions
    std::fs::create_dir_all(root.join("src/tests")).expect("mkdir src/tests");
    let big_test: String = (0..180)
        .map(|i| format!("fn t{i}() {{ if true {{}} }}\n"))
        .collect();
    std::fs::write(root.join("src/tests/e2e_big.rs"), big_test).expect("e2e_big");

    let (ranked, total) = collect_source_files_ranked(root, 160);
    let graph = build_real_codebase_graph_3d_with_total(root, &ranked, total);
    assert!(
        !graph
            .nodes_insights
            .iter()
            .any(|n| n.path.contains("wt-nested")),
        "#2648: nested git worktree must be excluded"
    );
    let gate_node = graph
        .nodes_insights
        .iter()
        .find(|n| n.path == "machines/clean-room/gate.sh")
        .expect("#2649: machines/clean-room/gate.sh must be discovered");
    assert!(
        gate_node.contract_bound,
        "#2650: shell script referenced in contracts/*.yaml must be contract_bound"
    );
    let gen_node = graph
        .nodes_insights
        .iter()
        .find(|n| n.path == "src/table_generated.rs")
        .expect("table_generated present");
    assert!(
        gen_node.is_generated,
        "#2651: *_generated.rs must set is_generated=true"
    );
    assert!(
        !graph
            .top_actions
            .iter()
            .any(|&i| graph.nodes_insights[i].path.contains("/tests/")),
        "#2652: integration tests must not appear in top_actions"
    );
}
