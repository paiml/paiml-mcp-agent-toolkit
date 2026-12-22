//! Falsification tests for `--strict-exits` (exit 5 on `COULD_NOT_TELL`) and
//! the `"caught": [...]` panic ledger (`#2572`).

use crate::pmat_cmd::pmat;

#[test]
fn quality_gate_strict_exits_non_git_returns_code_5() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("lib.rs"), "pub fn ok() -> i32 { 1 }\n").expect("write");

    let output = pmat()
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

    let output = pmat()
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

#[test]
fn comply_check_strict_exits_non_git_returns_code_5() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("lib.rs"), "pub fn ok() -> i32 { 1 }\n").expect("write");

    let output = pmat()
        .args(["comply", "check", "--strict-exits", "--quiet", "-p"])
        .arg(dir.path())
        .output()
        .expect("spawn pmat comply check --strict-exits");

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(5), "stderr={stderr}");
    assert!(stderr.contains("COULD_NOT_TELL"), "stderr={stderr}");
}

#[test]
fn a_command_that_ignores_strict_exits_refuses_it() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("lib.rs"), "pub fn ok() -> i32 { 1 }\n").expect("write");

    let run = |extra: &[&str]| {
        pmat()
            .args(["analyze", "satd", "--path"])
            .arg(dir.path())
            .args(extra)
            .output()
            .expect("spawn pmat analyze satd")
    };

    let control = run(&[]);
    assert!(
        control.status.success(),
        "control without the flag must pass: stderr={}",
        String::from_utf8_lossy(&control.stderr)
    );

    let output = run(&["--strict-exits"]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "stderr={stderr}");
    assert!(
        stderr.contains("does not implement --strict-exits"),
        "stderr={stderr}"
    );
    assert!(
        output.stdout.is_empty(),
        "nothing may run before the refusal"
    );
}

/// The two `comply check` reports that never reach the verdict refuse the flag.
#[test]
fn comply_check_reports_without_a_verdict_refuse_strict_exits() {
    let dir = tempfile::tempdir().expect("tempdir");
    for report in ["--list", "--actionability-report"] {
        let output = pmat()
            .args(["comply", "check", report, "--strict-exits", "-p"])
            .arg(dir.path())
            .output()
            .expect("spawn pmat comply check");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{report}: stderr={stderr}");
        assert!(output.stdout.is_empty(), "{report} must print no report");
    }
}

/// Every `query` mode reports COULD_NOT_TELL, including those that never reach
/// the search itself.
#[test]
fn every_query_mode_strict_exits_non_git_returns_code_5() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("lib.rs"), "pub fn ok() -> i32 { 1 }\n").expect("write");
    for mode in [
        "--limit=1",
        "--asset-contracts",
        "--contract-gaps",
        "--contracts",
        "--raw",
        "--docs-only",
        "--coverage-gaps",
        "--extract-candidates",
    ] {
        let output = pmat()
            .args(["query", "ok", mode, "--strict-exits", "--project-path"])
            .arg(dir.path())
            .output()
            .expect("spawn pmat query");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(5), "{mode}: stderr={stderr}");
        assert!(stderr.contains("COULD_NOT_TELL"), "{mode}: stderr={stderr}");
        assert!(output.stdout.is_empty(), "{mode} must print no result");
    }
}
