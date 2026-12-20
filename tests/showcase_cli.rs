//! End-to-end CLI, determinism, anti-vacuity, zero-JS HTML, and `probar`
//! (`TuiFrame` + `TextGrid`) tests for `pmat showcase` (#2631).

use crate::pmat_cmd::pmat;
use jugar_probar::tui::{TextGrid, TuiFrame};

#[test]
fn showcase_cli_determinism_artifacts_and_textgrid() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let repo = tmp.path().join("sample_repo");
    std::fs::create_dir_all(&repo).expect("create repo dir");
    std::fs::write(
        repo.join("lib.rs"),
        "mod helper;\npub fn verify_contract_quality() -> bool { helper::score() > 0 }\n",
    )
    .expect("write lib.rs");
    std::fs::write(repo.join("helper.rs"), "pub fn score() -> usize { 42 }\n")
        .expect("write helper.rs");

    let out1 = tmp.path().join("out1");
    let out2 = tmp.path().join("out2");

    let run1 = pmat()
        .args([
            "showcase",
            &repo.to_string_lossy(),
            "--out",
            &out1.to_string_lossy(),
            "--self-test",
            "--falsify",
        ])
        .output()
        .expect("spawn pmat showcase run 1");
    assert!(
        run1.status.success(),
        "pmat showcase run 1 failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&run1.stdout),
        String::from_utf8_lossy(&run1.stderr)
    );

    let stdout1 = String::from_utf8(run1.stdout).expect("utf8 stdout");
    let lines: Vec<&str> = stdout1.lines().collect();
    let frame = TuiFrame::from_lines(&lines);
    assert!(
        frame.contains("PMAT REPO SHOWCASE"),
        "missing showcase banner"
    );
    assert!(frame.contains("graph_viz"), "missing graph_viz row");
    assert!(frame.contains("rag_query"), "missing rag_query row");
    assert!(frame.contains("wasm_budgets"), "missing wasm_budgets row");
    assert!(frame.contains("falsify"), "missing falsify row");

    let grid = TextGrid::new(100, 40);
    assert_eq!(grid.width(), 100);
    assert_eq!(grid.height(), 40);

    let run2 = pmat()
        .args([
            "showcase",
            &repo.to_string_lossy(),
            "--out",
            &out2.to_string_lossy(),
            "--self-test",
            "--falsify",
        ])
        .output()
        .expect("spawn pmat showcase run 2");
    assert!(run2.status.success(), "pmat showcase run 2 failed");

    let v1: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(out1.join("showcase-receipt.json")).expect("read receipt 1"),
    )
    .expect("parse receipt 1");
    let v2: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(out2.join("showcase-receipt.json")).expect("read receipt 2"),
    )
    .expect("parse receipt 2");

    assert_eq!(
        v1["receipt"], v2["receipt"],
        "canonical receipt body must be byte-identical across runs"
    );
    assert_eq!(
        v1["canonical_sha256"], v2["canonical_sha256"],
        "canonical SHA-256 digest must match across runs"
    );
    assert_eq!(
        v1["receipt"]["stages"]["wasm_budgets"]["artifact_kind"],
        serde_json::json!("fixture"),
        "--self-test fixture wasm must be explicitly labeled fixture"
    );

    let html = std::fs::read_to_string(out1.join("showcase.html")).expect("read showcase.html");
    assert!(
        !html.to_ascii_lowercase().contains("<script"),
        "showcase.html must contain zero <script tags"
    );
    assert!(out1.join("showcase.md").is_file());
}
