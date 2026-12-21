// Fast, isolated TempDir unit tests for CB-2100/2101/2102 comply handlers & checks (GH-2666, PR-3).
// Uses `.expect(...)` throughout; deterministic <0.1s execution without spawning cargo or touching real repo.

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
    std::fs::write(dir.join("README.md"), "# demo\n").expect("readme");
    commit_all(dir, "init");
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

fn head_sha(dir: &Path) -> String {
    let out = Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .current_dir(dir)
        .output()
        .expect("git rev-parse");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[test]
fn test_ratchet_handler_and_check_all_branches() {
    let dir = tempfile::tempdir().expect("tempdir");
    init_git_repo(dir.path());
    let sha = head_sha(dir.path());

    // 1. Absent -> Skip in check, Err in handler
    assert_eq!(check_metrics_ratchet(dir.path()).status, CheckStatus::Skip);
    assert!(handle_ratchet(dir.path(), false).is_err());

    // 2. Invalid TOML -> Fail in check, Err in handler (both check and lower paths)
    std::fs::write(dir.path().join(".pmat-ratchet.toml"), "not valid = [toml").expect("write");
    assert_eq!(check_metrics_ratchet(dir.path()).status, CheckStatus::Fail);
    assert!(handle_ratchet(dir.path(), false).is_err());
    assert!(handle_ratchet(dir.path(), true).is_err());

    // 3. Valid passing ratchet (observed 5 <= baseline 10 -> lowerable, then nothing to lower)
    let passing_toml = format!(
        r#"version = 1

[meta]
captured_at_commit = "{sha}"
captured_at = "2026-12-21"

[metric.demo_count]
baseline = 10
unit = "count"
band = 2
includes_test_files = false
command = "echo 5"
description = "demo"

[coherence]
threshold_sections = []

[coherence.non_threshold_sections]
"#
    );
    std::fs::write(dir.path().join(".pmat-ratchet.toml"), &passing_toml).expect("write");
    commit_all(dir.path(), "add ratchet");

    let chk = check_metrics_ratchet(dir.path());
    assert_eq!(chk.status, CheckStatus::Pass, "msg={}", chk.message);
    handle_ratchet(dir.path(), false).expect("ratchet holds");
    handle_ratchet(dir.path(), true).expect("lower 10 -> 5");
    handle_ratchet(dir.path(), true).expect("nothing left to lower");
    commit_all(dir.path(), "lower ratchet");

    // 4. Unjustified raise + regressed ratchet + failing command hole + >6 failures truncation
    let mut failing = format!(
        "version = 1\n\n[meta]\ncaptured_at_commit = \"{sha}\"\ncaptured_at = \"2026-12-21\"\n\
         \n[metric.demo_count]\nbaseline = 99\nunit = \"count\"\nband = 0\nincludes_test_files = false\ncommand = \"echo 5\"\ndescription = \"raised\"\n"
    );
    for i in 0..8 {
        failing.push_str(&format!(
            "\n[metric.m{i}]\nbaseline = 1\nunit = \"count\"\nband = 0\nincludes_test_files = false\ncommand = \"echo 99\"\ndescription = \"d\"\n"
        ));
    }
    failing.push_str("\n[metric.broken]\nbaseline = 1\nunit = \"count\"\nband = 0\nincludes_test_files = false\ncommand = \"false\"\ndescription = \"d\"\n\n[coherence]\nthreshold_sections = []\n\n[coherence.non_threshold_sections]\n");
    std::fs::write(dir.path().join(".pmat-ratchet.toml"), failing).expect("write");
    assert_eq!(check_metrics_ratchet(dir.path()).status, CheckStatus::Fail);
    assert!(handle_ratchet(dir.path(), false).is_err());

    // 5. Non-git dir with .pmat-ratchet.toml -> populates report.holes (line 53)
    let nogit = tempfile::tempdir().expect("nogit");
    std::fs::write(nogit.path().join(".pmat-ratchet.toml"), &passing_toml).expect("write");
    let _ = handle_ratchet(nogit.path(), false);
    let _ = check_metrics_ratchet(nogit.path());

    // 6. Deleted committed ratchet -> Fail in check, Err in handler
    std::fs::remove_file(dir.path().join(".pmat-ratchet.toml")).expect("rm");
    assert_eq!(check_metrics_ratchet(dir.path()).status, CheckStatus::Fail);
    assert!(handle_ratchet(dir.path(), false).is_err());
}

#[test]
fn test_coherence_handler_and_check_all_branches() {
    let dir = tempfile::tempdir().expect("tempdir");
    init_git_repo(dir.path());
    let sha = head_sha(dir.path());

    // 1. Absent -> Skip in check, Err in handler
    assert_eq!(
        check_threshold_coherence(dir.path()).status,
        CheckStatus::Skip
    );
    assert!(handle_coherence(dir.path(), ComplyOutputFormat::Text).is_err());

    // 2. Present ratchet + invalid metrics -> Fail
    let ratchet_toml = format!(
        r#"version = 1

[meta]
captured_at_commit = "{sha}"
captured_at = "2026-12-21"

[metric.m1]
baseline = 10
unit = "count"
band = 2
includes_test_files = false
command = "echo 10"
description = "m1"

[coherence]
threshold_sections = ["limits"]

[coherence.non_threshold_sections]
switches = "boolean flags"

[coherence.binding."limits.max_m1"]
kind = "gate"
metric = "m1"
direction = "max"
"#
    );
    std::fs::write(dir.path().join(".pmat-ratchet.toml"), &ratchet_toml).expect("write");
    std::fs::write(dir.path().join(".pmat-metrics.toml"), "broken = [").expect("write");
    commit_all(dir.path(), "add ratchet");
    assert_eq!(
        check_threshold_coherence(dir.path()).status,
        CheckStatus::Fail
    );
    assert!(handle_coherence(dir.path(), ComplyOutputFormat::Text).is_err());

    // 3. Valid firing coherence (Text + Json) -> Pass
    std::fs::write(
        dir.path().join(".pmat-metrics.toml"),
        "[limits]\nmax_m1 = 10\n\n[switches]\nenabled = true\n",
    )
    .expect("write");
    let c_ok = check_threshold_coherence(dir.path());
    assert_eq!(c_ok.status, CheckStatus::Pass, "msg={}", c_ok.message);
    handle_coherence(dir.path(), ComplyOutputFormat::Text).expect("text ok");
    handle_coherence(dir.path(), ComplyOutputFormat::Json).expect("json ok");

    // 4. Empty thresholds (only non-threshold section) -> Fail in check
    std::fs::write(
        dir.path().join(".pmat-metrics.toml"),
        "[switches]\nenabled = true\n",
    )
    .expect("write");
    assert_eq!(
        check_threshold_coherence(dir.path()).status,
        CheckStatus::Fail
    );

    // 5. Vacuous (Warn) vs Violated + >6 failing thresholds + undeclared section (Fail)
    std::fs::write(
        dir.path().join(".pmat-metrics.toml"),
        "[limits]\nmax_m1 = 10000\n",
    )
    .expect("write");
    let _ = check_threshold_coherence(dir.path());

    let mut bad_metrics = String::from("[mystery]\nx = 1\n\n[limits]\nmax_m1 = 1\n");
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

    // 2. Present .github/workflows with neutered step -> Fail in CB-2100
    std::fs::create_dir_all(dir.path().join(".github/workflows")).expect("mkdir");
    std::fs::write(
        dir.path().join(".github/workflows/ci.yml"),
        "name: CI\non: push\njobs:\n  lint:\n    runs-on: ubuntu-latest\n    steps:\n      - name: comply\n        run: pmat comply check || true\n",
    )
    .expect("write");
    assert_eq!(
        check_comply_gate_effect(dir.path(), &cfg).status,
        CheckStatus::Fail
    );

    // 3. Empty handler_dir -> required::resolve Err, then ledger::render Err
    let handler_dir = dir
        .path()
        .join("src/cli/handlers/comply_handlers/check_handlers");
    std::fs::create_dir_all(&handler_dir).expect("mkdir");
    assert!(handle_ledger(dir.path(), false, None).is_err());
    std::fs::write(
        dir.path().join(".github/workflows/ci.yml"),
        "name: CI\non: push\njobs:\n  gate:\n    runs-on: ubuntu-latest\n    steps:\n      - name: comply\n        run: pmat comply check --strict\n",
    )
    .expect("write");
    std::fs::write(
        dir.path().join(".github/required-status-checks.txt"),
        "gate\n",
    )
    .expect("write");
    assert!(handle_ledger(dir.path(), false, None).is_err());
    assert_eq!(
        check_comply_gate_effect(dir.path(), &cfg).status,
        CheckStatus::Fail
    );

    // 4. Repo defining CB rules + required checks in .pmat.yaml -> handle_ledger missing, write, up-to-date, drifted
    std::fs::write(
        handler_dir.join("check_builders_demo.rs"),
        "pub fn check_demo() { let _ = \"CB-050: Demo\"; filter_check_by_config(\"cb-050\", x); }\n",
    )
    .expect("write");
    std::fs::write(
        dir.path().join(".pmat.yaml"),
        "comply:\n  checks:\n    cb-050:\n      severity: error\n",
    )
    .expect("write");

    let loaded_cfg = crate::models::comply_config::PmatYamlConfig::load(dir.path())
        .expect("load yaml")
        .comply;
    assert!(handle_ledger(dir.path(), false, None).is_err());
    let custom_out = dir.path().join("out/ledger.md");
    handle_ledger(dir.path(), false, Some(&custom_out)).expect("write via output");
    // Missing ledger branch in check_comply_gate_effect
    assert_eq!(
        check_comply_gate_effect(dir.path(), &loaded_cfg).status,
        CheckStatus::Fail
    );
    handle_ledger(dir.path(), true, None).expect("write default");
    handle_ledger(dir.path(), false, None).expect("up to date");
    // Passing CB-2100 check with up-to-date ledger -> hits gate_effect_pass_message
    let pass_chk = check_comply_gate_effect(dir.path(), &loaded_cfg);
    assert_eq!(
        pass_chk.status,
        CheckStatus::Pass,
        "msg={}",
        pass_chk.message
    );

    let ledger_path = dir
        .path()
        .join(crate::services::gate_effect::ledger::LEDGER_PATH);
    std::fs::write(&ledger_path, "# stale ledger\n").expect("write stale");
    assert!(handle_ledger(dir.path(), false, None).is_err());
    assert_eq!(
        check_comply_gate_effect(dir.path(), &cfg).status,
        CheckStatus::Fail
    );

    // Neutered step under a required context so gate_effect_fail_message covers neutered()
    std::fs::write(
        dir.path().join(".github/workflows/ci.yml"),
        "name: CI\non: push\njobs:\n  gate:\n    runs-on: ubuntu-latest\n    steps:\n      - name: comply\n        run: pmat comply check || true\n",
    )
    .expect("write");
    assert_eq!(
        check_comply_gate_effect(dir.path(), &cfg).status,
        CheckStatus::Fail
    );
}
