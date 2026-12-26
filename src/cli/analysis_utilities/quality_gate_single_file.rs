/// Handles quality gate checks for a single file
#[allow(clippy::too_many_arguments)]
async fn handle_single_file_quality_gate(
    project_path: PathBuf,
    single_file: PathBuf,
    format: QualityGateOutputFormat,
    exit_on_violation: bool,
    checks: Vec<QualityCheckType>,
    max_complexity_p99: u32,
    output: Option<PathBuf>,
    perf: bool,
) -> Result<()> {
    use std::time::Instant;
    crate::status_eprintln!("📄 Analyzing single file: {}", single_file.display());

    // A file that does not parse cannot be given a quality verdict. Without this
    // the CLI reported "✅ Quality Gate: PASSED / Total Violations: 0" for
    // `def f(:` in a .py file, while the MCP `quality_gate` tool — which gained
    // the guard first — refused the very same file. Same binary, same input,
    // opposite answers.
    crate::tdg::ensure_parseable(&single_file)?;

    let mut violations = Vec::new();
    let mut results = QualityGateResults::default();

    // Determine which checks to run (default to All if none specified)
    let checks_to_run = if checks.is_empty() {
        vec![QualityCheckType::All]
    } else {
        checks
    };

    // Run checks on the single file
    let check_start = if perf { Some(Instant::now()) } else { None };

    run_single_file_checks(
        &project_path,
        &single_file,
        &checks_to_run,
        max_complexity_p99,
        &mut violations,
        &mut results,
    )
    .await?;

    if let Some(start) = check_start {
        let duration = start.elapsed();
        crate::status_eprintln!("\n⏱️  File analysis took: {:.3}s", duration.as_secs_f64());
    }

    // Calculate overall status — THE rule, shared with the project gate and the
    // MCP tool (see `violations_pass`). Was `violations.is_empty()`.
    results.passed = violations_pass(&violations);
    results.total_violations = violations.len();
    results.blocking_violations = blocking_violation_count(&violations);
    // `results.violations` shipped as a permanently-empty array beside
    // `total_violations: 1`, exactly as the project gate did before #196.
    results.set_violation_lines(&violations);

    // Format and output results
    output_single_file_results(&single_file, &results, &violations, format, output).await?;

    enforce_strict_exit_after_checks(&project_path)?;

    // Handle exit status
    handle_quality_gate_exit_status(exit_on_violation, results.passed);

    Ok(())
}

/// Runs quality checks on a single file
async fn run_single_file_checks(
    project_path: &Path,
    single_file: &Path,
    checks_to_run: &[QualityCheckType],
    max_complexity_p99: u32,
    violations: &mut Vec<QualityViolation>,
    results: &mut QualityGateResults,
) -> Result<()> {
    for check in checks_to_run {
        if matches!(check, QualityCheckType::All) {
            run_all_single_file_checks(
                project_path,
                single_file,
                max_complexity_p99,
                violations,
                results,
            )
            .await?;
        } else {
            execute_single_file_check(
                check,
                project_path,
                single_file,
                max_complexity_p99,
                violations,
                results,
            )
            .await?;
        }
    }
    record_single_file_scope(results, checks_to_run);
    Ok(())
}

/// Records what a single-file run examined and ran (GH-1937).
///
/// `files_examined` and `checks_run` used to keep their defaults (`0`, `[]`)
/// while the checks ran, so a run that read one file claimed it read none.
/// `checks_run` names only checks that executed: `All` expands to the four a
/// single file can answer, and skipped project-wide checks are omitted.
fn record_single_file_scope(results: &mut QualityGateResults, checks: &[QualityCheckType]) {
    let mut ran: Vec<String> = Vec::new();
    for check in checks {
        let expanded: Vec<QualityCheckType> = match check {
            QualityCheckType::All => vec![
                QualityCheckType::Complexity,
                QualityCheckType::DeadCode,
                QualityCheckType::Satd,
                QualityCheckType::Security,
            ],
            QualityCheckType::Complexity
            | QualityCheckType::DeadCode
            | QualityCheckType::Satd
            | QualityCheckType::Security => vec![check.clone()],
            _ => Vec::new(),
        };
        for c in expanded {
            let name = format!("{c:?}");
            if !ran.contains(&name) {
                ran.push(name);
            }
        }
    }
    results.files_examined = 1;
    results.checks_run = ran;
}

/// Extract Method: Execute a specific single file check
async fn execute_single_file_check(
    check: &QualityCheckType,
    project_path: &Path,
    single_file: &Path,
    max_complexity_p99: u32,
    violations: &mut Vec<QualityViolation>,
    results: &mut QualityGateResults,
) -> Result<()> {
    let outcome = catch_check(check, async {
        match check {
            QualityCheckType::Complexity => {
                run_single_file_complexity_check(
                    project_path,
                    single_file,
                    max_complexity_p99,
                    violations,
                    results,
                )
                .await
            }
            QualityCheckType::DeadCode => {
                run_single_file_dead_code_check(project_path, single_file, violations, results)
                    .await
            }
            QualityCheckType::Satd => {
                run_single_file_satd_check(project_path, single_file, violations, results).await
            }
            QualityCheckType::Security => {
                run_single_file_security_check(project_path, single_file, violations, results).await
            }
            _ => {
                handle_unsupported_single_file_check(check);
                Ok(())
            }
        }
    })
    .await;
    settle_check(check, single_file, outcome, violations, results)
}

/// Extract Method: Handle unsupported single file check types
fn handle_unsupported_single_file_check(check: &QualityCheckType) {
    eprintln!("⚠️  Skipping {check} check - not applicable to single file");
}

/// Runs all single file checks.
///
/// The four checks of the suite a single file can answer, shared with the MCP
/// `quality_gate` tool through [`run_gate_suite`]. The other five are
/// project-wide; this function skips them in silence and its MCP caller
/// discloses them, because a check that did not run has not passed.
///
/// # Errors
/// Propagates any individual check's failure.
pub async fn run_all_single_file_checks(
    project_path: &Path,
    single_file: &Path,
    max_complexity_p99: u32,
    violations: &mut Vec<QualityViolation>,
    results: &mut QualityGateResults,
) -> Result<()> {
    for check in file_suite_checks() {
        execute_single_file_check(
            &check,
            project_path,
            single_file,
            max_complexity_p99,
            violations,
            results,
        )
        .await?;
    }
    Ok(())
}

/// Runs complexity check on a single file
async fn run_single_file_complexity_check(
    project_path: &Path,
    single_file: &Path,
    max_complexity_p99: u32,
    violations: &mut Vec<QualityViolation>,
    results: &mut QualityGateResults,
) -> Result<()> {
    if !crate::cli::progress::quiet_mode_enabled() {
        eprint!("  🔍 Checking complexity...");
    }
    use crate::cli::language_analyzer::Language;
    if Language::from_path(single_file) == Language::Unknown {
        let reason = "pmat does not measure the complexity of this kind of file";
        crate::status_eprintln!(" not applicable ({reason})");
        results.not_applicable.push(UnmeasuredCheck {
            check: "complexity".to_string(),
            path: single_file.display().to_string(),
            reason: reason.to_string(),
        });
        return Ok(());
    }
    let violations_found =
        check_single_file_complexity(project_path, single_file, max_complexity_p99).await?;
    results.complexity_violations = violations_found.len();
    crate::status_eprintln!(" {} violations found", results.complexity_violations);
    if Language::from_path(single_file) != Language::Rust {
        results.not_applicable.push(UnmeasuredCheck {
            check: "cognitive-complexity".to_string(),
            path: single_file.display().to_string(),
            reason: "for a single file it is checked in Rust code only".to_string(),
        });
    }
    violations.extend(violations_found);
    Ok(())
}

/// Runs dead code check on a single file
async fn run_single_file_dead_code_check(
    project_path: &Path,
    single_file: &Path,
    violations: &mut Vec<QualityViolation>,
    results: &mut QualityGateResults,
) -> Result<()> {
    if !crate::cli::progress::quiet_mode_enabled() {
        eprint!("  🔍 Checking dead code...");
    }
    let violations_found = check_single_file_dead_code(project_path, single_file).await?;
    results.dead_code_violations = violations_found.len();
    crate::status_eprintln!(" {} violations found", results.dead_code_violations);
    violations.extend(violations_found);
    Ok(())
}

/// Runs SATD check on a single file
async fn run_single_file_satd_check(
    project_path: &Path,
    single_file: &Path,
    violations: &mut Vec<QualityViolation>,
    results: &mut QualityGateResults,
) -> Result<()> {
    if !crate::cli::progress::quiet_mode_enabled() {
        eprint!("  🔍 Checking SATD...");
    }
    let violations_found = check_satd_file(project_path, single_file).await?;
    results.satd_violations = violations_found.len();
    crate::status_eprintln!(" {} violations found", results.satd_violations);
    violations.extend(violations_found);
    Ok(())
}

/// Runs security check on a single file
async fn run_single_file_security_check(
    project_path: &Path,
    single_file: &Path,
    violations: &mut Vec<QualityViolation>,
    results: &mut QualityGateResults,
) -> Result<()> {
    if !crate::cli::progress::quiet_mode_enabled() {
        eprint!("  🔍 Checking security...");
    }
    let violations_found = check_single_file_security(project_path, single_file).await?;
    results.security_violations = violations_found.len();
    crate::status_eprintln!(" {} violations found", results.security_violations);
    violations.extend(violations_found);
    Ok(())
}

/// Formats and outputs single file results
async fn output_single_file_results(
    single_file: &Path,
    results: &QualityGateResults,
    violations: &[QualityViolation],
    format: QualityGateOutputFormat,
    output: Option<PathBuf>,
) -> Result<()> {
    let output_content = format_single_file_output(single_file, results, violations, format)?;

    if let Some(output_path) = output {
        std::fs::write(output_path, &output_content)?;
    } else {
        println!("{output_content}");
    }

    Ok(())
}

/// Formats single file output based on the requested format
fn format_single_file_output(
    single_file: &Path,
    results: &QualityGateResults,
    violations: &[QualityViolation],
    format: QualityGateOutputFormat,
) -> Result<String> {
    let caught = crate::utils::verdict_hygiene::caught_panics_snapshot();
    match format {
        QualityGateOutputFormat::Json => Ok(serde_json::to_string_pretty(&json!({
            "file": single_file,
            "passed": results.passed,
            "results": results,
            "violations": violations,
            "caught": caught,
        }))?),
        QualityGateOutputFormat::CanonicalJson => {
            let mut sorted = violations.to_vec();
            sorted.sort_by(|a, b| {
                (&a.file, a.line, &a.check_type, &a.severity, &a.message)
                    .cmp(&(&b.file, b.line, &b.check_type, &b.severity, &b.message))
            });
            Ok(crate::utils::canonical_json::to_canonical_json_pretty(
                json!({
                    "file": single_file,
                    "passed": results.passed,
                    "results": results,
                    "violations": sorted,
                    "caught": caught,
                }),
            )?)
        }
        QualityGateOutputFormat::Junit => format_qg_as_junit(violations),
        QualityGateOutputFormat::Summary
        | QualityGateOutputFormat::Markdown
        | QualityGateOutputFormat::Detailed
        | QualityGateOutputFormat::Human => {
            Ok(format_single_file_summary(single_file, results, violations))
        }
    }
}
