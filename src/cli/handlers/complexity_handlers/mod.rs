//! Complexity analysis command handlers with refactored dead code handler
//!
//! This module contains all complexity-related command implementations
//! extracted from the main CLI module to reduce cognitive complexity.

mod analysis;
mod churn;
mod output;
mod satd;
mod watch;

// Re-export public items
pub use churn::handle_analyze_churn;
pub use output::format_satd_summary;
pub use satd::handle_analyze_satd;

use crate::cli::{ComplexityOutputFormat, DagType};
use anyhow::Result;
use std::path::PathBuf;

// Re-export submodule items for tests
#[cfg(test)]
pub(crate) use analysis::{analyze_multiple_files, analyze_single_file, has_complexity_violations};

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod complexity_handlers_tests;

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod ast_provenance_tests;

/// Configuration for complexity analysis operations
///
/// This struct centralizes all configuration parameters and provides
/// helper methods to reduce the complexity of the main handler function.
/// Following Toyota Way single responsibility principle.
#[derive(Debug, Clone)]
pub(crate) struct ComplexityConfig {
    project_path: PathBuf,
    toolchain: Option<String>,
    max_cyclomatic: u16,
    max_cognitive: u16,
    include: Vec<String>,
    timeout: u64,
    top_files: usize,
}

impl ComplexityConfig {
    /// Create configuration from CLI arguments
    fn from_args(
        project_path: PathBuf,
        toolchain: Option<String>,
        max_cyclomatic: Option<u16>,
        max_cognitive: Option<u16>,
        include: Vec<String>,
        timeout: u64,
        top_files: usize,
    ) -> Self {
        Self {
            project_path,
            toolchain,
            max_cyclomatic: max_cyclomatic.unwrap_or(10),
            max_cognitive: max_cognitive.unwrap_or(15),
            include,
            timeout,
            top_files,
        }
    }

    /// Detect toolchain for the project, returning detected toolchain or None for multi-language
    fn detect_toolchain(&self) -> Option<String> {
        self.toolchain
            .clone()
            .or_else(|| crate::cli::analysis_utilities::detect_toolchain(&self.project_path))
    }
}

/// Handle complexity analysis command with MCP tool composition support
///
/// This function enables AI agents to perform sophisticated code analysis workflows
/// by supporting three distinct modes of operation:
///
/// 1. **Project Mode**: Analyze entire project using include patterns
/// 2. **Single File Mode**: Deep analysis of one specific file
/// 3. **Multi-File Mode**: Process specific file lists for MCP tool chaining
///
/// # Filtering Behavior
///
/// When `max_cyclomatic` or `max_cognitive` thresholds are specified:
/// - Only files containing functions that EXCEED the thresholds are included
/// - This filtering happens BEFORE the `top_files` limit is applied
/// - A file with all functions below the threshold will be excluded from results
///
/// # MCP Tool Composition Examples
///
/// ```no_run
/// // Example 1: AI agent discovers complexity hotspots
/// use std::path::PathBuf;
/// use pmat::cli::{ComplexityOutputFormat, handlers::complexity_handlers::handle_analyze_complexity};
///
/// # async fn mcp_workflow_example() -> anyhow::Result<()> {
/// // Step 1: Find top 5 most complex files
/// handle_analyze_complexity(
///     PathBuf::from("."),
///     None,                           // file
///     vec![],                         // files (empty = project mode)
///     Some("rust".to_string()),       // toolchain
///     ComplexityOutputFormat::Json,   // format for parsing
///     None,                           // output (stdout)
///     Some(20),                       // max_cyclomatic
///     Some(15),                       // max_cognitive
///     vec![],                         // include patterns
///     false,                          // watch
///     5,                              // top_files = 5 hotspots
///     false,                          // fail_on_violation
///     60,                             // timeout (seconds)
/// ).await?;
///
/// // AI agent would parse JSON output to extract file paths:
/// // let hotspot_files = parse_json_extract_paths(json_output);
///
/// // Step 2: Deep analyze just those hotspot files
/// let hotspot_files = vec![
///     PathBuf::from("src/complex_module.rs"),
///     PathBuf::from("src/legacy_code.rs"),
/// ];
///
/// handle_analyze_complexity(
///     PathBuf::from("."),
///     None,                           // file
///     hotspot_files,                  // files (MCP composition)
///     Some("rust".to_string()),       // toolchain
///     ComplexityOutputFormat::Json,   // format
///     None,                           // output
///     Some(10),                       // stricter threshold
///     Some(8),                        // stricter threshold
///     vec![],                         // include patterns
///     false,                          // watch
///     0,                              // top_files (show all)
///     false,                          // fail_on_violation
///     60,                             // timeout (seconds)
/// ).await?;
/// # Ok(())
/// # }
/// ```
///
/// ```no_run
/// // Example 2: AI agent builds refactoring pipeline
/// use std::path::PathBuf;
/// use pmat::cli::{ComplexityOutputFormat, handlers::complexity_handlers::handle_analyze_complexity};
///
/// # async fn mcp_refactor_pipeline() -> anyhow::Result<()> {
/// // Step 1: Identify files needing refactoring
/// let candidate_files = vec![
///     PathBuf::from("src/user_service.rs"),
///     PathBuf::from("src/payment_processor.rs"),
///     PathBuf::from("src/notification_engine.rs"),
/// ];
///
/// // Step 2: Analyze complexity metrics for prioritization
/// handle_analyze_complexity(
///     PathBuf::from("."),
///     None,                           // file
///     candidate_files,                // files (targeted analysis)
///     Some("rust".to_string()),       // toolchain
///     ComplexityOutputFormat::Json,   // format for decision making
///     None,                           // output
///     Some(15),                       // max_cyclomatic
///     Some(12),                       // max_cognitive
///     vec![],                         // include patterns
///     false,                          // watch
///     0,                              // top_files (analyze all provided)
///     false,                          // fail_on_violation
///     60,                             // timeout (seconds)
/// ).await?;
///
/// // AI agent would then:
/// // 1. Parse complexity metrics
/// // 2. Prioritize by technical debt impact
/// // 3. Generate refactoring recommendations
/// // 4. Chain to other pmat tools (dead-code, duplicates, etc.)
/// # Ok(())
/// # }
/// ```
///
/// # Threshold Filtering Examples
///
/// ```no_run
/// // Example: Filtering behavior with --max-cyclomatic
/// use std::path::PathBuf;
/// use pmat::cli::{ComplexityOutputFormat, handlers::complexity_handlers::handle_analyze_complexity};
///
/// # async fn threshold_filtering_example() -> anyhow::Result<()> {
/// // Scenario: Find only files with functions exceeding cyclomatic complexity of 20
/// handle_analyze_complexity(
///     PathBuf::from("."),
///     None,                           // file
///     vec![],                         // files
///     Some("rust".to_string()),       // toolchain
///     ComplexityOutputFormat::Json,   // format
///     None,                           // output
///     Some(20),                       // max_cyclomatic - only show files with functions > 20
///     None,                           // max_cognitive
///     vec!["src/**/*.rs".to_string()],// include patterns
///     false,                          // watch
///     10,                             // top_files
///     false,                          // fail_on_violation
///     60,                             // timeout (seconds)
/// ).await?;
///
/// // Expected behavior:
/// // - File with functions [5, 10, 15] complexity -> EXCLUDED (all below 20)
/// // - File with functions [5, 25, 10] complexity -> INCLUDED (one function > 20)
/// // - File with functions [21, 30, 40] complexity -> INCLUDED (all above 20)
/// # Ok(())
/// # }
/// ```
///
/// ```no_run
/// // Example: Combined threshold filtering
/// use std::path::PathBuf;
/// use pmat::cli::{ComplexityOutputFormat, handlers::complexity_handlers::handle_analyze_complexity};
///
/// # async fn combined_threshold_example() -> anyhow::Result<()> {
/// // Scenario: Find files with either high cyclomatic OR high cognitive complexity
/// handle_analyze_complexity(
///     PathBuf::from("."),
///     None,                           // file
///     vec![],                         // files
///     Some("rust".to_string()),       // toolchain
///     ComplexityOutputFormat::Json,   // format
///     None,                           // output
///     Some(15),                       // max_cyclomatic
///     Some(12),                       // max_cognitive
///     vec!["src/**/*.rs".to_string()],// include patterns
///     false,                          // watch
///     5,                              // top_files - applied AFTER filtering
///     false,                          // fail_on_violation
///     60,                             // timeout (seconds)
/// ).await?;
///
/// // Expected behavior:
/// // - Files are first filtered to only include those with functions exceeding either threshold
/// // - Then the top 5 most complex files from the filtered set are returned
/// // - A file needs at least ONE function with cyclomatic > 15 OR cognitive > 12 to be included
/// # Ok(())
/// # }
/// ```
///
/// # Parameters
///
/// * `project_path` - Root directory of the project
/// * `file` - Single file for focused analysis (conflicts with `files`)
/// * `files` - **MCP Composition**: List of specific files to analyze
/// * `toolchain` - Language detection override
/// * `format` - Output format (JSON recommended for MCP workflows)
/// * `output` - File output path (None = stdout for MCP parsing)
/// * `max_cyclomatic` - Complexity threshold for violations
/// * `max_cognitive` - Cognitive load threshold for violations
/// * `include` - Glob patterns for project mode (conflicts with `files`)
/// * `watch` - Continuous analysis mode
/// * `top_files` - Limit output to N most complex files
///
/// # Exit Status
///
/// The command returns different exit codes based on results (addressing issue #28):
/// - `0`: Success - no violations found, all violations below threshold, or --fail-on-violation not specified
/// - `1`: Failure - violations found that exceed thresholds AND --fail-on-violation flag is used
///
/// ```bash
/// # Exit with code 0 even if violations found (default behavior)
/// pmat analyze complexity --max-cyclomatic 10
///
/// # Exit with code 1 if violations exceed threshold
/// pmat analyze complexity --max-cyclomatic 10 --fail-on-violation
/// ```
///
/// # Returns
///
/// JSON-structured complexity analysis suitable for MCP tool chaining
#[allow(clippy::too_many_arguments)]
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub async fn handle_analyze_complexity(
    project_path: PathBuf,
    file: Option<PathBuf>,
    files: Vec<PathBuf>,
    toolchain: Option<String>,
    format: ComplexityOutputFormat,
    output: Option<PathBuf>,
    max_cyclomatic: Option<u16>,
    max_cognitive: Option<u16>,
    include: Vec<String>,
    watch: bool,
    top_files: usize,
    fail_on_violation: bool,
    timeout: u64,
) -> Result<()> {
    if watch {
        #[cfg(feature = "watch")]
        {
            return watch::handle_watch_mode(
                &project_path,
                toolchain.as_deref(),
                max_cyclomatic,
                max_cognitive,
                include,
                timeout,
                top_files,
                format,
                output.as_deref(),
            );
        }
        #[cfg(not(feature = "watch"))]
        {
            anyhow::bail!("Watch mode requires the 'watch' feature. Rebuild with: cargo build --features watch");
        }
    }

    // GH-682: this used to be a bare `project_path.exists()` check, which a
    // `chmod 000` directory passes — the walk then found zero files and the
    // command exited 0 with "⚠️  Warning: No files were found or analyzed",
    // reporting a clean pass over content it was denied access to. The shared
    // guard also refuses a directory whose entries cannot be listed, which is
    // what `analyze satd` already did (exit 1, "Permission denied").
    crate::cli::ensure_analysis_path_exists(&project_path)?;

    // Create configuration and analyze files
    let config = ComplexityConfig::from_args(
        project_path,
        toolchain,
        max_cyclomatic,
        max_cognitive,
        include,
        timeout,
        top_files,
    );

    // Issue #1068 (#1050 P6). A number the regex counter guessed and a number
    // `syn` derived were shaped identically in the document; the only
    // disclosure was a stderr warning, which `--format json` and `--output`
    // both discard. Arm the provenance ledger for the walk, collect it below,
    // and publish it beside the population it partitions.
    let provenance_run = crate::cli::language_analyzer::ast_fallback::arm().await;
    let analyzed = analysis::analyze_files_by_mode_with_census(file, files, &config).await;
    let recorded_provenance = crate::cli::language_analyzer::ast_fallback::take(provenance_run);
    let analyzed = analyzed?;
    let mut file_metrics = analyzed.metrics;

    // Track original count before filtering for better UX
    let original_file_count = file_metrics.len();

    // Issue #1050 P3. `files_discovered` used to be `original_file_count` — the
    // number of files that PRODUCED METRICS — so it equalled `files_analyzed`
    // on every run with no thresholds set, and a consumer using it as a
    // coverage denominator was handed the numerator. On forjar the same run's
    // human output said `370 of 2099 file(s) were not analyzed` while the JSON
    // said `files_analyzed: 1729, files_discovered: 1729`; on aprender, 8,850
    // walked-and-skipped files were invisible.
    //
    // The census is what the human formatter already computed, carried out of
    // the analysis rather than recomputed here — the walk runs once, so the
    // sentence and the field cannot disagree.
    //
    // `None` is not 0: single-file and explicit-file modes have no population
    // to compare against, and there the discovered count is the analysed one.
    let files_discovered = analyzed
        .census
        .as_ref()
        .map_or(original_file_count, |c| c.total);
    let skipped_by_reason = analyzed.census.as_ref().map(|c| output::SkipCensus {
        not_analyzed: c.missing,
        no_analyzer: c.no_analyzer.clone(),
        unmeasured_supported: c.unmeasured_supported.clone(),
        excluded_by_ignore: c.excluded_by_ignore.clone(),
    });

    // #1015. GH-682 above closes "the tree is not there / cannot be read"; an
    // EMPTY but perfectly readable directory got past it and printed
    //
    //     Complexity Analysis Summary
    //       Files analyzed: 0
    //       Median Cyclomatic: 0.0   Max Cyclomatic: 0   …
    //
    // on STDOUT with exit 0. The one line that disclosed the empty denominator
    // ("⚠️  Warning: No files were found or analyzed") went to stderr, so
    // `--output`, a pipe and `--format json` all carried a report of zeros
    // indistinguishable from a genuinely simple codebase. A median over an
    // empty population is not 0.0, it is undefined.
    //
    // The check is on the DISCOVERED count, not the filtered one: files that
    // were read and then dropped by --max-cyclomatic/--max-cognitive are a
    // measured zero, and that case keeps its own warning and exit 0 below.
    crate::cli::ensure_source_files_were_analyzed(
        "complexity",
        &config.project_path,
        original_file_count,
    )?;

    // The summary is aggregated over every file that was measured: not only over those above the
    // limits (GH-2722: "Files analyzed: 0, Max Cyclomatic: 0" for a file with functions), and
    // NOT over the --top-files slice. It used to be computed after truncation
    // while `total_files` was overwritten with the whole-project count, so one
    // unchanged 1070-file tree reported total_files 1070 next to
    // total_functions 159 (true value 10148, 64x low), technical_debt_hours
    // 388.75 (true 1644.25) and max_cyclomatic 29 (true project max 31) — the
    // default --top-files 10 was a cap wearing the word "total".
    let analyzed_file_count = file_metrics.len();
    let aggregated_metrics = file_metrics.clone();
    analysis::apply_complexity_filters(&mut file_metrics, max_cyclomatic, max_cognitive);
    let over_the_limits = file_metrics.len();

    // The tally is over the files this run MEASURED — the same population
    // `files_analyzed` counts — not over the ledger's own length. A
    // bucket breakdown whose denominator is itself cannot be wrong, which is
    // exactly the unfalsifiable shape issue #1065 was about.
    let provenance = crate::cli::language_analyzer::ast_fallback::tally(
        &recorded_provenance,
        aggregated_metrics.iter().map(|m| m.path.as_str()),
    );
    if provenance.heuristic_fallback > 0 {
        crate::status_eprintln!(
            "   {} of {} analyzed file(s) fell back from AST to heuristics; \
             their counts are regex-derived (listed as \"analysis\": \
             \"heuristic_fallback\" by --format json)",
            provenance.heuristic_fallback,
            provenance.analyzed
        );
    }

    analysis::apply_top_files_limit(&mut file_metrics, config.top_files);
    let files_truncated = file_metrics.len() < over_the_limits;

    // Check if all files were filtered out and provide helpful message
    if original_file_count > 0 && file_metrics.is_empty() {
        eprintln!(
            "\n⚠️  Warning: All {} file(s) were filtered out",
            original_file_count
        );
        eprintln!("   No functions found exceeding the complexity thresholds:");
        if let Some(cyc) = max_cyclomatic {
            eprintln!("   - Cyclomatic complexity > {}", cyc);
        }
        if let Some(cog) = max_cognitive {
            eprintln!("   - Cognitive complexity > {}", cog);
        }
        eprintln!("\n💡 Suggestions:");
        eprintln!("   1. Lower the thresholds using --max-cyclomatic or --max-cognitive");
        eprintln!("   2. Remove thresholds to see all files");
        eprintln!("   3. Use --verbose to see detailed analysis of all files\n");
    }

    // Aggregate over every analyzed file, then list only the top-N slice.
    // `total_files` now means "files this summary aggregates", which is what
    // the other summary fields are computed from.
    let summary = analysis::build_report_over_analyzed_files(
        aggregated_metrics,
        file_metrics.clone(),
        max_cyclomatic,
        max_cognitive,
    );

    // Format and write output
    let listing = output::ListingDisclosure {
        top_files,
        files_listed: file_metrics.len(),
        files_analyzed: analyzed_file_count,
        files_discovered,
        skipped_note: skipped_by_reason,
        truncated: files_truncated,
        provenance,
        per_file_provenance: recorded_provenance,
    };
    output::format_and_write_output(&summary, &file_metrics, format, output, listing).await?;

    // Check violations if required
    analysis::check_complexity_violations(
        &file_metrics,
        fail_on_violation,
        max_cyclomatic,
        max_cognitive,
    );

    Ok(())
}

include!("dag.rs");

/// The diff-scoped complexity check: `analyze complexity --file <p> --diff-scope`.
///
/// Whole-file mode answers "is any function in this file over the limit?" and
/// therefore charges a developer for debt someone else committed — the O11
/// case, a one-line fix in an undebted function of a debted file, is refused
/// with no way to land it but to refactor code the change never touched. This
/// mode answers the narrower question the pre-commit hook should be asking:
/// *did the functions this commit TOUCHES get worse?*
///
/// The rule and the git reads live in
/// [`crate::cli::handlers::hooks_command_handlers::hook_debt_scope`]; this
/// function is the CLI's contract over them — what it prints and what it
/// exits.
///
/// Thresholds default to the same 10/15 [`ComplexityConfig::from_args`] uses,
/// so `--diff-scope` narrows the POPULATION being judged and nothing else.
///
/// # Errors
/// Returns an error — a non-zero exit — when a touched function's debt grew
/// past a limit, and equally when the verdict could not be reached at all
/// (nothing staged at that path, not a Rust source, git unusable). An
/// unreachable verdict is never reported as a pass: that is the shape of
/// "0 violations over 0 files".
pub fn handle_analyze_complexity_diff_scoped(
    file: &std::path::Path,
    max_cyclomatic: Option<u16>,
    max_cognitive: Option<u16>,
) -> Result<()> {
    use crate::cli::handlers::hooks_command_handlers::hook_debt_scope::{
        staged_verdict_for_file, DebtThresholds,
    };

    let thresholds = DebtThresholds {
        max_cyclomatic: u32::from(max_cyclomatic.unwrap_or(10)),
        max_cognitive: u32::from(max_cognitive.unwrap_or(15)),
    };
    let shown = file.display();
    let verdict = staged_verdict_for_file(file, thresholds)?;
    let offenders = verdict.rendered();

    if offenders.is_empty() {
        // The count the hook greps for is printed on the allowed path too:
        // a gate that prints nothing when it passes is indistinguishable from
        // a gate that did not run.
        crate::status_eprintln!(
            "  {shown}: no touched function grew past its limits (Cyclomatic {}, Cognitive {})",
            thresholds.max_cyclomatic,
            thresholds.max_cognitive
        );
        crate::status_eprintln!("Errors: 0");
        return Ok(());
    }

    // Printed in the same shape the whole-file summary uses — "<metric>
    // <measured> > <limit>" — so the hook's existing offender grep reads this
    // output unchanged. It goes to STDERR, not stdout: stdout carries the
    // `--format json` document and any chatter there breaks a JSON consumer at
    // character 0 (#1061), which `complexity_handlers_never_decorate_stdout`
    // enforces. The generated hook merges both streams
    // (`FILE_OUTPUT=$(... 2>&1 | sed ...)`, hook_generation.rs:358), so the
    // grep still sees every offender line.
    crate::status_eprintln!("  {shown}:");
    for offender in &offenders {
        crate::status_eprintln!("    {offender}");
    }
    crate::status_eprintln!("Errors: {}", offenders.len());
    anyhow::bail!(
        "diff-scoped complexity refused {shown}: {}",
        offenders.join("; ")
    )
}
