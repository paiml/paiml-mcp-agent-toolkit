//! Work quality handlers for unified GitHub/YAML workflow
//!
//! Extracted from work_handlers.rs for file health compliance (CB-040).
//! Contains quality gates and Popper falsification validation.

#![cfg_attr(coverage_nightly, coverage(off))]

use crate::cli::colors as c;
use crate::services::git_test_filter::{self, ChangedModules};
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

use std::time::Duration;

/// Default wall-clock budget for one quality-gate step (#1267).
const GATE_STEP_BUDGET_SECS: u64 = 120;

/// Per-step budget: `PMAT_WORK_GATE_TIMEOUT_SECS` seconds, `0` = unbounded,
/// unset or unparsable = the default.
fn parse_gate_budget(raw: Option<&str>) -> Option<Duration> {
    match raw.and_then(|v| v.trim().parse::<u64>().ok()) {
        Some(0) => None,
        Some(n) => Some(Duration::from_secs(n)),
        None => Some(Duration::from_secs(GATE_STEP_BUDGET_SECS)),
    }
}

fn gate_budget() -> Option<Duration> {
    parse_gate_budget(std::env::var("PMAT_WORK_GATE_TIMEOUT_SECS").ok().as_deref())
}

/// Run a child to completion within `budget`. `None` means it was still running
/// at the deadline and was killed (our own child only); `gate_step_with` fails it.
fn run_bounded_status(
    cmd: &mut std::process::Command,
    budget: Option<Duration>,
) -> Result<Option<std::process::ExitStatus>> {
    let mut child = cmd.spawn().context("Failed to spawn gate step")?;
    let Some(budget) = budget else {
        return Ok(Some(child.wait()?));
    };
    let deadline = std::time::Instant::now() + budget;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Run one gate step within `budget`. A step that overruns is killed and FAILS
/// (a hang is a red gate, never a silent pass); returns whether the step passed.
fn gate_step_with(
    cmd: &mut std::process::Command,
    what: &str,
    budget: Option<Duration>,
) -> Result<bool> {
    match run_bounded_status(cmd, budget)? {
        Some(status) => Ok(status.success()),
        None => {
            println!(
                "      {}",
                c::fail(&format!(
                    "{what}: FAILED - exceeded budget (PMAT_WORK_GATE_TIMEOUT_SECS, 0 = unbounded)"
                ))
            );
            Ok(false)
        }
    }
}

fn gate_step(cmd: &mut std::process::Command, what: &str) -> Result<bool> {
    gate_step_with(cmd, what, gate_budget())
}

/// Capture a child's output within the step budget (#1267). A child that
/// overruns is killed with its process group and reported as a `TimedOut`
/// error, so no caller can read a hang as success.
pub(crate) fn gate_output(
    cmd: &mut std::process::Command,
) -> std::io::Result<std::process::Output> {
    let Some(budget) = gate_budget() else {
        return cmd.output();
    };
    crate::cli::handlers::work_falsification::deny_refresh::run_with_timeout(cmd, budget)?
        .ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                format!(
                    "exceeded budget of {}s (PMAT_WORK_GATE_TIMEOUT_SECS, 0 = unbounded)",
                    budget.as_secs()
                ),
            )
        })
}

/// The `cargo` arguments that test the changed modules.
fn changed_module_test_args(project_path: &Path, changed: &ChangedModules) -> Vec<String> {
    let mut args = git_test_filter::build_test_command(&changed.modules)
        .unwrap_or_else(|| vec!["test".into(), "--lib".into()]);
    // `cargo test --lib` is an error in a package that has only a program.
    let source = project_path.join("src");
    if source.join("main.rs").exists() && !source.join("lib.rs").exists() {
        args.retain(|arg| arg != "--lib");
    }
    if changed.in_member {
        args.insert(1, "--workspace".into());
    }
    args.insert(1, "--quiet".into());
    args
}

/// At most 60 characters. The empty name is the root module, which means the whole crate.
fn short_module_list(modules: &[String]) -> String {
    if modules.iter().any(String::is_empty) {
        return "all".to_string();
    }
    let list = modules.join(", ");
    match list.get(..60) {
        Some(start) if list.len() > 60 => format!("{start}..."),
        _ => list,
    }
}

/// Run git-aware tests for the modules that changed since the commit `since`, or since the
/// last commit when there is no such commit.
/// Returns true if tests passed or were skipped.
fn run_changed_module_tests(project_path: &Path, since: &str) -> Result<bool> {
    use std::process::Command;

    println!("   {}", c::dim("Running tests..."));
    let since = if git_test_filter::has_commit(project_path, since) {
        since
    } else {
        "HEAD"
    };
    let changed = git_test_filter::changed_modules(project_path, since)?;

    if changed.modules.is_empty() {
        let since = since.get(..12).unwrap_or(since);
        let message = format!("No Rust files changed since {since}, so no tests were run");
        println!("      {}", c::skip(&message));
        return Ok(true);
    }

    println!(
        "      {} {}",
        c::label("Testing changed modules:"),
        c::path(&short_module_list(&changed.modules))
    );

    let args = changed_module_test_args(project_path, &changed);
    let outcome = gate_step(
        Command::new("cargo").args(args).current_dir(project_path),
        "Tests",
    )?;
    match outcome {
        true => {
            println!("      {}", c::pass("Tests passed"));
            Ok(true)
        }
        false => {
            println!("      {}", c::fail("Tests failed"));
            Ok(false)
        }
    }
}

/// Run Rust-specific checks: examples compilation and project score.
/// Returns true if all checks passed.
fn run_rust_project_checks(project_path: &PathBuf) -> Result<bool> {
    use std::process::Command;

    if !project_path.join("Cargo.toml").exists() {
        return Ok(true);
    }

    println!("   {}", c::dim("Rust project detected..."));
    let mut passed = true;

    // Check examples
    let examples_dir = project_path.join("examples");
    if examples_dir.exists() && examples_dir.is_dir() {
        println!("      {}", c::dim("Checking examples..."));
        match gate_step(
            Command::new("cargo")
                .args(["test", "--examples", "--no-run"])
                .current_dir(project_path),
            "Examples",
        )? {
            true => println!("      {}", c::pass("Examples compile")),
            false => {
                println!("      {}", c::fail("Examples failed to compile"));
                passed = false;
            }
        }
    }

    // Capture rust-project-score
    println!("      {}", c::dim("Capturing rust-project-score..."));
    let score_run = gate_output(
        Command::new("pmat")
            .args(["rust-project-score", "--format", "json"])
            .current_dir(project_path),
    );
    if let Err(e) = &score_run {
        println!(
            "      {}",
            c::warn(&format!(
                "Rust Project Score NOT MEASURED: {e} (continuing)"
            ))
        );
    }
    if let Ok(output) = score_run {
        if output.status.success() {
            if let Ok(json) = serde_json::from_slice::<serde_json::Value>(&output.stdout) {
                if let Some(score) = json.get("total_earned").and_then(|v| v.as_f64()) {
                    println!(
                        "      {}",
                        c::pass(&format!(
                            "Rust Project Score: {}",
                            c::score(score, 134.0, 80.0, 60.0)
                        ))
                    );
                }
            }
        } else {
            println!(
                "      {}",
                c::warn("Failed to capture rust-project-score (continuing)")
            );
        }
    }

    Ok(passed)
}

/// Validate golden traces via renacer if baseline exists.
/// Returns true if validation passed or was skipped.
fn run_golden_trace_validation(project_path: &PathBuf) -> Result<bool> {
    use std::process::Command;

    if !project_path.join("renacer.toml").exists() {
        return Ok(true);
    }

    let baseline_dir = project_path.join("golden_traces").join("baseline");
    if !baseline_dir.exists() {
        println!("   {}", c::skip("Golden traces config found, no baseline yet (run: renacer validate --generate golden_traces/baseline -- ./target/release/pmat --help)"));
        return Ok(true);
    }

    println!("   {}", c::dim("Golden traces detected..."));
    let mut cmd = Command::new("renacer");
    cmd.args([
        "validate",
        "--baseline",
        baseline_dir.to_str().unwrap_or("golden_traces/baseline"),
        "--ignore-timing",
        "--",
        "./target/release/pmat",
        "--help",
    ])
    .current_dir(project_path);
    match run_bounded_status(&mut cmd, gate_budget()) {
        Ok(None) => {
            println!(
                "      {}",
                c::fail("Golden traces: FAILED - exceeded budget (PMAT_WORK_GATE_TIMEOUT_SECS, 0 = unbounded)")
            );
            Ok(false)
        }
        Ok(Some(status)) if status.success() => {
            println!("      {}", c::pass("Golden traces match"));
            Ok(true)
        }
        Ok(Some(status)) if status.code() == Some(2) => {
            println!("      {}", c::skip("No golden baseline yet"));
            Ok(true)
        }
        Ok(Some(_)) => {
            println!("      {}", c::fail("Golden traces diverged"));
            Ok(false)
        }
        Err(_) => {
            println!(
                "      {}",
                c::warn("renacer not installed (skipping golden trace validation)")
            );
            Ok(true)
        }
    }
}

/// Run cargo clippy. Returns true if no warnings.
fn run_clippy_check(project_path: &PathBuf) -> Result<bool> {
    use std::process::Command;

    println!("   {}", c::dim("Running clippy..."));
    match gate_step(
        Command::new("cargo")
            .args(["clippy", "--lib", "--quiet", "--", "-D", "warnings"])
            .current_dir(project_path),
        "Clippy",
    )? {
        true => {
            println!("      {}", c::pass("No clippy warnings"));
            Ok(true)
        }
        false => {
            println!("      {}", c::fail("Clippy warnings found"));
            Ok(false)
        }
    }
}

/// The same, with the tests of everything that changed since the commit `since`.
pub(crate) async fn run_quality_gates_since(project_path: &PathBuf, since: &str) -> Result<bool> {
    let tests_ok = run_changed_module_tests(project_path, since)?;
    let rust_ok = run_rust_project_checks(project_path)?;
    let traces_ok = run_golden_trace_validation(project_path)?;
    let clippy_ok = run_clippy_check(project_path)?;

    // Refresh agent context index for future searches (non-blocking)
    refresh_agent_context_index(project_path);

    println!();
    Ok(tests_ok && rust_ok && traces_ok && clippy_ok)
}

/// Refresh agent context index after quality gates pass.
/// Non-blocking: failures are logged but don't block quality gates.
fn refresh_agent_context_index(project_path: &PathBuf) {
    use crate::services::agent_context::AgentContextIndex;

    let index_path = project_path.join(".pmat/context.idx");
    match AgentContextIndex::build(project_path) {
        Ok(index) => {
            if let Err(e) = index.save(&index_path) {
                eprintln!(
                    "   {}",
                    c::warn(&format!("Agent context index save failed: {}", e))
                );
            } else {
                let m = index.manifest();
                println!(
                    "   {} {} functions in {} files",
                    c::pass("Agent context index refreshed:"),
                    c::number(&format!("{}", m.function_count)),
                    c::number(&format!("{}", m.file_count))
                );
            }
        }
        Err(e) => {
            eprintln!(
                "   {}",
                c::warn(&format!("Agent context index build failed: {}", e))
            );
        }
    }
}

/// PMAT-1317 — this file measured 0 of 263 lines covered. The subprocess
/// wrappers (`cargo test`, `cargo clippy`, `renacer`) stay untested here on
/// purpose: a nested cargo inside `cargo test` is the 75-second trap PMAT-1313
/// removed from `handle_localize`. The three functions below are pure
/// filesystem logic, and testing them found two falsifiers that pass on
/// MISSING evidence — recorded as PMAT-1320, pinned below so a fix changes a test.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_overrunning_gate_step_is_reported_failed() {
        let mut cmd = std::process::Command::new("sleep");
        cmd.arg("5");
        let ok = gate_step_with(&mut cmd, "t", Some(Duration::from_millis(100)))
            .expect("a spawnable step runs to a verdict");
        assert!(!ok, "a step that exceeds its budget must fail, not pass");
        let mut fast = std::process::Command::new("true");
        assert!(gate_step_with(&mut fast, "t", Some(Duration::from_secs(5)))
            .expect("a fast step runs to a verdict"));
    }

    #[test]
    fn bounded_status_kills_a_child_that_outlives_its_budget() {
        let mut cmd = std::process::Command::new("sleep");
        cmd.arg("30");
        let t = std::time::Instant::now();
        let out = run_bounded_status(&mut cmd, Some(std::time::Duration::from_millis(200)))
            .expect("spawn");
        assert!(
            out.is_none(),
            "a timed-out step yields no status (gate_step_with then fails it)"
        );
        assert!(t.elapsed().as_secs() < 10, "must return near the budget");
    }

    #[test]
    fn bounded_status_returns_the_status_of_a_fast_child() {
        let mut cmd = std::process::Command::new("true");
        let st = run_bounded_status(&mut cmd, Some(std::time::Duration::from_secs(30)))
            .expect("spawn")
            .expect("finished");
        assert!(st.success());
        let mut cmd = std::process::Command::new("false");
        let st = run_bounded_status(&mut cmd, None)
            .expect("spawn")
            .expect("finished");
        assert!(!st.success());
    }

    #[test]
    fn gate_budget_parses_default_override_and_unbounded() {
        assert_eq!(
            parse_gate_budget(None),
            Some(std::time::Duration::from_secs(120))
        );
        assert_eq!(
            parse_gate_budget(Some("45")),
            Some(std::time::Duration::from_secs(45))
        );
        assert_eq!(parse_gate_budget(Some("0")), None);
        assert_eq!(
            parse_gate_budget(Some("junk")),
            Some(std::time::Duration::from_secs(120))
        );
    }

    fn trend(values: &[f64]) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().expect("tempdir");
        let p = dir.path().join("test-coverage.json");
        let entries: Vec<serde_json::Value> = values
            .iter()
            .map(|v| serde_json::json!({ "value": v }))
            .collect();
        std::fs::write(&p, serde_json::to_string(&entries).expect("json")).expect("write");
        (dir, p)
    }

    fn project_with_trend(values: Option<&[f64]>) -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        if let Some(v) = values {
            let d = dir.path().join(".pmat-metrics/trends");
            std::fs::create_dir_all(&d).expect("mkdir");
            let entries: Vec<serde_json::Value> = v
                .iter()
                .map(|x| serde_json::json!({ "value": x }))
                .collect();
            std::fs::write(
                d.join("test-coverage.json"),
                serde_json::to_string(&entries).expect("json"),
            )
            .expect("write");
        }
        dir
    }
}
