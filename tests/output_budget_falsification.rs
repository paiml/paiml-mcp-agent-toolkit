//! Falsification tests for `--max-output-bytes` explicit JSON output budgets (`#2573`).

use crate::pmat_cmd::pmat;

#[test]
fn quality_gate_max_output_bytes_sets_cut_true() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("lib.rs"),
        "// TODO: item 1\n// FIXME: item 2\n// HACK: item 3\npub fn ok() -> i32 { 1 }\n",
    )
    .expect("write");

    let output = pmat()
        .args([
            "quality-gate",
            "--format",
            "json",
            "--report-only",
            "--quiet",
            "--max-output-bytes",
            "128",
            "-p",
        ])
        .arg(dir.path())
        .output()
        .expect("spawn pmat quality-gate --max-output-bytes");

    assert!(
        output.status.success(),
        "quality-gate --max-output-bytes failed: stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("bounded output must remain valid JSON");
    assert_eq!(parsed["version"], serde_json::json!(1));
    assert_eq!(parsed["cut"], serde_json::json!(true));
    assert_eq!(parsed["budget_bytes"], serde_json::json!(128));
}
