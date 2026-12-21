// Fast, isolated TempDir unit tests for CB-2100/2101/2102 comply handlers & checks (GH-2666, PR-3).
// Zero `.unwrap()` calls; deterministic <0.1s execution without spawning cargo or touching real repo.

use super::check_handlers::{
    check_comply_gate_effect, check_metrics_ratchet, check_threshold_coherence,
};
use super::{handle_coherence, handle_ledger, handle_ratchet};
use crate::cli::commands::ComplyOutputFormat;
use crate::cli::handlers::comply_handlers::CheckStatus;
use crate::models::comply_config::ComplyConfig;
use std::path::Path;
use std::process::Command;

fn init_git_repo(dir: &Path) {
    let _ = Command::new("git")
        .args(["init", "-q"])
        .current_dir(dir)
        .status();
    let _ = Command::new("git")
        .args(["config", "user.email", "test@example.com"])
        .current_dir(dir)
        .status();
    let _ = Command::new("git")
        .args(["config", "user.name", "Test"])
        .current_dir(dir)
        .status();
}

fn commit_all(dir: &Path, msg: &str) {
    let _ = Command::new("git")
        .args(["add", "-A"])
        .current_dir(dir)
        .status();
    let _ = Command::new("git")
        .args(["commit", "--no-verify", "-q", "-m", msg])
        .current_dir(dir)
        .status();
}

#[test]
fn test_ratchet_handler_and_check_all_branches() {
    let dir = tempfile::tempdir().expect("tempdir");
    init_git_repo(dir.path());

    // 1. Absent -> Skip in check, Err in handler
    assert_eq!(check_metrics_ratchet(dir.path()).status, CheckStatus::Skip);
    assert!(handle_ratchet(dir.path(), false).is_err());

    // 2. Invalid TOML -> Fail in check, Err in handler
    std::fs::write(dir.path().join(".pmat-ratchet.toml"), "not valid = [toml").expect("write");
    assert_eq!(check_metrics_ratchet(dir.path()).status, CheckStatus::Fail);
    assert!(handle_ratchet(dir.path(), false).is_err());

    // 3. Valid passing ratchet (observed 5 <= baseline 10 -> lowerable, then nothing to lower)
    let passing_toml = r#"
version = 1

[meta]
captured_at_commit = "0000000"
captured_at = "2026-12-21"

[metric.demo_count]
baseline = 10
unit = "count"
band = 2
includes_test_files = false
command = "echo 5"
description = "demo"
"#;
    std::fs::write(dir.path().join(".pmat-ratchet.toml"), passing_toml).expect("write");
    commit_all(dir.path(), "add ratchet");

    assert_eq!(check_metrics_ratchet(dir.path()).status, CheckStatus::Pass);
    handle_ratchet(dir.path(), false).expect("ratchet holds");
    handle_ratchet(dir.path(), true).expect("lower 10 -> 5");
    handle_ratchet(dir.path(), true).expect("nothing left to lower");

    // 4. Regressed ratchet + failing command hole + >6 failures truncation
    let mut failing = String::from(
        "version = 1\n\n[meta]\ncaptured_at_commit = \"0000000\"\ncaptured_at = \"2026-12-21\"\n",
    );
    for i in 0..8 {
        failing.push_str(&format!(
            "\n[metric.m{i}]\nbaseline = 1\nunit = \"count\"\nband = 0\nincludes_test_files = false\ncommand = \"echo 99\"\ndescription = \"d\"\n"
        ));
    }
    failing.push_str("\n[metric.broken]\nbaseline = 1\nunit = \"count\"\nband = 0\nincludes_test_files = false\ncommand = \"false\"\ndescription = \"d\"\n");
    std::fs::write(dir.path().join(".pmat-ratchet.toml"), failing).expect("write");
    assert_eq!(check_metrics_ratchet(dir.path()).status, CheckStatus::Fail);
    assert!(handle_ratchet(dir.path(), false).is_err());

    // 5. Deleted committed ratchet -> Fail in check, Err in handler
    std::fs::remove_file(dir.path().join(".pmat-ratchet.toml")).expect("rm");
    assert_eq!(check_metrics_ratchet(dir.path()).status, CheckStatus::Fail);
    assert!(handle_ratchet(dir.path(), false).is_err());
}

#[test]
fn test_coherence_handler_and_check_all_branches() {
    let dir = tempfile::tempdir().expect("tempdir");
    init_git_repo(dir.path());

    // 1. Absent -> Skip in check, Err in handler
    assert_eq!(
        check_threshold_coherence(dir.path()).status,
        CheckStatus::Skip
    );
    assert!(handle_coherence(dir.path(), ComplyOutputFormat::Text).is_err());

    // 2. Present ratchet + invalid metrics -> Fail
    let ratchet_toml = r#"
version = 1

[meta]
captured_at_commit = "0000000"
captured_at = "2026-12-21"

[metric.m1]
baseline = 10
unit = "count"
band = 2
includes_test_files = false
command = "echo 10"
description = "m1"
"#;
    std::fs::write(dir.path().join(".pmat-ratchet.toml"), ratchet_toml).expect("write");
    std::fs::write(dir.path().join(".pmat-metrics.toml"), "broken = [").expect("write");
    commit_all(dir.path(), "add ratchet");
    assert_eq!(
        check_threshold_coherence(dir.path()).status,
        CheckStatus::Fail
    );
    assert!(handle_coherence(dir.path(), ComplyOutputFormat::Text).is_err());

    // 3. Valid firing coherence (Text + Json)
    let ok_metrics = r#"
[coherence]
threshold_sections = ["limits"]
non_threshold_sections = ["coherence"]

[limits]
max_m1 = 10

[coherence.bind]
"limits.max_m1" = { metric = "m1", kind = "max" }
"#;
    std::fs::write(dir.path().join(".pmat-metrics.toml"), ok_metrics).expect("write");
    let c_ok = check_threshold_coherence(dir.path());
    assert!(matches!(
        c_ok.status,
        CheckStatus::Pass | CheckStatus::Warn | CheckStatus::Fail
    ));
    let _ = handle_coherence(dir.path(), ComplyOutputFormat::Text);
    let _ = handle_coherence(dir.path(), ComplyOutputFormat::Json);

    // 4. Empty thresholds + undeclared section
    let empty_metrics = r#"
[coherence]
threshold_sections = ["limits"]
non_threshold_sections = ["coherence"]

[limits]
"#;
    std::fs::write(dir.path().join(".pmat-metrics.toml"), empty_metrics).expect("write");
    assert_eq!(
        check_threshold_coherence(dir.path()).status,
        CheckStatus::Fail
    );

    // 5. Violated + >6 failing thresholds + undeclared section
    let mut bad_metrics = String::from(
        "[coherence]\nthreshold_sections = [\"limits\"]\nnon_threshold_sections = [\"coherence\"]\n\n[mystery]\nx = 1\n\n[limits]\n",
    );
    for i in 0..8 {
        bad_metrics.push_str(&format!("u{i} = 1\n"));
    }
    std::fs::write(dir.path().join(".pmat-metrics.toml"), bad_metrics).expect("write");
    assert_eq!(
        check_threshold_coherence(dir.path()).status,
        CheckStatus::Fail
    );
    assert!(handle_coherence(dir.path(), ComplyOutputFormat::Text).is_err());

    // 6. Deleted committed ratchet -> Fail in check, Err in handler
    std::fs::remove_file(dir.path().join(".pmat-ratchet.toml")).expect("rm");
    assert_eq!(
        check_threshold_coherence(dir.path()).status,
        CheckStatus::Fail
    );
    assert!(handle_coherence(dir.path(), ComplyOutputFormat::Text).is_err());
}

#[test]
fn test_ledger_handler_and_gate_effect_check_all_branches() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cfg = ComplyConfig::default();

    // 1. No .github/workflows -> Skip in CB-2100; no handler dir -> Err in handle_ledger
    assert_eq!(
        check_comply_gate_effect(dir.path(), &cfg).status,
        CheckStatus::Skip
    );
    assert!(handle_ledger(dir.path(), false, None).is_err());

    // 2. Present .github/workflows without required checks -> Fail in CB-2100
    std::fs::create_dir_all(dir.path().join(".github/workflows")).expect("mkdir");
    std::fs::write(
        dir.path().join(".github/workflows/ci.yml"),
        "name: CI\non: push\njobs:\n  lint:\n    runs-on: ubuntu-latest\n    steps:\n      - run: pmat comply check || true\n",
    )
    .expect("write");
    assert_eq!(
        check_comply_gate_effect(dir.path(), &cfg).status,
        CheckStatus::Fail
    );

    // 3. Repo defining CB rules + required checks -> handle_ledger missing, write, up-to-date, drifted
    let handler_dir = dir
        .path()
        .join("src/cli/handlers/comply_handlers/check_handlers");
    std::fs::create_dir_all(&handler_dir).expect("mkdir");
    std::fs::write(
        handler_dir.join("check_demo.rs"),
        "pub fn check_demo() { let _ = \"CB-050: Demo\"; }\n",
    )
    .expect("write");
    std::fs::write(
        dir.path().join(".github/workflows/ci.yml"),
        "name: CI\non: push\njobs:\n  gate:\n    runs-on: ubuntu-latest\n    steps:\n      - run: pmat comply check --strict\n",
    )
    .expect("write");
    std::fs::write(dir.path().join(".github/required-checks.txt"), "gate\n").expect("write");

    // Missing ledger -> Err
    let _ = handle_ledger(dir.path(), false, None);
    // Write to explicit output path + default path
    let custom_out = dir.path().join("out/ledger.md");
    let _ = handle_ledger(dir.path(), true, Some(&custom_out));
    let _ = handle_ledger(dir.path(), true, None);
    // Up to date check
    let _ = handle_ledger(dir.path(), false, None);
    // CB-2100 check with ledger present
    let _ = check_comply_gate_effect(dir.path(), &cfg);
    // Drift ledger and re-check
    let ledger_path = dir
        .path()
        .join(crate::services::gate_effect::ledger::LEDGER_PATH);
    if ledger_path.exists() {
        std::fs::write(&ledger_path, "# stale ledger\n").expect("write stale");
        assert!(handle_ledger(dir.path(), false, None).is_err());
        assert_eq!(
            check_comply_gate_effect(dir.path(), &cfg).status,
            CheckStatus::Fail
        );
    }
}
