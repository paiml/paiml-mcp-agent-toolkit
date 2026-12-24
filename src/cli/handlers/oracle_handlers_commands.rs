/// Whether decorative banners/progress lines may be printed to stdout.
///
/// In JSON mode stdout must contain ONLY the JSON payload (jq-parseable),
/// so banners are suppressed.
fn banner_enabled(format: OracleOutputFormat) -> bool {
    format != OracleOutputFormat::Json
}

/// Print the "results written" confirmation; stderr in JSON mode to keep
/// stdout reserved for the payload.
fn notify_results_written(output_path: &Path, format: OracleOutputFormat) {
    if banner_enabled(format) {
        crate::status_println!("✅ Results written to: {}", output_path.display());
    } else {
        crate::status_eprintln!("✅ Results written to: {}", output_path.display());
    }
}

/// Nothing proposes a fix yet (`suggested_fixes` is always empty): the loop ran cargo up to
/// 90 times, changed nothing and exited with 0.
fn fix_not_implemented(path: &Path) -> anyhow::Error {
    let path = path.display();
    with_code(
        ExitCode::MisuseError,
        anyhow::anyhow!(
            "`pmat oracle fix` is not implemented: {path} was not changed.\n\
             `pmat oracle fix --dry-run -p {path}` counts what rustc, clippy and the tests report, and\n\
             `cargo clippy --fix` applies the fixes that clippy itself proposes."
        ),
    )
}

/// The dry run makes one iteration, and there is no fix whose confidence a threshold could judge.
fn refuse_options_of_the_fix(config: &OracleConfig) -> Result<()> {
    let thresholds = (config.auto_apply_threshold, config.review_threshold);
    // The defaults of the command line, which are not those of `OracleConfig`.
    if (config.max_iterations, thresholds) == (10, (0.9, 0.7)) {
        return Ok(());
    }
    Err(with_code(
        ExitCode::MisuseError,
        anyhow::anyhow!(
            "`pmat oracle fix --dry-run` only counts: `--max-iterations`, `--auto-apply-threshold` \
             and `--review-threshold` change nothing. Run it without them."
        ),
    ))
}

/// Handle `pmat oracle fix`: only the dry run works.
async fn handle_oracle_fix(
    path: &Path,
    config: OracleConfig,
    dry_run: bool,
    format: OracleOutputFormat,
    output: Option<&Path>,
) -> Result<()> {
    // Validate path
    if !path.exists() {
        anyhow::bail!("Project path does not exist: {}", path.display());
    }
    if !dry_run {
        return Err(fix_not_implemented(path));
    }
    refuse_options_of_the_fix(&config)?;

    if banner_enabled(format) {
        crate::status_println!("🔮 PMAT Oracle - Dry Run (nothing is changed)");
        crate::status_println!("   Path: {}", path.display());
        crate::status_println!();
    }

    let pdca = PdcaLoop::with_config(config, ConvergenceTargets::default());
    let result = pdca.run_single(path).await.map_err(analysis_error)?;
    format_iteration_result(&result, &format, output)
}

/// Handle `pmat oracle status` - Show current quality status
async fn handle_oracle_status(path: &Path, format: OracleOutputFormat) -> Result<()> {
    if banner_enabled(format) {
        crate::status_println!("📊 PMAT Oracle - Project Quality Status");
        crate::status_println!("   Path: {}", path.display());
        crate::status_println!();
    }

    // Validate path
    if !path.exists() {
        anyhow::bail!("Project path does not exist: {}", path.display());
    }

    let targets = ConvergenceTargets::default();

    if banner_enabled(format) {
        crate::status_println!("   Collecting signals (cargo build / clippy / test)...");
        crate::status_println!();
    }

    let collected = collect_project_metrics(path).await?;
    let status = convergence_status_with_gaps(&targets, &collected);

    let formatted = format_status(
        &collected.metrics,
        &targets,
        &status,
        &collected.unmeasured,
        format,
    )?;
    println!("{}", formatted);

    Ok(())
}

/// Metrics plus the names of the targets nothing actually measured.
///
/// `ProjectMetrics` has no "unknown" state — every field is a plain number —
/// so an unmeasured target reads as a perfect 0. Carrying the gaps alongside
/// lets the status report say so instead.
struct CollectedMetrics {
    metrics: ProjectMetrics,
    unmeasured: Vec<&'static str>,
}

/// The metrics with every gap that has a lower limit set to that limit: the 0 of a gap is no
/// measurement, so it must not be reported as a missed target. An upper limit is met by 0.
fn without_gaps(collected: &CollectedMetrics, targets: &ConvergenceTargets) -> ProjectMetrics {
    let measured = &collected.metrics;
    let gap = |name: &str| collected.unmeasured.contains(&name);
    let score = |name, value: f32, limit: f32| if gap(name) { limit } else { value };
    let project_score = if gap("rust project score") {
        targets.min_rust_project_score
    } else {
        measured.rust_project_score
    };
    ProjectMetrics {
        test_coverage: score("test coverage", measured.test_coverage, targets.test_coverage),
        mutation_score: score("mutation score", measured.mutation_score, targets.mutation_score),
        tdg_score: score("TDG score", measured.tdg_score, targets.min_tdg_score),
        rust_project_score: project_score,
        ..measured.clone()
    }
}

/// Convergence cannot be declared over targets that were never measured, so
/// every gap is folded into the "remaining" list and Converged is suppressed.
fn convergence_status_with_gaps(
    targets: &ConvergenceTargets,
    collected: &CollectedMetrics,
) -> crate::services::oracle::ConvergenceStatus {
    use crate::services::oracle::ConvergenceStatus;

    let checked = targets.check(&without_gaps(collected, targets));
    if collected.unmeasured.is_empty() {
        return checked;
    }

    let mut remaining = match checked {
        ConvergenceStatus::Converged => Vec::new(),
        ConvergenceStatus::NotConverged { remaining } => remaining,
    };
    for gap in &collected.unmeasured {
        remaining.push(format!("{}: not measured", gap));
    }
    ConvergenceStatus::NotConverged { remaining }
}

/// Collect project metrics from the same signal collectors `oracle single`
/// runs.
///
/// This was `async fn collect_project_metrics(_path: &Path) -> ... {
/// Ok(ProjectMetrics::default()) }` — the path was discarded, so an empty
/// directory, a crate that does not compile, and this 4000-file repo all
/// reported "Compiler Errors: 0 (target: ≤0)" in an identical 10 ms. A crate
/// that fails to build must never be able to reach a green compiler-error
/// line. Coverage, mutation score, TDG and the Rust project score still have
/// no collector behind them here; they are reported as gaps rather than as 0.
async fn collect_project_metrics(path: &Path) -> Result<CollectedMetrics> {
    use crate::services::oracle::{AggregatedCollector, SignalSource};

    let mut metrics = ProjectMetrics::default();
    let mut unmeasured = vec![
        "test coverage",
        "mutation score",
        "TDG score",
        "rust project score",
        "SATD markers",
        "dead code",
        "complexity",
    ];

    // Without a manifest cargo cannot run at all; reporting its silence as
    // "0 errors" is exactly the fabrication this replaced.
    if !path.join("Cargo.toml").exists() {
        unmeasured.push("compiler errors");
        unmeasured.push("clippy warnings");
        unmeasured.push("test failures");
        return Ok(CollectedMetrics {
            metrics,
            unmeasured,
        });
    }

    for (source, signals) in AggregatedCollector::new().collect_each(path).await {
        let (count, label) = match source {
            SignalSource::Rustc => (&mut metrics.compiler_errors, "compiler errors"),
            SignalSource::Clippy => (&mut metrics.clippy_warnings, "clippy warnings"),
            SignalSource::CargoTest => (&mut metrics.test_failures, "test failures"),
            _ => continue,
        };
        match signals {
            Ok(signals) => *count = signals.len(),
            Err(error) => {
                eprintln!("{label}: not measured: {error:#}");
                unmeasured.push(label);
            }
        }
    }

    Ok(CollectedMetrics {
        metrics,
        unmeasured,
    })
}

#[cfg(test)]
mod oracle_status_metric_tests {
    use super::*;

    #[tokio::test]
    async fn test_collect_project_metrics_reports_gaps_without_a_manifest() {
        // Regression: this returned ProjectMetrics::default() for every path,
        // so a directory cargo cannot even be pointed at reported a clean
        // "Compiler Errors: 0".
        let dir = tempfile::TempDir::new().unwrap();
        let collected = collect_project_metrics(dir.path()).await.unwrap();

        assert!(
            collected.unmeasured.contains(&"compiler errors"),
            "cargo cannot run without a manifest: {:?}",
            collected.unmeasured
        );
        assert!(collected.unmeasured.contains(&"test coverage"));
    }

    #[test]
    fn test_unmeasured_targets_block_convergence() {
        use crate::services::oracle::ConvergenceStatus;

        // A metrics block that satisfies every default target on paper.
        let targets = ConvergenceTargets::default();
        let metrics = ProjectMetrics {
            test_coverage: 1.0,
            mutation_score: 1.0,
            tdg_score: 100.0,
            rust_project_score: 100,
            ..Default::default()
        };

        let all_measured = CollectedMetrics {
            metrics: metrics.clone(),
            unmeasured: Vec::new(),
        };
        assert!(matches!(
            convergence_status_with_gaps(&targets, &all_measured),
            ConvergenceStatus::Converged
        ));

        let with_gap = CollectedMetrics {
            metrics,
            unmeasured: vec!["TDG score"],
        };
        match convergence_status_with_gaps(&targets, &with_gap) {
            ConvergenceStatus::Converged => {
                panic!("must not declare convergence over a target nothing measured")
            }
            ConvergenceStatus::NotConverged { remaining } => {
                assert!(remaining
                    .iter()
                    .any(|r| r.contains("TDG score: not measured")));
            }
        }
    }
}

/// Handle `pmat oracle single` - Run single PDCA iteration
async fn handle_oracle_single(
    path: &Path,
    format: OracleOutputFormat,
    output: Option<&Path>,
) -> Result<()> {
    if banner_enabled(format) {
        crate::status_println!("⚡ PMAT Oracle - Single PDCA Iteration");
        crate::status_println!("   Path: {}", path.display());
        crate::status_println!();
    }

    // Validate path
    if !path.exists() {
        anyhow::bail!("Project path does not exist: {}", path.display());
    }

    let pdca = PdcaLoop::new();
    let result = pdca.run_single(path).await.map_err(analysis_error)?;

    let formatted = format_single_result(&result, format)?;

    if let Some(output_path) = output {
        std::fs::write(output_path, &formatted)?;
        notify_results_written(output_path, format);
    } else {
        println!("{}", formatted);
    }

    Ok(())
}
