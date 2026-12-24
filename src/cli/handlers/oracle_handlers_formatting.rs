fn format_iteration_result(
    result: &crate::services::oracle::PdcaIterationResult,
    format: &OracleOutputFormat,
    output: Option<&Path>,
) -> Result<()> {
    let formatted = match format {
        OracleOutputFormat::Text => format!(
            "Defects found: {}\nDefects that would be fixed: {}\nSkipped: {}\n",
            result.defects_found, result.defects_fixed, result.defects_skipped
        ),
        OracleOutputFormat::Json => serde_json::to_string_pretty(&serde_json::json!({
            "defects_found": result.defects_found,
            "defects_fixed": result.defects_fixed,
            "defects_skipped": result.defects_skipped,
            "dry_run": true
        }))?,
        OracleOutputFormat::Markdown => format!(
            "## Dry Run Results\n\n- Defects found: {}\n- Would fix: {}\n- Skipped: {}\n",
            result.defects_found, result.defects_fixed, result.defects_skipped
        ),
    };

    if let Some(path) = output {
        std::fs::write(path, &formatted)?;
    } else {
        println!("{}", formatted);
    }

    Ok(())
}

/// One line of the status: its name, the value and the target as text, and whether the
/// value meets the target. A gap (see `CollectedMetrics`) is `None`.
struct StatusRow {
    name: &'static str,
    value: String,
    target: String,
    ok: Option<bool>,
}

fn status_rows(
    metrics: &ProjectMetrics,
    targets: &ConvergenceTargets,
    unmeasured: &[&str],
) -> Vec<StatusRow> {
    let row = |name: &'static str, value: String, target: String, ok: bool| {
        let gap = unmeasured.iter().any(|gap| gap.eq_ignore_ascii_case(name));
        StatusRow {
            name,
            value: if gap { "not measured".into() } else { value },
            target,
            ok: (!gap).then_some(ok),
        }
    };
    let at_least = |name, value: f32, target: f32| {
        let percent = |share: f32| format!("{:.1}%", share * 100.0);
        row(name, percent(value), format!("≥{}", percent(target)), value >= target)
    };
    let at_most = |name, value: usize, target: usize| {
        row(name, value.to_string(), format!("≤{target}"), value <= target)
    };
    vec![
        at_least("Test Coverage", metrics.test_coverage, targets.test_coverage),
        at_least("Mutation Score", metrics.mutation_score, targets.mutation_score),
        at_most("Compiler Errors", metrics.compiler_errors, targets.max_compiler_errors),
        at_most("Clippy Warnings", metrics.clippy_warnings, targets.max_clippy_warnings),
        at_most("Test Failures", metrics.test_failures, targets.max_test_failures),
        row(
            "TDG Score",
            format!("{:.1}", metrics.tdg_score),
            format!("≥{:.1}", targets.min_tdg_score),
            metrics.tdg_score >= targets.min_tdg_score,
        ),
        row(
            "Rust Project Score",
            metrics.rust_project_score.to_string(),
            format!("≥{}", targets.min_rust_project_score),
            metrics.rust_project_score >= targets.min_rust_project_score,
        ),
    ]
}

/// `unmeasured` names the targets nothing actually measured (see
/// `CollectedMetrics`). It has to reach the renderers: `ProjectMetrics` stores
/// every field as a plain number, so by the time the value arrives here a gap
/// is indistinguishable from a real 0.
fn format_status(
    metrics: &ProjectMetrics,
    targets: &ConvergenceTargets,
    status: &crate::services::oracle::ConvergenceStatus,
    unmeasured: &[&str],
    format: OracleOutputFormat,
) -> Result<String> {
    match format {
        OracleOutputFormat::Text => {
            let mut output = String::new();
            output.push_str("=== Project Quality Status ===\n\n");

            for row in status_rows(metrics, targets, unmeasured) {
                let name = format!("{}:", row.name);
                let line = format!("{name:<18} {} (target: {})\n", row.value, row.target);
                output.push_str(&line);
            }

            output.push('\n');
            match status {
                crate::services::oracle::ConvergenceStatus::Converged => {
                    output.push_str("✅ CONVERGED - Project meets all quality targets!\n");
                }
                crate::services::oracle::ConvergenceStatus::NotConverged { remaining } => {
                    output.push_str("❌ NOT CONVERGED - Remaining issues:\n");
                    for issue in remaining {
                        output.push_str(&format!("   - {}\n", issue));
                    }
                }
            }

            Ok(output)
        }
        OracleOutputFormat::Json => {
            // The Text arm lists every gap as "<name>: not measured" (it prints
            // ConvergenceStatus::remaining), but this arm serialised
            // `ProjectMetrics::default()`'s plausible 0 for the SAME run, so CI
            // reading the JSON recorded a real 0% coverage / 0.0 TDG that
            // nothing measured. A gap is `null` and is named in `not_measured`
            // — the convention `analyze tdg` and `cache stats` already use.
            let measured = |label: &str, value: serde_json::Value| {
                if unmeasured.contains(&label) {
                    serde_json::Value::Null
                } else {
                    value
                }
            };
            Ok(serde_json::to_string_pretty(&serde_json::json!({
                "metrics": {
                    "test_coverage": measured("test coverage", metrics.test_coverage.into()),
                    "mutation_score": measured("mutation score", metrics.mutation_score.into()),
                    "compiler_errors": measured("compiler errors", metrics.compiler_errors.into()),
                    "clippy_warnings": measured("clippy warnings", metrics.clippy_warnings.into()),
                    "test_failures": measured("test failures", metrics.test_failures.into()),
                    "tdg_score": measured("TDG score", metrics.tdg_score.into()),
                    "rust_project_score": measured("rust project score", metrics.rust_project_score.into())
                },
                "targets": {
                    "test_coverage": targets.test_coverage,
                    "mutation_score": targets.mutation_score,
                    "max_compiler_errors": targets.max_compiler_errors,
                    "max_clippy_warnings": targets.max_clippy_warnings,
                    "max_test_failures": targets.max_test_failures,
                    "min_tdg_score": targets.min_tdg_score,
                    "min_rust_project_score": targets.min_rust_project_score
                },
                "not_measured": unmeasured,
                "converged": matches!(status, crate::services::oracle::ConvergenceStatus::Converged)
            }))?)
        }
        OracleOutputFormat::Markdown => {
            let mut output = String::new();
            output.push_str("# Project Quality Status\n\n");
            output.push_str("| Metric | Current | Target | Status |\n");
            output.push_str("|--------|---------|--------|--------|\n");

            for row in status_rows(metrics, targets, unmeasured) {
                let mark = match row.ok {
                    Some(true) => "✅",
                    Some(false) => "❌",
                    None => "❓",
                };
                let line = format!("| {} | {} | {} | {mark} |\n", row.name, row.value, row.target);
                output.push_str(&line);
            }

            Ok(output)
        }
    }
}

fn format_single_result(
    result: &crate::services::oracle::PdcaIterationResult,
    format: OracleOutputFormat,
) -> Result<String> {
    match format {
        OracleOutputFormat::Text => Ok(format!(
            "=== Single PDCA Iteration ===\n\n\
             Defects found: {}\n\
             Defects fixed: {}\n\
             Defects skipped: {}\n\
             Converged: {}\n",
            result.defects_found,
            result.defects_fixed,
            result.defects_skipped,
            if result.converged { "YES" } else { "NO" }
        )),
        OracleOutputFormat::Json => Ok(serde_json::to_string_pretty(&serde_json::json!({
            "iteration": result.iteration,
            "defects_found": result.defects_found,
            "defects_fixed": result.defects_fixed,
            "defects_skipped": result.defects_skipped,
            "converged": result.converged
        }))?),
        OracleOutputFormat::Markdown => Ok(format!(
            "# Single PDCA Iteration\n\n\
             | Metric | Value |\n\
             |--------|-------|\n\
             | Defects found | {} |\n\
             | Defects fixed | {} |\n\
             | Defects skipped | {} |\n\
             | Converged | {} |\n",
            result.defects_found,
            result.defects_fixed,
            result.defects_skipped,
            if result.converged { "✅" } else { "❌" }
        )),
    }
}
