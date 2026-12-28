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
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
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
pub(crate) async fn run_build_check(project_dir: &PathBuf) -> Result<HealthCheck> {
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
    let mut check = std::process::Command::new("cargo");
    check.args(["check", "--quiet"]).current_dir(project_dir);
    let output = crate::utils::own_cargo::output_async(check).await?;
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

    let mut test = std::process::Command::new("cargo");
    test.args(["test", "--quiet", "--no-fail-fast"])
        .current_dir(project_dir);
    let output = crate::utils::own_cargo::output_async(test).await?;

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
    match crate::quality::gates::line_coverage(stdout).filter(|_| succeeded) {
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
                details: Some(
                    "Use 'pmat analyze complexity' for detailed analysis".to_string(),
                ),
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

/// What the SATD health check counts.
#[derive(Debug, Default, PartialEq, Eq)]
struct SatdCount {
    files_analyzed: usize,
    files_with_debt: usize,
    items: usize,
    high_severity: usize,
}

impl SatdCount {
    /// A file that cannot be read as text is not counted.
    fn add_file(&mut self, detector: &SATDDetector, path: &Path) {
        let Ok(content) = std::fs::read_to_string(path) else {
            return;
        };
        let Ok(items) = detector.extract_from_content(&content, path) else {
            return;
        };
        self.files_analyzed += 1;
        self.files_with_debt += usize::from(!items.is_empty());
        self.items += items.len();
        self.high_severity += items
            .iter()
            .filter(|item| matches!(item.severity, Severity::High | Severity::Critical))
            .count();
    }
}

fn is_source_file(path: &Path) -> bool {
    const SOURCE: [&str; 11] = [
        "rs", "ts", "js", "py", "c", "cpp", "h", "hpp", "java", "kt", "go",
    ];
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| SOURCE.contains(&ext))
}

/// Count the technical debt of every source file below `dir`, hidden directories left out.
fn count_satd(dir: &Path) -> Result<SatdCount> {
    let detector = SATDDetector::new();
    let mut count = SatdCount::default();
    let mut dirs: Vec<PathBuf> = dir.is_dir().then(|| dir.to_path_buf()).into_iter().collect();
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if !path.is_dir() {
                if is_source_file(&path) {
                    count.add_file(&detector, &path);
                }
            } else if !entry.file_name().to_string_lossy().starts_with('.') {
                dirs.push(path);
            }
        }
    }
    Ok(count)
}

/// Run SATD health check
async fn run_satd_check(project_dir: &PathBuf) -> Result<HealthCheck> {
    use crate::cli::progress::ProgressIndicator;

    let progress = ProgressIndicator::new("Running SATD check...");
    let start = std::time::Instant::now();

    let result = count_satd(project_dir);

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
        Ok(satd) if satd.files_analyzed == 0 => {
            progress.finish_with_message("SATD: no source file found");
            let message = "No source file found to analyze".to_string();
            check(CheckStatus::Skip, message, None)
        }
        Ok(satd) => {
            let (total_items, high_severity) = (satd.items, satd.high_severity);
            let status = classify_satd_status(total_items, high_severity);

            progress.finish_with_message(&format!(
                "SATD: {} items found ({} high severity) ({:.1}s)",
                total_items,
                high_severity,
                duration.as_secs_f64()
            ));

            let message =
                format!("{total_items} technical debt items ({high_severity} high severity)");
            let details = (total_items > 0).then(|| {
                format!(
                    "Files with debt: {}. Run 'pmat analyze satd' for details",
                    satd.files_with_debt
                )
            });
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
