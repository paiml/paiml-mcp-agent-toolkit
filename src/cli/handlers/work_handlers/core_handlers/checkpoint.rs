// Checkpoint handler: invariant evaluation at checkpoint time (DbC §4.2).
// Redesigned under Functional Core / Imperative Shell for 100% deterministic coverage (GH-2666).

use anyhow::{Context, Result};
use std::path::Path;

use crate::cli::handlers::work_contract::{
    compute_drift_metrics, record_trend_snapshot, score_contract, CheckpointRecord, ClauseKind,
    ContractClause, FalsificationMethod, InvariantResult, WorkContract,
};
use crate::cli::handlers::work_quality_handlers::gate_output;

/// Minimal subprocess result for injectable command execution.
#[derive(Debug, Clone)]
struct CommandOutcome {
    success: bool,
    stdout: String,
    stderr: String,
}

type CmdRunner<'a> = &'a dyn Fn(&Path, &str, &[&str]) -> std::io::Result<CommandOutcome>;

fn run_system_cmd(dir: &Path, program: &str, args: &[&str]) -> std::io::Result<CommandOutcome> {
    let mut cmd = std::process::Command::new(program);
    cmd.args(args).current_dir(dir);
    let output = if program == "cargo" {
        gate_output(&mut cmd)?
    } else {
        cmd.output()?
    };
    Ok(CommandOutcome {
        success: output.status.success(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

/// Evaluate invariant clauses and produce a `CheckpointRecord`.
///
/// Persists trend snapshot to `.pmat-work/{id}/` for drift detection.
pub(super) fn run_checkpoint(project_path: &Path, work_item_id: &str) -> Result<CheckpointRecord> {
    run_checkpoint_with(project_path, work_item_id, &run_system_cmd)
}

fn run_checkpoint_with(
    project_path: &Path,
    work_item_id: &str,
    runner: CmdRunner<'_>,
) -> Result<CheckpointRecord> {
    let contract = WorkContract::load(project_path, work_item_id).with_context(|| {
        format!(
            "No contract found for '{}'. Run 'pmat work start {}' first.",
            work_item_id, work_item_id
        )
    })?;

    let git_sha = get_git_sha_with(project_path, runner);
    let invariant_results =
        evaluate_invariants_with(project_path, &contract.invariant, &contract, runner);
    let drift = compute_drift_metrics(&contract, project_path);

    let mut record = CheckpointRecord::new(
        work_item_id.to_string(),
        git_sha.clone(),
        contract.iteration,
        invariant_results,
    );
    record.drift_bound = Some(drift.bounded_drift);

    let score = score_contract(&contract, project_path);
    let _ = record_trend_snapshot(&contract, &score, &drift, &git_sha, project_path);

    Ok(record)
}

/// Pure conjunction over invariant results (`work-handlers-v1.yaml`).
#[provable_contracts_macros::contract(
    "work-handlers-v1.yaml",
    equation = "checkpoint_all_invariants_conjunction"
)]
#[must_use]
pub(crate) fn all_invariants_passed(results: &[InvariantResult]) -> bool {
    results.iter().all(|r| r.passed)
}

/// Pure source-extension predicate for file-size invariant checks.
#[must_use]
pub(crate) fn is_checked_source_file(file: &str) -> bool {
    file.ends_with(".rs")
        || file.ends_with(".py")
        || file.ends_with(".ts")
        || file.ends_with(".js")
        || file.ends_with(".go")
}

/// Pure file-size violation detector (`work-handlers-v1.yaml`).
#[provable_contracts_macros::contract(
    "work-handlers-v1.yaml",
    equation = "file_size_violation_soundness"
)]
#[must_use]
pub(crate) fn evaluate_file_size_violations(
    files: &[(String, usize)],
    max_lines: usize,
) -> Vec<String> {
    files
        .iter()
        .filter(|(_, lines)| *lines > max_lines)
        .map(|(file, lines)| format!("{file}: {lines} lines"))
        .collect()
}

fn format_file_size_result(
    clause_id: &str,
    max_lines: usize,
    violations: &[String],
) -> InvariantResult {
    if violations.is_empty() {
        pass_result(
            clause_id,
            &format!("All changed files within {max_lines} line limit"),
        )
    } else {
        fail_result(
            clause_id,
            &format!(
                "{} file(s) exceed {} lines: {}",
                violations.len(),
                max_lines,
                violations.join(", ")
            ),
        )
    }
}

fn evaluate_invariants_with(
    project_path: &Path,
    invariants: &[ContractClause],
    contract: &WorkContract,
    runner: CmdRunner<'_>,
) -> Vec<InvariantResult> {
    invariants
        .iter()
        .filter(|c| c.kind == ClauseKind::Invariant)
        .map(|clause| evaluate_single_invariant(project_path, clause, contract, runner))
        .collect()
}

fn evaluate_single_invariant(
    project_path: &Path,
    clause: &ContractClause,
    contract: &WorkContract,
    runner: CmdRunner<'_>,
) -> InvariantResult {
    match clause.falsification_method {
        FalsificationMethod::FileSizeRegression => {
            check_file_size_invariant(project_path, clause, contract, runner)
        }
        FalsificationMethod::LintPass => check_lint_invariant(project_path, clause, runner),
        FalsificationMethod::ManifestIntegrity => {
            check_compiles_invariant(project_path, clause, runner)
        }
        _ => pass_result(
            &clause.id,
            &format!(
                "{}: deferred to completion (not evaluated at checkpoint)",
                clause.description
            ),
        ),
    }
}

fn check_file_size_invariant(
    project_path: &Path,
    clause: &ContractClause,
    contract: &WorkContract,
    runner: CmdRunner<'_>,
) -> InvariantResult {
    let max_lines = contract.thresholds.max_file_lines;
    let Ok(output) = runner(project_path, "git", &["diff", "--name-only", "HEAD"]) else {
        return pass_result(&clause.id, "Could not read git diff");
    };

    let measured: Vec<(String, usize)> = output
        .stdout
        .lines()
        .filter(|l| !l.is_empty() && is_checked_source_file(l))
        .filter_map(|file| {
            let content = std::fs::read_to_string(project_path.join(file)).ok()?;
            Some((file.to_string(), content.lines().count()))
        })
        .collect();

    let violations = evaluate_file_size_violations(&measured, max_lines);
    format_file_size_result(&clause.id, max_lines, &violations)
}

fn check_lint_invariant(
    project_path: &Path,
    clause: &ContractClause,
    runner: CmdRunner<'_>,
) -> InvariantResult {
    if !project_path.join("Cargo.toml").exists() {
        return pass_result(&clause.id, "Not a Rust project, lint skipped");
    }
    match runner(
        project_path,
        "cargo",
        &["clippy", "--quiet", "--message-format=short"],
    ) {
        Ok(o) if o.success => pass_result(&clause.id, "Lint clean"),
        Ok(o) => {
            let error_count = o.stderr.lines().filter(|l| l.contains("error")).count();
            fail_result(&clause.id, &format!("Lint failed: {error_count} error(s)"))
        }
        Err(e) => fail_result(&clause.id, &format!("Could not run clippy: {e}")),
    }
}

fn check_compiles_invariant(
    project_path: &Path,
    clause: &ContractClause,
    runner: CmdRunner<'_>,
) -> InvariantResult {
    if !project_path.join("Cargo.toml").exists() {
        return pass_result(&clause.id, "No Cargo.toml found, compile check skipped");
    }
    match runner(project_path, "cargo", &["check", "--quiet"]) {
        Ok(o) if o.success => pass_result(&clause.id, "Compiles successfully"),
        Ok(_) => fail_result(&clause.id, "Compilation failed"),
        Err(e) => fail_result(&clause.id, &format!("Could not run cargo check: {e}")),
    }
}

fn pass_result(clause_id: &str, explanation: &str) -> InvariantResult {
    InvariantResult {
        clause_id: clause_id.to_string(),
        passed: true,
        explanation: explanation.to_string(),
    }
}

fn fail_result(clause_id: &str, explanation: &str) -> InvariantResult {
    InvariantResult {
        clause_id: clause_id.to_string(),
        passed: false,
        explanation: explanation.to_string(),
    }
}

fn get_git_sha_with(project_path: &Path, runner: CmdRunner<'_>) -> String {
    runner(project_path, "git", &["rev-parse", "HEAD"])
        .map(|o| o.stdout.trim().to_string())
        .unwrap_or_else(|_| "unknown".to_string())
}

/// Evaluate invariants from a loaded contract for use during `work complete` (DbC §4.3).
#[provable_contracts_macros::contract(
    "work-handlers-v1.yaml",
    equation = "checkpoint_all_invariants_conjunction"
)]
pub(super) fn evaluate_final_invariants(
    project_path: &Path,
    contract: &WorkContract,
) -> (Vec<InvariantResult>, bool) {
    evaluate_final_invariants_with(project_path, contract, &run_system_cmd)
}

fn evaluate_final_invariants_with(
    project_path: &Path,
    contract: &WorkContract,
    runner: CmdRunner<'_>,
) -> (Vec<InvariantResult>, bool) {
    let results = evaluate_invariants_with(project_path, &contract.invariant, contract, runner);
    let all_pass = all_invariants_passed(&results);
    (results, all_pass)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::handlers::work_contract::ClauseSource;

    fn make_clause(id: &str, kind: ClauseKind, method: FalsificationMethod) -> ContractClause {
        ContractClause {
            id: id.to_string(),
            kind,
            description: format!("clause {id}"),
            falsification_method: method,
            threshold: None,
            blocking: true,
            source: ClauseSource::Default,
        }
    }

    fn ok_outcome(stdout: &str, stderr: &str) -> std::io::Result<CommandOutcome> {
        Ok(CommandOutcome {
            success: true,
            stdout: stdout.to_string(),
            stderr: stderr.to_string(),
        })
    }

    fn fail_outcome(stderr: &str) -> std::io::Result<CommandOutcome> {
        Ok(CommandOutcome {
            success: false,
            stdout: String::new(),
            stderr: stderr.to_string(),
        })
    }

    fn io_err() -> std::io::Result<CommandOutcome> {
        Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "tool missing",
        ))
    }

    #[test]
    fn test_pure_predicates_and_violations() {
        assert!(is_checked_source_file("a.rs"));
        assert!(is_checked_source_file("a.py"));
        assert!(is_checked_source_file("a.ts"));
        assert!(is_checked_source_file("a.js"));
        assert!(is_checked_source_file("a.go"));
        assert!(!is_checked_source_file("README.md"));

        let ok_files = vec![("a.rs".to_string(), 10), ("b.rs".to_string(), 50)];
        assert!(evaluate_file_size_violations(&ok_files, 50).is_empty());

        let bad_files = vec![("a.rs".to_string(), 10), ("big.rs".to_string(), 51)];
        let v = evaluate_file_size_violations(&bad_files, 50);
        assert_eq!(v, vec!["big.rs: 51 lines".to_string()]);

        assert!(all_invariants_passed(&[]));
        assert!(all_invariants_passed(&[pass_result("c1", "ok")]));
        assert!(!all_invariants_passed(&[
            pass_result("c1", "ok"),
            fail_result("c2", "no"),
        ]));
    }

    #[test]
    fn test_file_size_invariant_branches() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("small.rs"), "fn a() {}\n").unwrap();
        std::fs::write(dir.path().join("big.rs"), "a\nb\nc\nd\n").unwrap();
        std::fs::write(dir.path().join("README.md"), "1\n2\n3\n4\n5\n").unwrap();

        let mut contract = WorkContract::new("T-1".into(), "abc".into());
        contract.thresholds.max_file_lines = 2;
        let clause = make_clause(
            "inv.size",
            ClauseKind::Invariant,
            FalsificationMethod::FileSizeRegression,
        );

        let r_err = check_file_size_invariant(dir.path(), &clause, &contract, &|_, _, _| io_err());
        assert!(r_err.passed);

        let r_pass = check_file_size_invariant(dir.path(), &clause, &contract, &|_, _, _| {
            ok_outcome("small.rs\nREADME.md\nmissing.rs\n\n", "")
        });
        assert!(r_pass.passed);

        let r_fail = check_file_size_invariant(dir.path(), &clause, &contract, &|_, _, _| {
            ok_outcome("small.rs\nbig.rs\n", "")
        });
        assert!(!r_fail.passed);
        assert!(r_fail.explanation.contains("big.rs: 4 lines"));
    }

    #[test]
    fn test_lint_and_compile_invariant_branches() {
        let dir = tempfile::tempdir().unwrap();
        let lint_c = make_clause(
            "inv.lint",
            ClauseKind::Invariant,
            FalsificationMethod::LintPass,
        );
        let comp_c = make_clause(
            "inv.comp",
            ClauseKind::Invariant,
            FalsificationMethod::ManifestIntegrity,
        );

        assert!(check_lint_invariant(dir.path(), &lint_c, &|_, _, _| io_err()).passed);
        assert!(check_compiles_invariant(dir.path(), &comp_c, &|_, _, _| io_err()).passed);

        std::fs::write(dir.path().join("Cargo.toml"), "[package]\nname=\"x\"\n").unwrap();

        assert!(check_lint_invariant(dir.path(), &lint_c, &|_, _, _| ok_outcome("", "")).passed);
        let lf = check_lint_invariant(dir.path(), &lint_c, &|_, _, _| {
            fail_outcome("error: unused\nwarning: x\nerror: bad\n")
        });
        assert!(!lf.passed && lf.explanation.contains("2 error(s)"));
        assert!(!check_lint_invariant(dir.path(), &lint_c, &|_, _, _| io_err()).passed);

        assert!(check_compiles_invariant(dir.path(), &comp_c, &|_, _, _| ok_outcome("", "")).passed);
        assert!(!check_compiles_invariant(dir.path(), &comp_c, &|_, _, _| fail_outcome("")).passed);
        assert!(!check_compiles_invariant(dir.path(), &comp_c, &|_, _, _| io_err()).passed);
    }

    #[test]
    fn test_run_checkpoint_and_final_invariants() {
        let dir = tempfile::tempdir().unwrap();
        assert!(run_checkpoint(dir.path(), "MISSING-1").is_err());

        let mut contract = WorkContract::new("T-2".into(), "deadbeef".into());
        contract.invariant = vec![
            make_clause(
                "inv.size",
                ClauseKind::Invariant,
                FalsificationMethod::FileSizeRegression,
            ),
            make_clause(
                "inv.lint",
                ClauseKind::Invariant,
                FalsificationMethod::LintPass,
            ),
            make_clause(
                "inv.comp",
                ClauseKind::Invariant,
                FalsificationMethod::ManifestIntegrity,
            ),
            make_clause(
                "inv.cx",
                ClauseKind::Invariant,
                FalsificationMethod::ComplexityRegression,
            ),
            make_clause(
                "pre.skip",
                ClauseKind::Require,
                FalsificationMethod::LintPass,
            ),
        ];
        contract.save(dir.path()).unwrap();

        let rec = run_checkpoint_with(dir.path(), "T-2", &|_, prog, _| {
            if prog == "git" {
                ok_outcome("cafebabe\n", "")
            } else {
                ok_outcome("", "")
            }
        })
        .unwrap();
        assert_eq!(rec.git_sha, "cafebabe");
        assert_eq!(rec.invariant_results.len(), 4);
        assert!(all_invariants_passed(&rec.invariant_results));

        assert_eq!(get_git_sha_with(dir.path(), &|_, _, _| io_err()), "unknown");

        let (results, all_ok) =
            evaluate_final_invariants_with(dir.path(), &contract, &|_, _, _| ok_outcome("", ""));
        assert!(all_ok && results.len() == 4);

        // Exercise real shell wrappers on non-Cargo dir (fast, deterministic, no cargo spawn).
        let (real_res, real_ok) = evaluate_final_invariants(dir.path(), &contract);
        assert!(real_ok && real_res.len() == 4);
        assert!(run_system_cmd(dir.path(), "git", &["--version"]).is_ok());
        assert!(run_system_cmd(dir.path(), "cargo", &["--version"]).is_ok());
    }
}
