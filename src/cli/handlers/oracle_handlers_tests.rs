#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_handle_oracle_status_nonexistent_path() {
        let result =
            handle_oracle_status(Path::new("/nonexistent/path"), OracleOutputFormat::Text).await;
        assert!(result.is_err());
    }

    /// Markdown showed "Compiler Errors | 0 | ✅" for a project cargo cannot read.
    #[test]
    fn test_a_gap_has_no_number_and_no_check_mark() {
        let status = |format| {
            let targets = ConvergenceTargets::default();
            let collected = CollectedMetrics {
                metrics: ProjectMetrics::default(),
                unmeasured: vec!["compiler errors", "test failures"],
            };
            let status = convergence_status_with_gaps(&targets, &collected);
            let CollectedMetrics { metrics, unmeasured } = &collected;
            format_status(metrics, &targets, &status, unmeasured, format).expect("status")
        };
        let text = status(OracleOutputFormat::Text);
        assert!(text.contains("Compiler Errors:   not measured (target: ≤0)\n"), "{text}");
        assert!(text.contains("Clippy Warnings:   0 (target: ≤0)\n"), "{text}");
        let markdown = status(OracleOutputFormat::Markdown);
        assert!(markdown.contains("| Test Failures | not measured | ≤0 | ❓ |"), "{markdown}");
        assert!(markdown.contains("| Clippy Warnings | 0 | ≤0 | ✅ |"), "{markdown}");
        assert!(markdown.contains("| Test Coverage | 0.0% |"), "{markdown}");
    }

    /// The list of remaining issues said "Coverage: 0.0% < 95.0%" about a coverage that
    /// nothing had measured, next to "test coverage: not measured".
    #[test]
    fn test_a_gap_is_no_missed_target() {
        let collected = CollectedMetrics {
            metrics: ProjectMetrics { test_failures: 1, ..Default::default() },
            unmeasured: vec!["test coverage", "mutation score", "TDG score", "rust project score"],
        };
        let status = convergence_status_with_gaps(&ConvergenceTargets::default(), &collected);
        let crate::services::oracle::ConvergenceStatus::NotConverged { remaining } = status else {
            unreachable!("a test failed");
        };
        let expected = [
            "Test failures: 1 > 0",
            "test coverage: not measured",
            "mutation score: not measured",
            "TDG score: not measured",
            "rust project score: not measured",
        ];
        assert_eq!(remaining, expected);
    }

    /// `oracle fix` ran cargo again and again, changed nothing and exited with 0.
    #[tokio::test]
    async fn test_oracle_fix_refuses_and_its_dry_run_does_not_hide_a_failed_cargo() {
        let dir = tempfile::tempdir().expect("tempdir");
        let fix = |path: std::path::PathBuf, dry_run| async move {
            let config = OracleConfig {
                max_iterations: 10,
                ..Default::default()
            };
            handle_oracle_fix(&path, config, dry_run, OracleOutputFormat::Json, None).await
        };
        let refused = fix(dir.path().into(), false).await.expect_err("refused");
        assert_eq!(crate::cli_exit::code_for(&refused) as i32, 2);
        assert!(refused.to_string().contains("was not changed"), "{refused}");
        // There is no Cargo.toml, so nothing can be counted.
        let failed = fix(dir.path().into(), true).await.expect_err("no crate");
        assert_eq!(crate::cli_exit::code_for(&failed) as i32, 5, "{failed}");
        assert!(fix("/nonexistent/path".into(), true).await.is_err());
    }

    /// The dry run counts once, whatever these say; they only changed its heading.
    #[tokio::test]
    async fn test_a_dry_run_of_oracle_fix_refuses_the_options_of_the_fix() {
        #[derive(clap::Parser)]
        struct Oracle {
            #[command(subcommand)]
            command: OracleCommands,
        }
        let dir = tempfile::tempdir().expect("tempdir");
        let folder = dir.path().to_str().expect("path");
        // Without these options it gets to the count, and there is no Cargo.toml.
        for (options, code) in [
            (&[][..], 5),
            (&["--max-iterations", "5"], 2),
            (&["--auto-apply-threshold", "0.5"], 2),
            (&["--review-threshold", "0.1"], 2),
        ] {
            let args = [&["oracle", "fix", "--dry-run", "-p", folder][..], options].concat();
            let command = <Oracle as clap::Parser>::parse_from(args).command;
            let error = handle_oracle_command(command).await.expect_err("refused");
            assert_eq!(crate::cli_exit::code_for(&error) as i32, code, "{options:?}");
        }
    }

    // ── banner_enabled: JSON mode must keep stdout jq-parseable ──

    #[test]
    fn test_banner_enabled_suppressed_for_json() {
        assert!(!banner_enabled(OracleOutputFormat::Json));
    }

    #[test]
    fn test_banner_enabled_for_human_formats() {
        assert!(banner_enabled(OracleOutputFormat::Text));
        assert!(banner_enabled(OracleOutputFormat::Markdown));
    }

    #[test]
    fn test_format_status_text_converged() {
        let metrics = crate::services::oracle::ProjectMetrics {
            test_coverage: 0.95,
            mutation_score: 0.80,
            compiler_errors: 0,
            clippy_warnings: 2,
            test_failures: 0,
            tdg_score: 4.5,
            rust_project_score: 85,
            satd_markers: 10,
            dead_code_items: 5,
            max_cyclomatic_complexity: 12,
            max_cognitive_complexity: 8,
            build_time: std::time::Duration::from_secs(30),
        };
        let targets = crate::services::oracle::ConvergenceTargets {
            test_coverage: 0.90,
            mutation_score: 0.70,
            max_compiler_errors: 0,
            max_clippy_warnings: 5,
            max_test_failures: 0,
            min_tdg_score: 3.0,
            min_rust_project_score: 70,
            max_satd_markers: 20,
            max_dead_code: 10,
            max_cyclomatic_complexity: 15,
            max_cognitive_complexity: 15,
            max_build_time: std::time::Duration::from_secs(300),
        };
        let status = crate::services::oracle::ConvergenceStatus::Converged;

        let result =
            format_status(&metrics, &targets, &status, &[], OracleOutputFormat::Text).unwrap();
        assert!(result.contains("Test Coverage"));
        assert!(result.contains("95.0%"));
        assert!(result.contains("CONVERGED"));
    }

    #[test]
    fn test_format_status_text_not_converged() {
        let metrics = crate::services::oracle::ProjectMetrics {
            test_coverage: 0.50,
            mutation_score: 0.30,
            compiler_errors: 5,
            clippy_warnings: 20,
            test_failures: 3,
            tdg_score: 1.5,
            rust_project_score: 40,
            satd_markers: 50,
            dead_code_items: 30,
            max_cyclomatic_complexity: 25,
            max_cognitive_complexity: 20,
            build_time: std::time::Duration::from_secs(60),
        };
        let targets = crate::services::oracle::ConvergenceTargets {
            test_coverage: 0.90,
            mutation_score: 0.70,
            max_compiler_errors: 0,
            max_clippy_warnings: 5,
            max_test_failures: 0,
            min_tdg_score: 3.0,
            min_rust_project_score: 70,
            max_satd_markers: 20,
            max_dead_code: 10,
            max_cyclomatic_complexity: 15,
            max_cognitive_complexity: 15,
            max_build_time: std::time::Duration::from_secs(300),
        };
        let remaining = vec!["Coverage below 90%".to_string()];
        let status = crate::services::oracle::ConvergenceStatus::NotConverged { remaining };

        let result =
            format_status(&metrics, &targets, &status, &[], OracleOutputFormat::Text).unwrap();
        assert!(result.contains("NOT CONVERGED"));
        assert!(result.contains("Coverage below 90%"));
    }

    fn make_iter_result(iteration: usize, converged: bool) -> crate::services::oracle::PdcaIterationResult {
        let metrics = crate::services::oracle::ProjectMetrics::default();
        crate::services::oracle::PdcaIterationResult {
            iteration,
            defects_found: 5,
            defects_fixed: 3,
            defects_skipped: 2,
            metrics_before: metrics.clone(),
            metrics_after: metrics,
            converged,
        }
    }

    fn default_targets() -> crate::services::oracle::ConvergenceTargets {
        crate::services::oracle::ConvergenceTargets::default()
    }

    // ── format_pdca_results dispatcher ──

    // ── format_pdca_text: converged + non-converged + summary section ──

    // ── format_iteration_result dispatcher (no output path) ──

    #[test]
    fn test_format_iteration_result_text_to_stdout() {
        let r = make_iter_result(1, true);
        // None output_path → println! to stdout.
        format_iteration_result(&r, &OracleOutputFormat::Text, None).unwrap();
    }

    #[test]
    fn test_format_iteration_result_json_to_stdout() {
        let r = make_iter_result(1, true);
        format_iteration_result(&r, &OracleOutputFormat::Json, None).unwrap();
    }

    #[test]
    fn test_format_iteration_result_markdown_to_stdout() {
        let r = make_iter_result(1, true);
        format_iteration_result(&r, &OracleOutputFormat::Markdown, None).unwrap();
    }

    #[test]
    fn test_format_iteration_result_writes_to_provided_path() {
        let temp = tempfile::TempDir::new().unwrap();
        let out_path = temp.path().join("iter.txt");
        let r = make_iter_result(1, true);
        format_iteration_result(&r, &OracleOutputFormat::Text, Some(&out_path)).unwrap();
        let written = std::fs::read_to_string(&out_path).unwrap();
        assert!(written.contains("Defects found:"));
    }

    // ── format_single_result dispatcher (3 arms) ──

    #[test]
    fn test_format_single_result_text_arm() {
        let r = make_iter_result(1, true);
        let out = format_single_result(&r, OracleOutputFormat::Text).unwrap();
        assert!(out.contains("Single PDCA Iteration"));
        assert!(out.contains("Converged: YES"));
    }

    #[test]
    fn test_format_single_result_json_arm() {
        let r = make_iter_result(2, false);
        let out = format_single_result(&r, OracleOutputFormat::Json).unwrap();
        // Verify it parses as JSON with expected keys.
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["iteration"], 2);
        assert_eq!(v["converged"], false);
    }

    #[test]
    fn test_format_single_result_markdown_arm() {
        let r = make_iter_result(1, false);
        let out = format_single_result(&r, OracleOutputFormat::Markdown).unwrap();
        assert!(out.contains("# Single PDCA Iteration"));
        // Non-converged → ❌ in table.
        assert!(out.contains("❌"));
    }

    // ── format_status Markdown arm (existing tests cover Text + Json) ──

    #[test]
    fn test_format_status_markdown_emits_table_with_status_icons() {
        let metrics = crate::services::oracle::ProjectMetrics {
            test_coverage: 0.95,
            mutation_score: 0.80,
            compiler_errors: 0,
            ..Default::default()
        };
        let targets = crate::services::oracle::ConvergenceTargets {
            test_coverage: 0.90,
            mutation_score: 0.70,
            max_compiler_errors: 5,
            ..crate::services::oracle::ConvergenceTargets::default()
        };
        let status = crate::services::oracle::ConvergenceStatus::Converged;
        let r = format_status(&metrics, &targets, &status, &[], OracleOutputFormat::Markdown)
            .unwrap();
        assert!(r.contains("# Project Quality Status"));
        // All three metrics should pass with ✅.
        assert!(r.contains("✅"));
    }

    #[test]
    fn test_format_status_text_json() {
        let metrics = crate::services::oracle::ProjectMetrics {
            test_coverage: 0.85,
            mutation_score: 0.75,
            compiler_errors: 0,
            clippy_warnings: 0,
            test_failures: 0,
            tdg_score: 4.0,
            rust_project_score: 80,
            satd_markers: 5,
            dead_code_items: 2,
            max_cyclomatic_complexity: 10,
            max_cognitive_complexity: 8,
            build_time: std::time::Duration::from_secs(45),
        };
        let targets = crate::services::oracle::ConvergenceTargets {
            test_coverage: 0.90,
            mutation_score: 0.70,
            max_compiler_errors: 0,
            max_clippy_warnings: 5,
            max_test_failures: 0,
            min_tdg_score: 3.0,
            min_rust_project_score: 70,
            max_satd_markers: 20,
            max_dead_code: 10,
            max_cyclomatic_complexity: 15,
            max_cognitive_complexity: 15,
            max_build_time: std::time::Duration::from_secs(300),
        };
        let status = crate::services::oracle::ConvergenceStatus::Converged;

        let result =
            format_status(&metrics, &targets, &status, &[], OracleOutputFormat::Json).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&result).unwrap();
        assert!(parsed.get("metrics").is_some());
        assert!(parsed.get("converged").is_some());
        assert!(parsed["converged"].as_bool().unwrap());
    }
}
