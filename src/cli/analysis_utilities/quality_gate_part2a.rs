/// The coverage floor this gate enforces. It was written twice, as the literal
/// `80.0`, at the two call sites of [`check_coverage`].
const QUALITY_GATE_COVERAGE_MIN: f64 = 80.0;

/// The coverage check, with an absent report disclosed instead of counted as zero.
///
/// [`check_coverage`] does not measure coverage — it reads a report someone else
/// produced (`.pmat/coverage-cache.json`, else `.pmat-metrics/coverage.json`).
/// When neither file exists it returned an empty violation list, which is the
/// same value it returns for a project measured at 100%. `coverage_violations: 0`
/// therefore meant "clean" and "never looked" at once, and the second reading is
/// the common one: none of the three differential corpora carries a coverage
/// report, and neither does a freshly cloned repository.
///
/// A check that did not run has not passed, so the gap is reported as a coverage
/// finding of its own. `check_coverage` is left alone: it answers "how does the
/// measured coverage compare to the floor", which is a different question from
/// "was there a measurement", and only the caller composing the two can answer
/// the second without the first losing its meaning.
async fn run_coverage_check(project_path: &Path) -> Result<Vec<QualityViolation>> {
    // A cache that exists but failed a guard is disclosed by name: the gate
    // used to trust any file it found (CRUX-02, #1153).
    if let CoverageCacheRead::Rejected(reason) = read_coverage_from_detail_cache(project_path) {
        if read_coverage_from_metrics(project_path).is_none() {
            return Ok(vec![QualityViolation {
                check_type: "coverage".to_string(),
                severity: "error".to_string(),
                file: "project".to_string(),
                line: None,
                message: format!(
                    "Code coverage report REJECTED ({reason}), so the \
                     {QUALITY_GATE_COVERAGE_MIN:.1}% minimum is unverified — this gate does not \
                     cover coverage until a report taken from this tree exists"
                ),
                details: Some(ViolationDetails {
                    affected_files: Vec::new(),
                    example_code: None,
                    fix_suggestion: Some(
                        "Regenerate the report from this tree — `pmat query --coverage` runs \
                         cargo-llvm-cov and rewrites .pmat/coverage-cache.json — then re-run the gate."
                            .to_string(),
                    ),
                    score_factors: vec![format!("coverage: report rejected — {reason}")],
                }),
            }]);
        }
    }
    if read_coverage_from_cache(project_path).is_none() {
        return Ok(vec![QualityViolation {
            check_type: "coverage".to_string(),
            severity: "error".to_string(),
            file: "project".to_string(),
            line: None,
            message: format!(
                "Code coverage was NOT measured (no coverage report at .pmat/coverage-cache.json \
                 or .pmat-metrics/coverage.json), so the {QUALITY_GATE_COVERAGE_MIN:.1}% minimum \
                 is unverified — this gate does not cover coverage"
            ),
            details: Some(ViolationDetails {
                affected_files: Vec::new(),
                example_code: None,
                fix_suggestion: Some(
                    "Produce a report first — `pmat query --coverage` runs cargo-llvm-cov and \
                     writes .pmat/coverage-cache.json; alternatively write \
                     {\"coverage\": <percent>} to .pmat-metrics/coverage.json — then re-run the \
                     gate, or deselect the check with `--checks` if coverage is gated elsewhere."
                        .to_string(),
                ),
                score_factors: vec!["coverage: not measured".to_string()],
            }),
        }]);
    }
    check_coverage(project_path, QUALITY_GATE_COVERAGE_MIN).await
}

/// Helper for provability check execution. Only Rust functions are measured, so a project
/// without them has no score, and did not pass.
async fn execute_provability_check(
    project_path: &Path,
    violations: &mut Vec<QualityViolation>,
    results: &mut QualityGateResults,
) -> Result<()> {
    let threshold = load_provability_threshold(project_path);
    if let Some(measured) = measure_provability(project_path).await? {
        let found = provability_violation(project_path, threshold, measured);
        results.provability_violations = usize::from(found.is_some());
        violations.extend(found);
    } else {
        results.not_applicable.push(no_provability(project_path));
    }
    Ok(())
}

/// Runs all project-wide checks.
///
/// THE list of checks behind the name "quality gate", called — not copied — by
/// every surface that claims to run them: `pmat quality-gate --checks all` here,
/// and the MCP `quality_gate` tool through [`run_gate_suite`]. That tool used to
/// carry its own two-check list, so a `coverage` gap the CLI reported was
/// invisible over MCP.
///
/// # Errors
/// Propagates any individual check's failure.
#[allow(clippy::too_many_arguments)]
pub async fn run_all_project_checks(
    project_path: &Path,
    max_dead_code: f64,
    min_entropy: Option<f64>,
    max_complexity_p99: u32,
    violations: &mut Vec<QualityViolation>,
    results: &mut QualityGateResults,
    perf: bool,
) -> Result<()> {
    use std::time::Instant;

    // Each check runs through the function `--checks <name>` runs, so both say the same
    // about what they did not read (progress chatter: silent under --quiet).
    macro_rules! run_check {
        ($kind:ident, $name:expr, $check:expr, $found:ident) => {{
            if !$crate::cli::progress::quiet_mode_enabled() {
                eprint!("  🔍 Checking {}...", $name);
            }
            let start = perf.then(Instant::now);
            let kind = QualityCheckType::$kind;
            let outcome = catch_check(&kind, $check).await;
            let finished = outcome.is_some();
            settle_check(&kind, project_path, outcome, violations, results)?;
            if finished {
                report_outcome($name, results.$found, results, start);
            }
        }};
    }

    run_check!(
        Complexity,
        "complexity",
        execute_complexity_check(project_path, max_complexity_p99, violations, results),
        complexity_violations
    );
    run_check!(
        DeadCode,
        "dead code",
        run_dead_code_check(project_path, max_dead_code, violations, results),
        dead_code_violations
    );
    run_check!(
        Satd,
        "technical debt",
        execute_satd_check(project_path, violations, results),
        satd_violations
    );
    let entropy = run_entropy_check_gated(project_path, min_entropy, violations, results, perf);
    let outcome = catch_check(&QualityCheckType::Entropy, entropy).await;
    settle_check(
        &QualityCheckType::Entropy,
        project_path,
        outcome,
        violations,
        results,
    )?;
    run_check!(
        Security,
        "security",
        execute_security_check(project_path, violations, results),
        security_violations
    );
    run_check!(
        Duplicates,
        "duplicates",
        execute_duplicates_check(project_path, violations, results),
        identical_files
    );
    run_check!(
        Coverage,
        "test coverage",
        execute_coverage_check(project_path, violations, results),
        coverage_violations
    );
    run_check!(
        Sections,
        "documentation sections",
        execute_sections_check(project_path, violations, results),
        section_violations
    );
    run_check!(
        Provability,
        "provability",
        execute_provability_check(project_path, violations, results),
        provability_violations
    );

    Ok(())
}

/// Run entropy check with gate config (#220): enabled, excludes, max_violations.
async fn run_entropy_check_gated(
    project_path: &Path,
    min_entropy: Option<f64>,
    violations: &mut Vec<QualityViolation>,
    results: &mut QualityGateResults,
    perf: bool,
) -> Result<()> {
    use std::time::Instant;

    let gate_config = load_entropy_gate_config(project_path);
    if !gate_config.enabled {
        crate::status_eprintln!(
            "  \u{23ed}\u{fe0f}  Skipping code entropy (disabled via .pmat-gates.toml)"
        );
        return Ok(());
    }

    let ent_threshold = load_entropy_threshold(project_path, min_entropy);
    let mut ent_excludes = load_entropy_exclude_paths(project_path);
    merge_excludes(&mut ent_excludes, &gate_config.exclude);

    if !crate::cli::progress::quiet_mode_enabled() {
        eprint!("  \u{1f50d} Checking code entropy...");
    }
    let start = if perf { Some(Instant::now()) } else { None };
    let ent_violations =
        check_entropy_with_excludes(project_path, ent_threshold, &ent_excludes).await?;
    results.entropy_violations = ent_violations.len();
    violations.extend(ent_violations);

    if let Some(s) = start {
        crate::status_eprintln!(
            " {} violations found ({:.3}s)",
            results.entropy_violations,
            s.elapsed().as_secs_f64()
        );
    } else {
        crate::status_eprintln!(" {} violations found", results.entropy_violations);
    }

    // Apply max_violations threshold (#220)
    if let Some(max) = gate_config.max_violations {
        if results.entropy_violations <= max {
            violations.retain(|v| v.check_type != "entropy");
            results.entropy_violations = 0;
        }
    }

    Ok(())
}

/// Merge exclude patterns, deduplicating.
fn merge_excludes(base: &mut Vec<String>, extra: &[String]) {
    for pattern in extra {
        if !base.contains(pattern) {
            base.push(pattern.clone());
        }
    }
}

/// What a check found. Dead code and provability have three outcomes to report, not a count
/// alone.
fn outcome_text(name: &str, found: usize, results: &QualityGateResults) -> String {
    let check = match name {
        "dead code" => DEAD_CODE_CHECK,
        "provability" => PROVABILITY_CHECK,
        _ => "",
    };
    let reason = |rows: &[UnmeasuredCheck]| {
        let row = rows.iter().find(|row| row.check == check);
        row.map(|row| row.reason.clone())
    };
    if let Some(reason) = reason(&results.not_measured) {
        format!("NOT MEASURED ({reason})")
    } else if let Some(reason) = reason(&results.not_applicable) {
        format!("not applicable ({reason})")
    } else {
        format!("{found} violations found")
    }
}

/// The progress line of a check.
fn report_outcome(
    name: &str,
    found: usize,
    results: &QualityGateResults,
    start: Option<std::time::Instant>,
) {
    let what = outcome_text(name, found, results);
    match start {
        Some(s) => crate::status_eprintln!(" {what} ({:.3}s)", s.elapsed().as_secs_f64()),
        None => crate::status_eprintln!(" {what}"),
    }
}
