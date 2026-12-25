/// Pure-compute classifier extracted for R5 testability (per spec §4.7).
/// Maps a coverage percentage to a CheckStatus tier.
/// - >= 80%: Pass
/// - >= 60%: Warn
/// - else: Fail
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
fn classify_coverage_status(coverage: f64) -> CheckStatus {
    if coverage >= 80.0 {
        CheckStatus::Pass
    } else if coverage >= 60.0 {
        CheckStatus::Warn
    } else {
        CheckStatus::Fail
    }
}

/// Pure-compute classifier extracted for R5 testability.
/// Maps complexity-violation count to a CheckStatus tier.
/// - 0 violations: Pass
/// - 1..=5: Warn
/// - >5: Fail
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
fn classify_complexity_status(violations: usize) -> CheckStatus {
    if violations == 0 {
        CheckStatus::Pass
    } else if violations <= 5 {
        CheckStatus::Warn
    } else {
        CheckStatus::Fail
    }
}

/// Pure-compute classifier extracted for R5 testability.
/// Maps SATD totals to a CheckStatus tier.
/// - 0 total: Pass
/// - 0 high-severity (any total): Warn
/// - else: Fail
#[provable_contracts_macros::contract("health-debt-v1.yaml", equation = "debt_status_fail")]
#[provable_contracts_macros::contract("health-debt-v1.yaml", equation = "debt_status_pass")]
fn classify_satd_status(total: usize, high_severity: usize) -> CheckStatus {
    if total == 0 {
        CheckStatus::Pass
    } else if high_severity == 0 {
        CheckStatus::Warn
    } else {
        CheckStatus::Fail
    }
}

/// Run build health check
async fn run_build_check(project_dir: &PathBuf) -> Result<HealthCheck> {
    use crate::cli::progress::ProgressIndicator;

    // Check if Cargo.toml exists
    let cargo_toml = project_dir.join("Cargo.toml");

    if !cargo_toml.exists() {
        return Ok(HealthCheck {
            name: "Build".to_string(),
            status: CheckStatus::Skip,
            message: "No Cargo.toml found".to_string(),
            details: None,
        });
    }

    // Show progress for build check
    let progress = ProgressIndicator::new("Running build check...");

    // Try to build
    let start = std::time::Instant::now();
    let output = tokio::process::Command::new("cargo")
        .arg("check")
        .arg("--quiet")
        .current_dir(project_dir)
        .output()
        .await?;
    let duration = start.elapsed();

    if output.status.success() {
        progress.finish_with_message(&format!(
            "Build check passed ({:.1}s)",
            duration.as_secs_f64()
        ));
        Ok(HealthCheck {
            name: "Build".to_string(),
            status: CheckStatus::Pass,
            message: "Project builds successfully".to_string(),
            details: None,
        })
    } else {
        progress.finish_with_error("Build check failed");
        let stderr = String::from_utf8_lossy(&output.stderr);
        Ok(HealthCheck {
            name: "Build".to_string(),
            status: CheckStatus::Fail,
            message: "Build failed".to_string(),
            details: Some(stderr.lines().take(5).collect::<Vec<_>>().join("\n")),
        })
    }
}

/// Run test health check
async fn run_test_check(project_dir: &PathBuf) -> Result<HealthCheck> {
    use crate::cli::progress::ProgressIndicator;

    let progress = ProgressIndicator::new("Running tests...");
    let start = std::time::Instant::now();

    let output = tokio::process::Command::new("cargo")
        .arg("test")
        .arg("--quiet")
        .arg("--no-fail-fast")
        .current_dir(project_dir)
        .output()
        .await?;

    let duration = start.elapsed();

    if output.status.success() {
        progress.finish_with_message(&format!("Tests passed ({:.1}s)", duration.as_secs_f64()));
        Ok(HealthCheck {
            name: "Tests".to_string(),
            status: CheckStatus::Pass,
            message: "All tests passing".to_string(),
            details: None,
        })
    } else {
        progress.finish_with_error("Tests failed");
        Ok(HealthCheck {
            name: "Tests".to_string(),
            status: CheckStatus::Fail,
            message: "Some tests failing".to_string(),
            details: None,
        })
    }
}

/// Run coverage health check
async fn run_coverage_check(project_dir: &PathBuf) -> Result<HealthCheck> {
    use crate::cli::progress::ProgressIndicator;

    let progress = ProgressIndicator::new("Running coverage check...");
    let start = std::time::Instant::now();

    // Use cargo llvm-cov to get coverage
    let output = tokio::process::Command::new("cargo")
        .arg("llvm-cov")
        .arg("--quiet")
        .arg("--summary-only")
        .current_dir(project_dir)
        .output()
        .await;

    let duration = start.elapsed();

    let check = match &output {
        Ok(result) => coverage_health(
            result.status.success(),
            &String::from_utf8_lossy(&result.stdout),
            &String::from_utf8_lossy(&result.stderr),
        ),
        Err(error) => coverage_not_measured(&format!("cannot run cargo: {error}")),
    };
    let message = format!("{} ({:.1}s)", check.message, duration.as_secs_f64());
    if check.status == CheckStatus::Fail {
        progress.finish_with_error(&message);
    } else {
        progress.finish_with_message(&message);
    }
    Ok(check)
}

/// Judge a finished `cargo llvm-cov`. When the tests failed, it said that the tool was not
/// installed, and the project stayed healthy.
fn coverage_health(succeeded: bool, stdout: &str, stderr: &str) -> HealthCheck {
    if !succeeded && stderr.contains("no such command") {
        return HealthCheck {
            name: "Coverage".to_string(),
            status: CheckStatus::Skip,
            message: "cargo-llvm-cov not available".to_string(),
            details: Some("Install with: cargo install cargo-llvm-cov".to_string()),
        };
    }
    match parse_coverage_percentage(stdout).filter(|_| succeeded) {
        Some(coverage) => HealthCheck {
            name: "Coverage".to_string(),
            status: classify_coverage_status(coverage),
            message: format!("Coverage: {coverage:.1}%"),
            details: Some(format!("Target: ≥80%, Current: {coverage:.1}%")),
        },
        None => coverage_not_measured(stderr),
    }
}

fn coverage_not_measured(reason: &str) -> HealthCheck {
    let mut last: Vec<_> = reason.lines().rev().take(5).collect();
    last.reverse();
    HealthCheck {
        name: "Coverage".to_string(),
        status: CheckStatus::Fail,
        message: "Coverage could not be measured".to_string(),
        details: Some(last.join("\n")),
    }
}

/// Run complexity health check
async fn run_complexity_check(project_dir: &PathBuf) -> Result<HealthCheck> {
    use crate::cli::progress::ProgressIndicator;

    let progress = ProgressIndicator::new("Running complexity check...");
    let start = std::time::Instant::now();

    // Detect project toolchain
    let toolchain = super::super::analysis_utilities::detect_toolchain(project_dir);

    // Analyze project files with default thresholds
    let include: Vec<String> = Vec::new();
    let metrics = super::super::analysis_utilities::analyze_project_files(
        project_dir,
        toolchain.as_deref(),
        &include,
        20, // cyclomatic threshold
        15, // cognitive threshold
    )
    .await;

    let duration = start.elapsed();

    match metrics {
        Ok(file_metrics) => {
            let (total_functions, violations, max_complexity) =
                count_complexity_violations(&file_metrics);

            if total_functions == 0 {
                progress.finish_with_message("Complexity: no function found");
                return Ok(HealthCheck {
                    name: "Complexity".to_string(),
                    status: CheckStatus::Skip,
                    message: "No function found to analyze".to_string(),
                    details: None,
                });
            }
            let status = classify_complexity_status(violations);

            progress.finish_with_message(&format!(
                "Complexity: {} functions, {} violations ({:.1}s)",
                total_functions,
                violations,
                duration.as_secs_f64()
            ));

            Ok(HealthCheck {
                name: "Complexity".to_string(),
                status,
                message: format!(
                    "{} functions analyzed, {} exceed threshold (max: {})",
                    total_functions, violations, max_complexity
                ),
                details: if violations > 0 {
                    Some("Run 'pmat analyze complexity' for detailed report".to_string())
                } else {
                    None
                },
            })
        }
        Err(error) => {
            progress.finish_with_error("Complexity check failed");
            Ok(HealthCheck {
                name: "Complexity".to_string(),
                status: CheckStatus::Fail,
                message: format!("Could not analyze project complexity: {error:#}"),
                details: Some("Use 'pmat analyze complexity' for detailed analysis".to_string()),
            })
        }
    }
}

/// Count functions exceeding cyclomatic complexity threshold
fn count_complexity_violations(
    file_metrics: &[crate::services::complexity::FileComplexityMetrics],
) -> (usize, usize, u16) {
    let mut total_functions = 0;
    let mut violations = 0;
    let mut max_complexity: u16 = 0;

    for file in file_metrics {
        for func in &file.functions {
            total_functions += 1;
            if func.metrics.cyclomatic > max_complexity {
                max_complexity = func.metrics.cyclomatic;
            }
            if func.metrics.cyclomatic > 20 {
                violations += 1;
            }
        }
    }

    (total_functions, violations, max_complexity)
}

/// The source files below `dir`, without hidden folders.
fn source_files(dir: &Path) -> Result<Vec<PathBuf>> {
    const EXTENSIONS: [&str; 11] = [
        "rs", "ts", "js", "py", "c", "cpp", "h", "hpp", "java", "kt", "go",
    ];
    let mut files = Vec::new();
    if !dir.is_dir() {
        return Ok(files);
    }
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        let hidden = path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with('.'));
        let extension = path.extension().and_then(|text| text.to_str());
        if path.is_file() && extension.is_some_and(|text| EXTENSIONS.contains(&text)) {
            files.push(path);
        } else if path.is_dir() && !hidden {
            files.extend(source_files(&path)?);
        }
    }
    Ok(files)
}

/// How many files were read below `dir`, and the technical debt in them.
fn debt_below(dir: &Path) -> Result<(usize, Vec<crate::services::satd_detector::TechnicalDebt>)> {
    let detector = crate::services::satd_detector::SATDDetector::new();
    let (mut read, mut debt) = (0, Vec::new());
    for file in source_files(dir)? {
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        if let Ok(items) = detector.extract_from_content(&text, &file) {
            read += 1;
            debt.extend(items);
        }
    }
    Ok((read, debt))
}

/// The number of items in `debt`, of those with high or critical severity, and of their files.
#[provable_contracts_macros::contract("health-debt-v1.yaml", equation = "debt_files_at_most_total")]
#[provable_contracts_macros::contract(
    "health-debt-v1.yaml",
    equation = "debt_severe_at_most_total"
)]
fn count_debt(debt: &[crate::services::satd_detector::TechnicalDebt]) -> (usize, usize, usize) {
    use crate::services::satd_detector::Severity;
    let severe = debt
        .iter()
        .filter(|item| matches!(item.severity, Severity::High | Severity::Critical))
        .count();
    let files: std::collections::HashSet<_> = debt.iter().map(|item| &item.file).collect();
    (debt.len(), severe, files.len())
}

/// Run SATD health check
async fn run_satd_check(project_dir: &PathBuf) -> Result<HealthCheck> {
    use crate::cli::progress::ProgressIndicator;

    let progress = ProgressIndicator::new("Running SATD check...");
    let start = std::time::Instant::now();

    let result = debt_below(project_dir);

    let duration = start.elapsed();
    let check = |status, message, details| {
        Ok(HealthCheck {
            name: "SATD".to_string(),
            status,
            message,
            details,
        })
    };

    match result {
        Ok((0, _)) => {
            progress.finish_with_message("SATD: no source file found");
            let message = "No source file found to analyze".to_string();
            check(CheckStatus::Skip, message, None)
        }
        Ok((_, debt)) => {
            let (total_items, high_severity, files) = count_debt(&debt);
            let status = classify_satd_status(total_items, high_severity);

            progress.finish_with_message(&format!(
                "SATD: {} items found ({} high severity) ({:.1}s)",
                total_items,
                high_severity,
                duration.as_secs_f64()
            ));

            let message =
                format!("{total_items} technical debt items ({high_severity} high severity)");
            let details = (total_items > 0)
                .then(|| format!("Files with debt: {files}. Run 'pmat analyze satd' for details"));
            check(status, message, details)
        }
        Err(error) => {
            progress.finish_with_error("SATD check failed");
            let message = format!("Could not analyze technical debt: {error:#}");
            let details = "Use 'pmat analyze satd' for detailed analysis".to_string();
            check(CheckStatus::Fail, message, Some(details))
        }
    }
}

/// Run multiple health checks in parallel (TICKET-PMAT-6010)
///
/// # Complexity
/// - Time: O(max(check_times)) instead of O(sum(check_times))
/// - Cyclomatic: 4
async fn run_checks_parallel(
    project_dir: &PathBuf,
    check_types: Vec<CheckType>,
) -> Result<Vec<HealthCheck>> {
    let mut set = JoinSet::new();

    // Spawn parallel tasks for each check
    for check_type in check_types {
        let dir = project_dir.clone();
        set.spawn(async move {
            match check_type {
                CheckType::Build => run_build_check(&dir).await,
                CheckType::Tests => run_test_check(&dir).await,
                CheckType::Coverage => run_coverage_check(&dir).await,
                CheckType::Complexity => run_complexity_check(&dir).await,
                CheckType::Satd => run_satd_check(&dir).await,
            }
        });
    }

    // Collect results as they complete
    let mut results = Vec::new();
    while let Some(res) = set.join_next().await {
        results.push(res??);
    }

    Ok(results)
}
