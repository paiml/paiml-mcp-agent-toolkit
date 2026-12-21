//! Analysis command handlers
//!
//! This module extracts all analysis-related handlers from the main CLI module
//! to reduce complexity and improve organization.
#![cfg_attr(coverage_nightly, coverage(off))]

mod advanced_routes;
mod core_routes;
mod entropy_semantic;
pub mod perf_report;
mod platform_routes;

use crate::cli::colors as c;
use crate::cli::{self, AnalyzeCommands};
use anyhow::Result;

// ── Colour for the HUMAN output of reachability, hardcoded-paths, unrun-tests
// and vacuous-tests.
//
// `--color always` did nothing for these four. Measured against this repository:
// 52, 42, 184 and 53 lines of output respectively, and ZERO ANSI escapes under
// both `--color always` and `--color never` — byte-identical. The flag was
// accepted and inert, which is the class this release exists to remove.
//
// Colouring lives HERE, at the print site, and NOT inside `summary()`. The same
// `summary()` string is embedded verbatim into the machine-readable payloads
// (`"summary": report.summary()`), and `colors_enabled()` is a process-wide
// oracle that answers "yes" whenever stdout is a tty — so colour inside
// `summary()` would put raw escapes inside a JSON string field any time the
// tool runs under a pty (CI with tty allocation, `script`, an agent harness).
// That is a silent, environment-dependent corruption no local `| jq` reproduces.
//
// It also would have been a fake fix: `summary()` is one line of 42-184, so
// colouring it alone flips the flag-efficacy verdict to "Effective" on a single
// escape byte while the report still reads monochrome.
//
// Every helper is byte-identical to the old format string when colour is off,
// which the tests pin explicitly — a one-sided "is plain" assertion is satisfied
// by a printer that emits no colour at all, and that is the defect shape this
// module keeps re-having (see src/cli/colors.rs).

/// The report's own headline sentence.
fn h_headline(s: &str) -> String {
    c::label(s)
}

/// `  <path>  (N lines, M tests)` — reachability's orphan rows.
fn h_orphan_row(path: &str, lines: usize, tests: usize) -> String {
    format!(
        "  {}  ({} lines, {} tests)",
        c::path(path),
        c::number(&lines.to_string()),
        c::number(&tests.to_string())
    )
}

/// `  [site] file:line  path  (reason)` — hardcoded-paths findings.
fn h_hardcoded_row(site: &str, file: &str, line: usize, path: &str, reason: &str) -> String {
    format!(
        "  [{}] {}:{}  {}  ({})",
        c::label(site),
        c::path(file),
        c::number(&line.to_string()),
        path,
        c::dim(reason)
    )
}

/// `  [bucket] N test(s)` — unrun-tests bucket headers.
fn h_bucket_header(bucket: &str, n: usize) -> String {
    format!(
        "  [{}] {} test(s)",
        c::label(bucket),
        c::number(&n.to_string())
    )
}

/// `      <path>` — a member row under a bucket.
fn h_member_row(path: &str) -> String {
    format!("      {}", c::path(path))
}

/// `  [kind] file:line  name<detail>` — vacuous-tests rows.
fn h_vacuous_row(kind: &str, file: &str, line: usize, name: &str, detail: &str) -> String {
    format!(
        "  [{}] {}:{}  {}{}",
        c::label(kind),
        c::path(file),
        c::number(&line.to_string()),
        name,
        c::dim(detail)
    )
}

/// A de-emphasised aside: `  skipped: x`, `  unresolved: x`, `  leg: x`.
fn h_aside(text: &str) -> String {
    c::dim(text)
}

/// Refuse an `--ml` flag whose scorer is not wired into the handler (GH-97).
///
/// ONE RULE, TWO COMMANDS. `analyze complexity --ml` and `analyze tdg --ml` both
/// promised "trained ML models instead of heuristic weighted sums" and both
/// destructured the flag into `_`, so each returned the heuristic numbers under
/// an ML banner — a relabelling, not a different result. `complexity` was fixed
/// with a bail! written inline and `tdg` was left behind; the refusal lives in
/// one place now so the next `--ml` cannot drift from it.
///
/// # Errors
/// Always, when `ml` is set. That is the point: an honest refusal beats a
/// silent no-op.
pub(super) fn reject_unimplemented_ml(ml: bool, command: &str, scores: &str) -> Result<()> {
    if !ml {
        return Ok(());
    }
    anyhow::bail!(
        "--ml is not implemented: {scores} are still computed by the heuristic formulas, \
         so this flag would relabel them without changing them. \
         Re-run `{command}` without --ml (see GH-97)."
    )
}

include!("reachability_route.rs");

/// Router for all analysis commands - central dispatch for CLI analyze subcommands.
///
/// This function serves as the main entry point for all `pmat analyze` subcommands,
/// routing each command variant to its specific handler implementation. Critical for
/// API stability as it defines the complete analyze command interface.
///
/// # Parameters
///
/// * `cmd` - The specific analyze command variant with all parsed arguments
///
/// # Returns
///
/// * `Ok(())` - Command completed successfully
/// * `Err(anyhow::Error)` - Command execution failed with detailed error context
///
/// # API Stability Contract
///
/// This router maintains the CLI API contract by:
/// - Ensuring all `AnalyzeCommands` variants are handled
/// - Providing consistent parameter forwarding to handlers
/// - Maintaining backward compatibility for existing commands
/// - Preventing API drift through comprehensive parameter mapping
///
/// # Supported Commands
///
/// ## Core Analysis Commands
/// - `complexity` - Cyclomatic and cognitive complexity analysis
/// - `churn` - Code change frequency analysis over time
/// - `dead-code` - Unused code detection and reporting
/// - `dag` - Dependency graph generation and visualization
/// - `satd` - Self-admitted technical debt detection
///
/// ## Advanced Analysis Commands
/// - `deep-context` - Comprehensive project context analysis
/// - `tdg` - Technical debt gravity calculation
/// - `lint-hotspot` - Linting issue density analysis
/// - `makefile` - Makefile structure and rule analysis
/// - `provability` - Formal verification potential assessment
/// - `duplicates` - Code duplication detection
/// - `defect-prediction` - AI-powered defect probability analysis
/// - `comprehensive` - Full multi-faceted analysis suite
/// - `graph-metrics` - Graph centrality and topology metrics
/// - `name-similarity` - Identifier similarity analysis
/// - `proof-annotations` - Proof annotation extraction
/// - `incremental-coverage` - Differential coverage analysis
/// - `symbol-table` - Symbol visibility and reference analysis
/// - `big-o` - Algorithmic complexity analysis
/// - `assemblyscript` - AssemblyScript-specific analysis
/// - `webassembly` - WebAssembly module analysis
///
/// # Examples
///
/// ```ignore
/// use pmat::cli::handlers::analysis_handlers::route_analyze_command;
/// use pmat::cli::commands::AnalyzeCommands;
/// use std::path::PathBuf;
///
/// # tokio_test::block_on(async {
/// // Complexity analysis command
/// let complexity_cmd = AnalyzeCommands::Complexity {
///     project_path: PathBuf::from("/tmp/project"),
///     file: None,
///     files: vec![],
///     toolchain: None,
///     format: pmat::cli::enums::ComplexityOutputFormat::Summary,
///     output: None,
///     max_cyclomatic: None,
///     max_cognitive: None,
///     include: vec![],
///     watch: false,
///     top_files: 10,
///     fail_on_violation: false,
/// };
///
/// // This would normally execute the command
/// // let result = route_analyze_command(complexity_cmd).await;
/// // assert!(result.is_ok());
///
/// // Dead code analysis command
/// let dead_code_cmd = AnalyzeCommands::DeadCode {
///     path: PathBuf::from("/tmp/project"),
///     format: pmat::cli::enums::DeadCodeOutputFormat::Summary,
///     top_files: None,
///     include_unreachable: false,
///     min_dead_lines: 10,
///     include_tests: false,
///     output: None,
///     fail_on_violation: false,
///     max_percentage: 100.0,
/// };
///
/// // DAG analysis command
/// let dag_cmd = AnalyzeCommands::Dag {
///     dag_type: pmat::cli::enums::DagType::CallGraph,
///     project_path: PathBuf::from("/tmp/project"),
///     output: None,
///     max_depth: Some(5),
///     target_nodes: None,
///     filter_external: false,
///     show_complexity: false,
///     include_duplicates: false,
///     include_dead_code: false,
///     enhanced: false,
/// };
///
/// // All commands follow the same routing pattern
/// // Each command variant maps to a specific handler function
/// # });
/// ```
///
/// # Error Handling
///
/// The router implements comprehensive error handling:
/// - Parameter validation errors are propagated from handlers
/// - I/O errors from file operations are wrapped with context
/// - Parse errors include file location information
/// - Analysis failures preserve original error chains
///
/// # Performance Characteristics
///
/// - Route dispatch: O(1) pattern matching
/// - Parameter forwarding: O(1) move semantics
/// - Memory: Minimal overhead, parameters moved to handlers
/// - Concurrency: Handlers may implement parallel processing internally
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub async fn route_analyze_command(cmd: AnalyzeCommands) -> Result<()> {
    // `--perf` has exactly one implementation, and it lives here. Nine of the
    // thirteen subcommands that advertise the flag used to drop it on the floor
    // (see `perf_report` for the roll-call), so `--perf` produced byte-identical
    // output. Timing the dispatch is the only way to make that impossible: a
    // subcommand cannot forget to honour a flag it never sees.
    let perf_label = perf_report::perf_command_label(&cmd);
    let started = std::time::Instant::now();

    let result = dispatch_analyze_command(cmd).await;

    if let Some(label) = perf_label {
        perf_report::emit(label, started.elapsed());
    }

    result
}

/// Route every `analyze` subcommand to its handler, in one total match.
///
/// Split out of [`route_analyze_command`] so the `--perf` measurement wraps
/// every analyze subcommand exactly once.
///
/// **One match, no catch-all.** This used to be seven matches: this one sorted
/// variants into six families, and each family router re-matched and ended in
/// `_ => unreachable!("Expected <family> analysis command")`. Only this match
/// was checked by the compiler, so listing a variant in the wrong family — or
/// adding it to a family and forgetting its router — compiled cleanly and
/// aborted the process at run time. The families survive as comments; the
/// dispatch decision is made once, by name, so that omitting a variant is a
/// compile error.
async fn dispatch_analyze_command(cmd: AnalyzeCommands) -> Result<()> {
    use cli::AnalyzeCommands;

    match cmd {
        // Core analysis commands
        AnalyzeCommands::Bottleneck { .. } => core_routes::route_bottleneck_analysis(cmd).await,
        AnalyzeCommands::Complexity { .. } => core_routes::route_complexity_analysis(cmd).await,
        AnalyzeCommands::Churn { .. } => core_routes::route_churn_analysis(cmd).await,
        AnalyzeCommands::DeadCode { .. } => core_routes::route_dead_code_analysis(cmd).await,
        AnalyzeCommands::Defects { .. } => core_routes::route_defects_analysis(cmd).await,
        AnalyzeCommands::Dag { .. } => core_routes::route_dag_analysis(cmd).await,
        AnalyzeCommands::Satd { .. } => core_routes::route_satd_analysis(cmd).await,

        AnalyzeCommands::Reachability { .. } => route_reachability(cmd).await,

        AnalyzeCommands::HardcodedPaths { .. } => route_hardcoded_paths(cmd).await,

        AnalyzeCommands::UnrunTests { .. } => route_unrun_tests(cmd).await,
        AnalyzeCommands::VacuousTests { .. } => route_vacuous_tests(cmd).await,

        // Advanced analysis commands
        AnalyzeCommands::DeepContext { .. } => {
            advanced_routes::route_deep_context_analysis(cmd).await
        }
        AnalyzeCommands::Tdg { .. } => advanced_routes::route_tdg_analysis(cmd).await,
        AnalyzeCommands::BuildTdg { .. } => advanced_routes::route_build_tdg_analysis(cmd).await,
        AnalyzeCommands::LintHotspot { .. } => {
            advanced_routes::route_lint_hotspot_analysis(cmd).await
        }
        AnalyzeCommands::Comprehensive { .. } => {
            advanced_routes::route_comprehensive_analysis(cmd).await
        }

        // Quality analysis commands
        AnalyzeCommands::Duplicates { .. } => advanced_routes::route_duplicates_analysis(cmd).await,
        AnalyzeCommands::DefectPrediction { .. } => {
            advanced_routes::route_defect_prediction_analysis(cmd).await
        }
        AnalyzeCommands::Provability { .. } => {
            advanced_routes::route_provability_analysis(cmd).await
        }
        AnalyzeCommands::Clippy { .. } => advanced_routes::route_clippy_analysis(cmd).await,
        AnalyzeCommands::Entropy { .. } => entropy_semantic::route_entropy_analysis(cmd).await,

        // Specialized analysis commands
        AnalyzeCommands::GraphMetrics { .. } => {
            platform_routes::route_graph_metrics_analysis(cmd).await
        }
        AnalyzeCommands::NameSimilarity { .. } => {
            platform_routes::route_name_similarity_analysis(cmd).await
        }
        AnalyzeCommands::ProofAnnotations { .. } => {
            platform_routes::route_proof_annotations_analysis(cmd).await
        }
        AnalyzeCommands::IncrementalCoverage { .. } => {
            platform_routes::route_incremental_coverage_analysis(cmd).await
        }
        AnalyzeCommands::CoverageImprove {
            path,
            project_path,
            target,
            max_iterations,
            fast,
            mutation_threshold,
            focus,
            exclude,
            max_targets,
            output,
            format,
        } => {
            let path = project_path.unwrap_or(path);
            crate::cli::handlers::coverage_improve_handler::handle_coverage_improve(
                path,
                target,
                max_iterations,
                fast,
                mutation_threshold,
                focus,
                exclude,
                max_targets,
                output,
                format,
            )
            .await
        }
        AnalyzeCommands::SymbolTable { .. } => {
            platform_routes::route_symbol_table_analysis(cmd).await
        }
        AnalyzeCommands::BigO { .. } => platform_routes::route_big_o_analysis(cmd).await,

        // Language-specific commands
        AnalyzeCommands::AssemblyScript { .. } => {
            platform_routes::route_assemblyscript_analysis(cmd).await
        }
        AnalyzeCommands::WebAssembly { .. } => {
            platform_routes::route_webassembly_analysis(cmd).await
        }
        #[cfg(feature = "wasm-ast")]
        AnalyzeCommands::Wasm { .. } => platform_routes::route_wasm_analysis(cmd).await,
        #[cfg(not(feature = "wasm-ast"))]
        AnalyzeCommands::Wasm { .. } => {
            anyhow::bail!(
                "WASM analysis requires the 'wasm-ast' feature. Build with --features wasm-ast"
            )
        }

        // Deep WASM analysis (binary-only under default wasm-ast; full correlation under deep-wasm)
        #[cfg(any(feature = "wasm-ast", feature = "deep-wasm"))]
        AnalyzeCommands::DeepWasm { .. } => platform_routes::route_deep_wasm_analysis(cmd).await,

        // Mutation testing (feature-gated)
        #[cfg(feature = "mutation-testing")]
        AnalyzeCommands::Mutate { .. } => platform_routes::route_mutation_testing(cmd).await,

        // System commands
        AnalyzeCommands::Makefile { .. } => platform_routes::route_makefile_analysis(cmd).await,

        // Semantic analysis commands (PMAT-SEARCH-011)
        AnalyzeCommands::Cluster { .. } | AnalyzeCommands::Topics { .. } => {
            entropy_semantic::route_semantic_analysis(cmd).await
        }

        // MLOps model analysis (PMAT-500)
        AnalyzeCommands::Models { .. } => platform_routes::route_model_analysis(cmd).await,
    }
}

// Tests re-unified via Operation Logical Atomism
#[cfg(test)]
#[path = "../analysis_handlers_tests.rs"]
mod tests;

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
#[path = "dispatch_totality_tests.rs"]
mod dispatch_totality_tests;

include!("diagnostics_routes.rs");
