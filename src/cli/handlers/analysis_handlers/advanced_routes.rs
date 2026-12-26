//! Advanced analysis route handlers
//!
//! Handles: DeepContext, Tdg, BuildTdg, LintHotspot, Comprehensive,
//! Duplicates, DefectPrediction, Provability, Clippy

use crate::cli::{self, AnalyzeCommands};
use anyhow::Result;
use std::path::Path;

/// Route deep context analysis command
pub(super) async fn route_deep_context_analysis(cmd: AnalyzeCommands) -> Result<()> {
    if let AnalyzeCommands::DeepContext {
        path,
        project_path,
        output,
        format,
        full,
        include,
        exclude,
        period_days,
        dag_type,
        max_depth,
        include_patterns,
        exclude_patterns,
        cache_strategy,
        parallel,
        verbose,
        top_files,
    } = cmd
    {
        let path = project_path.unwrap_or(path);
        // `Option` all the way through: the handler refuses both flags, and a
        // refusal must fire only when the USER passed one. They used to carry
        // clap defaults, so the handler could not distinguish that from a
        // default and dropped them silently instead.
        let converted_dag_type = dag_type.map(convert_deep_context_dag_type);
        let converted_cache_strategy = cache_strategy.map(convert_cache_strategy);

        crate::cli::handlers::advanced_analysis_handlers::handle_analyze_deep_context(
            path,
            output,
            format,
            full,
            include,
            exclude,
            period_days,
            converted_dag_type,
            max_depth,
            include_patterns,
            exclude_patterns,
            converted_cache_strategy,
            parallel.is_some(),
            verbose,
            top_files,
        )
        .await
    } else {
        unreachable!("Expected DeepContext command")
    }
}

/// Convert deep context DAG type to standard DAG type
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub(crate) fn convert_deep_context_dag_type(dag_type: cli::DeepContextDagType) -> cli::DagType {
    match dag_type {
        cli::DeepContextDagType::CallGraph => cli::DagType::CallGraph,
        cli::DeepContextDagType::ImportGraph => cli::DagType::ImportGraph,
        cli::DeepContextDagType::Inheritance => cli::DagType::Inheritance,
        cli::DeepContextDagType::FullDependency => cli::DagType::FullDependency,
    }
}

/// Convert cache strategy to string
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub(crate) fn convert_cache_strategy(strategy: cli::DeepContextCacheStrategy) -> String {
    match strategy {
        cli::DeepContextCacheStrategy::Normal => "normal".to_string(),
        cli::DeepContextCacheStrategy::ForceRefresh => "force-refresh".to_string(),
        cli::DeepContextCacheStrategy::Offline => "offline".to_string(),
    }
}
/// Route TDG analysis command
pub(super) async fn route_tdg_analysis(cmd: AnalyzeCommands) -> Result<()> {
    if let AnalyzeCommands::Tdg {
        path,
        threshold,
        top_files,
        format,
        include_components,
        output,
        critical_only,
        verbose,
        ml,
    } = cmd
    {
        // GH-97, same defect and same refusal as `analyze complexity --ml`:
        // `ml: _` threw the flag away and `TdgAnalysisConfig` was built without
        // it, so `analyze tdg --ml` printed the heuristic weighted-sum scores
        // while --help promised "trained ML models instead of heuristic
        // weighted sums". Refuse rather than relabel.
        super::reject_unimplemented_ml(ml, "analyze tdg", "TDG scores")?;
        crate::cli::ensure_analysis_path_exists(&path)?;

        use crate::cli::handlers::new_tdg_handler::TdgAnalysisConfig;

        let config = TdgAnalysisConfig {
            path,
            threshold: Some(threshold),
            top_files: Some(top_files),
            format,
            include_components,
            output,
            critical_only,
            verbose,
        };

        crate::cli::handlers::new_tdg_handler::handle_analyze_tdg(config).await
    } else {
        unreachable!("Expected Tdg command")
    }
}

/// Run cargo build step for build-tdg command
fn run_cargo_build(path: &Path, release: bool) -> Result<()> {
    use std::process::Command;
    println!("\u{1f4e6} Building project...");
    let mut build_cmd = Command::new("cargo");
    build_cmd.arg("build");
    if release {
        build_cmd.arg("--release");
    }
    build_cmd.current_dir(path);
    let output = crate::utils::own_cargo::output(&build_cmd)?;
    eprint!("{}", String::from_utf8_lossy(&output.stderr));
    if !output.status.success() {
        anyhow::bail!("Build failed with exit code: {:?}", output.status.code());
    }
    println!("\u{2705} Build successful\n");
    Ok(())
}

/// Where `pmat tdg baseline create`, the TDG hooks and older versions keep a project's baseline.
const BASELINES: [&str; 3] = [
    ".pmat-baseline.json",
    ".pmat/tdg-baseline.json",
    ".pmat/baseline.json",
];

/// Fail when a file under `path` scores worse than in the project's baseline.
///
/// Without a baseline, or when the check could not start, this printed a warning and passed.
/// It says everything on stderr: stdout holds the report.
async fn check_quality_regression(path: &Path) -> Result<()> {
    use crate::cli::handlers::tdg_handlers::regression_since;
    use crate::tdg::{GateConfig, TdgAnalyzer, TdgConfig};

    let mut baselines = BASELINES.iter().map(|name| path.join(name));
    let Some(baseline) = baselines.find(|file| file.is_file()) else {
        return Err(crate::cli_exit::configuration_error(anyhow::anyhow!(
            "--fail-on-regression needs a baseline, and {} has none. \
             `pmat tdg baseline create` records one.",
            path.display()
        )));
    };
    eprintln!("🔍 Comparing with {}...", baseline.display());
    let analyzer = TdgAnalyzer::with_storage_at(TdgConfig::default(), path)?;
    let config = GateConfig::default();
    let result = regression_since(&analyzer, &baseline, path, config, true).await?;
    for violation in &result.violations {
        eprintln!("  {}: {}", violation.path.display(), violation.message);
    }
    eprintln!("{}", result.message);
    if !result.passed {
        anyhow::bail!("Quality regression detected");
    }
    Ok(())
}

/// Route build-tdg analysis command (build + TDG quality gate)
pub(super) async fn route_build_tdg_analysis(cmd: AnalyzeCommands) -> Result<()> {
    let AnalyzeCommands::BuildTdg {
        path,
        release,
        threshold,
        fail_on_regression,
        tdg_only,
        top_files,
        format,
        output,
    } = cmd
    else {
        unreachable!("Expected BuildTdg command")
    };

    use crate::cli::handlers::new_tdg_handler::TdgAnalysisConfig;

    if !tdg_only {
        run_cargo_build(&path, release)?;
    }

    // This banner was the one progress line on stdout (every sibling line in
    // new_tdg_handler uses eprintln!), so it landed ahead of the JSON/SARIF
    // document and `analyze build-tdg -f json | jq` failed to parse for
    // everyone. Progress belongs on stderr; stdout carries the document only.
    eprintln!("\u{1f4ca} Running TDG analysis...");
    let config = TdgAnalysisConfig {
        path: path.clone(),
        threshold: Some(threshold),
        top_files: Some(top_files),
        format,
        include_components: false,
        output,
        critical_only: false,
        verbose: false,
    };

    // `build-tdg` is the gated entry point: its --threshold used to be
    // discarded, so the documented "fails fast if TDG score exceeds threshold"
    // gate exited 0 for every threshold from 0.0 to 1000.
    let result = crate::cli::handlers::new_tdg_handler::handle_analyze_tdg_gated(config).await;

    if fail_on_regression {
        check_quality_regression(&path).await?;
    }

    result
}

/// Route lint hotspot analysis command
pub(super) async fn route_lint_hotspot_analysis(cmd: AnalyzeCommands) -> Result<()> {
    if let AnalyzeCommands::LintHotspot {
        path,
        project_path,
        file,
        format,
        max_density,
        min_confidence,
        enforce,
        dry_run,
        enforcement_metadata,
        output,
        perf,
        clippy_flags,
        top_files,
        include,
        exclude,
    } = cmd
    {
        let path = project_path.unwrap_or(path);
        crate::cli::handlers::lint_hotspot_handlers::handle_analyze_lint_hotspot(
            path,
            file,
            format,
            max_density,
            min_confidence,
            enforce,
            dry_run,
            enforcement_metadata,
            output,
            perf,
            clippy_flags,
            top_files,
            include,
            exclude,
        )
        .await
    } else {
        unreachable!("Expected LintHotspot command")
    }
}

/// Route comprehensive analysis command
pub(super) async fn route_comprehensive_analysis(cmd: AnalyzeCommands) -> Result<()> {
    if let AnalyzeCommands::Comprehensive {
        path,
        project_path,
        file,
        files,
        format,
        include_duplicates,
        include_dead_code,
        include_defects,
        include_complexity,
        include_tdg,
        confidence_threshold,
        min_lines,
        include,
        exclude,
        output,
        perf,
        executive_summary,
        top_files,
    } = cmd
    {
        let path = project_path.unwrap_or(path);
        // `top_files: _` here plus a hardcoded `top_files: 20` in the wrapper
        // below made `--top-files` unobservable twice over: the flag was
        // dropped at the route, and the value the config carried was a literal.
        crate::cli::handlers::advanced_analysis_handlers::handle_analyze_comprehensive(
            path,
            file,
            files,
            format,
            include_duplicates,
            include_dead_code,
            include_defects,
            include_complexity,
            include_tdg,
            confidence_threshold,
            min_lines,
            include,
            exclude,
            output,
            perf,
            executive_summary,
            top_files,
        )
        .await
    } else {
        unreachable!("Expected Comprehensive command")
    }
}

/// Route duplicates analysis command
pub(super) async fn route_duplicates_analysis(cmd: AnalyzeCommands) -> Result<()> {
    if let AnalyzeCommands::Duplicates {
        path,
        project_path,
        detection_type,
        threshold,
        min_lines,
        max_tokens,
        format,
        perf,
        include,
        exclude,
        output,
        top_files,
    } = cmd
    {
        let path = project_path.unwrap_or(path);
        let config = crate::cli::handlers::duplication_analysis::DuplicateAnalysisConfig {
            project_path: path,
            detection_type,
            threshold: f64::from(threshold),
            min_lines,
            max_tokens,
            format,
            perf,
            include,
            exclude,
            output,
            top_files,
        };
        crate::cli::handlers::duplication_analysis::handle_analyze_duplicates(config).await
    } else {
        unreachable!("Expected Duplicates command")
    }
}

/// Route defect prediction analysis command
pub(super) async fn route_defect_prediction_analysis(cmd: AnalyzeCommands) -> Result<()> {
    if let AnalyzeCommands::DefectPrediction {
        path,
        project_path,
        confidence_threshold,
        min_lines,
        include_low_confidence,
        format,
        high_risk_only,
        include_recommendations,
        include,
        exclude,
        output,
        perf,
        top_files,
        jit,
    } = cmd
    {
        use crate::cli::handlers::defect_prediction_handler::DefectPredictionConfig;

        let path = project_path.unwrap_or(path);
        if jit {
            return emit_jit_defect_report(&path);
        }
        let config = DefectPredictionConfig {
            project_path: path,
            confidence_threshold,
            min_lines,
            include_low_confidence,
            format,
            high_risk_only,
            include_recommendations,
            include,
            exclude,
            output,
            perf,
            top_files,
        };

        crate::cli::handlers::defect_prediction_handler::handle_analyze_defect_prediction(config)
            .await
    } else {
        unreachable!("Expected DefectPrediction command")
    }
}

fn emit_jit_defect_report(path: &std::path::Path) -> Result<()> {
    let report = crate::services::jit_defect_signals::analyze_git_jit_signals(
        path,
        crate::services::jit_defect_signals::DEFAULT_JIT_WINDOW_DAYS,
    )?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

/// Route provability analysis command
pub(super) async fn route_provability_analysis(cmd: AnalyzeCommands) -> Result<()> {
    if let AnalyzeCommands::Provability {
        path,
        project_path,
        functions,
        analysis_depth,
        format,
        high_confidence_only,
        include_evidence,
        output,
        top_files,
    } = cmd
    {
        use crate::cli::handlers::provability_handler::ProvabilityConfig;

        // A KNOB WIRED TO NOTHING IS WORSE THAN NO KNOB. `--analysis-depth`
        // documented "number of iterations"; the analyzer runs no iteration
        // (`AbstractInterpreter::analyze_iteration` has no caller) and its depth
        // is the fixed `ANALYSIS_DEPTH`. Every value from 0 to 1000 produced the
        // same report. Refuse rather than accept and ignore (#920).
        if analysis_depth.is_some() {
            anyhow::bail!(
                "--analysis-depth is not implemented: provability scores each function once \
                 from its source, with no iteration to bound, so every value produced the same \
                 report. Re-run `analyze provability` without --analysis-depth."
            );
        }

        let path = project_path.unwrap_or(path);
        let config = ProvabilityConfig {
            project_path: path,
            functions,
            analysis_depth: crate::services::lightweight_provability_analyzer::ANALYSIS_DEPTH,
            format,
            high_confidence_only,
            include_evidence,
            output,
            top_files,
        };

        crate::cli::handlers::provability_handler::handle_analyze_provability(config).await
    } else {
        unreachable!("Expected Provability command")
    }
}

/// Route clippy analysis command (complexity: 4)
pub(super) async fn route_clippy_analysis(cmd: AnalyzeCommands) -> Result<()> {
    if let AnalyzeCommands::Clippy {
        path,
        project_path,
        confidence,
        dry_run,
        fix_codes,
        output,
        perf: _perf,
    } = cmd
    {
        let path = project_path.unwrap_or(path);
        // Call the auto_clippy_fix MCP tool function directly
        use crate::mcp_pmcp::tools::auto_clippy_fix::auto_clippy_fix;

        let confidence_level = Some(confidence.clone());
        let codes = if fix_codes.is_empty() {
            None
        } else {
            Some(fix_codes.clone())
        };

        let result = auto_clippy_fix(
            Some(path.to_string_lossy().to_string()),
            confidence_level,
            Some(dry_run),
            codes,
        )
        .await?;

        let report = clippy_result_payload(&result);

        if let Some(output_path) = output {
            use std::fs;
            fs::write(&output_path, &report)?;
            eprintln!("\u{1f4c1} Results written to {}", output_path.display());
        } else {
            println!("{report}");
        }

        if result.is_error {
            anyhow::bail!("Clippy analysis failed");
        }

        Ok(())
    } else {
        unreachable!("Expected Clippy command")
    }
}

/// The JSON payload an MCP tool result carries, as a CLI report.
///
/// `analyze clippy` used to `eprintln!("{result:?}")` — the Debug rendering of
/// the MCP transport envelope — so stdout was empty and the only output was an
/// unparseable `CallToolResult { content: [Text { text: "{\n \"action\"…" }],
/// is_error: false, … }` on stderr. The envelope is an implementation detail of
/// the MCP server; a CLI prints the payload, on stdout, so it can be piped.
fn clippy_result_payload(result: &pmcp::ToolResult) -> String {
    let texts: Vec<&str> = result
        .content
        .iter()
        .filter_map(|c| match c {
            pmcp::Content::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();

    if texts.is_empty() {
        // Never invent a report: say the tool returned no text payload.
        return serde_json::json!({
            "error": "clippy analysis returned no text content",
            "is_error": result.is_error,
        })
        .to_string();
    }

    texts.join("\n")
}

#[cfg(test)]
mod converter_tests {
    //! Wave 39 PR4 — pure-helper tests for advanced_routes.rs.
    //! The async route_* functions remain untested (heavy I/O / handler chains).
    use super::*;

    /// `build-tdg --fail-on-regression` passed when there was no baseline, and it did not
    /// find the one that `pmat tdg baseline create` writes.
    #[tokio::test]
    async fn test_fail_on_regression_needs_a_baseline_and_reads_it() {
        use crate::tdg::{BaselineEntry, ComponentScores, Grade, TdgBaseline, TdgScore};
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        std::fs::write(root.join("a.rs"), "pub fn a() -> i32 {\n    1\n}\n").expect("a.rs");
        let refusal = check_quality_regression(root).await;
        let refusal = refusal.expect_err("there is no baseline");
        assert_eq!(
            crate::cli_exit::code_for(&refusal),
            crate::cli_exit::ExitCode::ConfigurationError
        );

        // The second score is more than any file can have.
        for (total, passes) in [(0.0, true), (200.0, false)] {
            let entry = BaselineEntry {
                content_hash: blake3::hash(b"an older version of the file"),
                score: TdgScore {
                    total,
                    grade: Grade::from_score(total),
                    ..TdgScore::default()
                },
                components: ComponentScores::default(),
                git_context: None,
            };
            let mut baseline = TdgBaseline::new(None);
            baseline.add_entry("./a.rs".into(), entry);
            baseline
                .save(root.join(BASELINES[0]))
                .expect("save the baseline");
            assert_eq!(check_quality_regression(root).await.is_ok(), passes);
        }
    }

    // ── convert_deep_context_dag_type ───────────────────────────────────────

    #[test]
    fn test_convert_dag_type_call_graph() {
        assert!(matches!(
            convert_deep_context_dag_type(cli::DeepContextDagType::CallGraph),
            cli::DagType::CallGraph
        ));
    }

    #[test]
    fn test_convert_dag_type_import_graph() {
        assert!(matches!(
            convert_deep_context_dag_type(cli::DeepContextDagType::ImportGraph),
            cli::DagType::ImportGraph
        ));
    }

    #[test]
    fn test_convert_dag_type_inheritance() {
        assert!(matches!(
            convert_deep_context_dag_type(cli::DeepContextDagType::Inheritance),
            cli::DagType::Inheritance
        ));
    }

    #[test]
    fn test_convert_dag_type_full_dependency() {
        assert!(matches!(
            convert_deep_context_dag_type(cli::DeepContextDagType::FullDependency),
            cli::DagType::FullDependency
        ));
    }

    // ── convert_cache_strategy ──────────────────────────────────────────────

    #[test]
    fn test_convert_cache_strategy_normal() {
        assert_eq!(
            convert_cache_strategy(cli::DeepContextCacheStrategy::Normal),
            "normal"
        );
    }

    #[test]
    fn test_convert_cache_strategy_force_refresh() {
        // PIN: hyphenated kebab-case ("force-refresh") not snake_case.
        assert_eq!(
            convert_cache_strategy(cli::DeepContextCacheStrategy::ForceRefresh),
            "force-refresh"
        );
    }

    #[test]
    fn test_convert_cache_strategy_offline() {
        assert_eq!(
            convert_cache_strategy(cli::DeepContextCacheStrategy::Offline),
            "offline"
        );
    }

    // ── clippy_result_payload ───────────────────────────────────────────────

    #[test]
    fn clippy_report_is_the_payload_not_the_mcp_envelope() {
        let payload = "{\n  \"action\": \"analyzed\",\n  \"results\": {}\n}";
        let result = pmcp::ToolResult::new(vec![pmcp::Content::Text {
            text: payload.to_string(),
        }]);

        let report = clippy_result_payload(&result);

        assert_eq!(report, payload);
        assert!(
            serde_json::from_str::<serde_json::Value>(&report).is_ok(),
            "the CLI report must be parseable JSON"
        );
        // What the command used to print: the Debug rendering of the transport
        // envelope, which no consumer can parse.
        assert!(
            serde_json::from_str::<serde_json::Value>(&format!("{result:?}")).is_err(),
            "the MCP envelope Debug rendering is not a report"
        );
    }

    #[test]
    fn clippy_report_says_so_when_there_is_no_text_payload() {
        let result = pmcp::ToolResult::new(vec![]);
        let report = clippy_result_payload(&result);
        assert!(report.contains("no text content"), "got: {report}");
    }
}
