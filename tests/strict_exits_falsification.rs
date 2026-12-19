//! Falsification tests for `--strict-exits` (exit 5 on `COULD_NOT_TELL`) and
//! the `"caught": [...]` panic ledger (`#2572`).

use std::process::Command;

#[test]
fn quality_gate_strict_exits_non_git_returns_code_5() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("lib.rs"), "pub fn ok() -> i32 { 1 }\n").expect("write");

    let bin = env!("CARGO_BIN_EXE_pmat");
    let output = Command::new(bin)
        .args(["quality-gate", "--strict-exits", "--quiet", "-p"])
        .arg(dir.path())
        .output()
        .expect("spawn pmat quality-gate --strict-exits");

    assert_eq!(
        output.status.code(),
        Some(5),
        "non-git directory under --strict-exits must exit 5 (AnalysisError), got {:?}; stderr={}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn quality_gate_json_emits_caught_array() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("lib.rs"), "pub fn ok() -> i32 { 1 }\n").expect("write");

    let bin = env!("CARGO_BIN_EXE_pmat");
    let output = Command::new(bin)
        .args([
            "quality-gate",
            "--format",
            "json",
            "--report-only",
            "--quiet",
            "-p",
        ])
        .arg(dir.path())
        .output()
        .expect("spawn pmat quality-gate --format json");

    assert!(
        output.status.success(),
        "quality-gate --report-only failed: stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("valid JSON output");
    assert_eq!(
        parsed["caught"],
        serde_json::json!([]),
        "clean quality-gate JSON output must include empty caught array"
    );
}
