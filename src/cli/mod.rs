#![cfg_attr(coverage_nightly, coverage(off))]
//! CLI module for the paiml-mcp-agent-toolkit
//!
//! This module implements the command-line interface using a modular architecture
//! to reduce complexity and improve testability.

pub mod analysis;
pub mod analysis_helpers;
pub mod analysis_utilities;
/// #1029: which `analyze` subcommands MCP advertises, as a total match.
pub mod analyze_mcp_exposure;
pub mod args;
pub mod cache_clearing;
pub mod colors;
pub mod command_dispatcher;
pub mod command_wire_names;
#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
#[path = "command_wire_names_tests.rs"]
mod command_wire_names_tests;
pub mod commands;
pub mod coverage_helpers;
pub mod dead_code_formatter;
pub mod defect_formatter;
pub mod defect_helpers;
pub mod defect_prediction_helpers;
pub mod diagnose;
pub mod drift_detector;
pub mod enums;
pub mod error_context;
pub mod formatting_helpers;
pub mod handlers;
pub mod help_generator;
pub mod language_analyzer;
pub mod mcp_schema_generator;
pub mod name_similarity_helpers;
pub mod output;
pub mod progress;
pub mod proof_annotation_formatter;
pub mod proof_annotation_helpers;
pub mod provability_helpers;
#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
#[path = "readme_commands_tests.rs"]
pub(crate) mod readme_commands_tests;
pub mod registry;
pub mod report_paths;
pub mod semantic_commands;
pub mod symbol_table_helpers;
pub mod tdg_helpers;
pub mod unified_help;
pub mod verify;
mod verify_fresh;
pub mod verify_lint_receipt;

// PMAT-630 (#1034 CASE 1): end-to-end replay of the clippy-red commit the
// pre-commit hook waved through. Declared here rather than dropped in `tests/`
// because `autotests = false` (`Cargo.toml:30`) silently never compiles an
// undeclared test file. `cargo test --lib -- hook_clippy_gate` lists them.
#[cfg(test)]
mod hook_clippy_gate_tests;

// Re-export commonly used types from submodules
pub use commands::{
    AgentCommands, AnalyzeCommands, Cli, Commands, EnforceCommands, Mode, RefactorCommands,
};
pub use enums::*;
pub use handlers::get_timeline_help_text; // Sprint 78: TUI-006
pub use help_generator::HelpGenerator; // Issue #118
pub use mcp_schema_generator::McpSchemaGenerator; // Issue #118
pub use registry::{
    ArgumentMetadata, CommandMetadata, CommandRegistry, ExampleMetadata, McpToolMetadata,
}; // Issue #118
pub use unified_help::{HelpResponse, HelpSearchResult, UnifiedHelpService}; // Issue #118

use crate::stateless_server::StatelessTemplateServer;
use command_dispatcher::CommandDispatcher;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use tracing::{debug, info};

// Type definitions for handler compatibility
#[derive(Debug, Clone)]
/// Information about name.
pub struct NameInfo {
    pub name: String,
    pub kind: String,
    pub file_path: PathBuf,
    pub line: usize,
}

#[derive(Debug, Clone)]
/// Result of name similarity operation.
pub struct NameSimilarityResult {
    pub name: String,
    pub kind: String,
    pub file_path: PathBuf,
    pub line: usize,
    pub similarity: f32,
    pub phonetic_match: bool,
    pub fuzzy_match: bool,
}

#[derive(Debug, Clone)]
/// Configuration for duplicate handler.
pub struct DuplicateHandlerConfig {
    pub project_path: PathBuf,
    pub detection_type: DuplicateType,
    pub threshold: f32,
    pub min_lines: usize,
    pub max_tokens: usize,
    pub format: DuplicateOutputFormat,
    pub perf: bool,
    pub include: Option<String>,
    pub exclude: Option<String>,
    pub output: Option<PathBuf>,
}

/// Early CLI args struct for tracing initialization
#[derive(Debug, Clone)]
pub struct EarlyCliArgs {
    pub verbose: bool,
    pub debug: bool,
    pub trace: bool,
    /// `-q` / `--quiet`. `--help` calls this "Enable quiet mode (errors only)",
    /// but the log level it names was structurally unreachable: this struct had
    /// no `quiet` field and [`log_level_directive`]'s ancestor matched only
    /// `(trace, debug, verbose)`, so the *only* thing `--quiet` did anywhere in
    /// the tree was set `PMAT_QUIET`, read by exactly one call site
    /// ([`progress::quiet_mode_enabled`]) that no analysis command reaches.
    /// `--quiet` was therefore accepted on ~43 commands and observable on none.
    pub quiet: bool,
    pub trace_filter: Option<String>,
    pub is_mcp_server: bool,
}

/// Parse CLI early to extract tracing configuration
///
/// # Examples
///
/// ```rust,ignore
/// use pmat::cli::parse_early_for_tracing;
///
/// // This function reads from std::env::args() and RUST_LOG
/// let args = parse_early_for_tracing();
///
/// // The function always returns valid EarlyCliArgs
/// // Values depend on actual command line arguments
/// ```ignore
#[must_use]
#[cfg_attr(coverage_nightly, coverage(off))]
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub fn parse_early_for_tracing() -> EarlyCliArgs {
    let args: Vec<String> = std::env::args().collect();

    let verbose = args.iter().any(|arg| arg == "-v" || arg == "--verbose");
    let debug = args.iter().any(|arg| arg == "--debug");
    let trace = args.iter().any(|arg| arg == "--trace");
    let quiet = quiet_from_args(&args);

    // Check if this is an MCP server command
    let is_mcp_server = args.len() >= 3 && args[1] == "agent" && args[2] == "mcp-server";

    let explicit_trace_filter = args
        .iter()
        .position(|arg| arg == "--trace-filter")
        .and_then(|pos| args.get(pos + 1))
        .cloned();

    let trace_filter =
        effective_trace_filter(explicit_trace_filter, std::env::var("RUST_LOG").ok(), quiet);

    EarlyCliArgs {
        verbose,
        debug,
        trace,
        quiet,
        trace_filter,
        is_mcp_server,
    }
}

/// Which filter directive wins between an explicit `--trace-filter`, the
/// `RUST_LOG` environment fallback, and `--quiet`.
///
/// `--trace-filter` is documented as "overrides other flags", so an explicit one
/// still beats `--quiet`. The `RUST_LOG` *fallback* does not: an env var
/// inherited from the shell must not silently defeat a flag typed on this
/// invocation, or `--quiet` would go straight back to inert on exactly the
/// machines (CI, dev shells) that export `RUST_LOG`.
///
/// Pure, so the precedence is testable without mutating process env — which
/// races across test threads.
#[must_use]
pub fn effective_trace_filter(
    explicit: Option<String>,
    rust_log: Option<String>,
    quiet: bool,
) -> Option<String> {
    explicit.or(if quiet { None } else { rust_log })
}

/// Whether `-q` / `--quiet` appears in `args`, read straight from argv.
///
/// Same reason as [`forced_mode_from_args`] and [`color_mode_from_args`]:
/// tracing is initialised before clap parses, so the log level cannot be taken
/// from the parsed `Cli`.
///
/// `argv[0]` is the program name and is never scanned — a binary installed at
/// `~/bin/-q` must not put the whole process into quiet mode.
#[must_use]
pub fn quiet_from_args(args: &[String]) -> bool {
    args.iter()
        .skip(1)
        .any(|arg| arg == "-q" || arg == "--quiet")
}

/// The `EnvFilter` directive the verbosity flags select, or `None` for "use the
/// default (`RUST_LOG`, else `warn`)".
///
/// Pure so it is testable without touching process env or tracing globals, and
/// it lives in the library rather than in `src/bin/pmat.rs` so the tests below
/// run under the `--lib` suite CI actually executes — the same reason
/// [`write_fatal_error`] lives here.
///
/// # Precedence
///
/// A flag that asks for *more* output outranks `--quiet`. Clap already rejects
/// `-q -v` outright (`conflicts_with = "verbose"`); `--quiet --debug` is the
/// user contradicting themselves, and resolving it toward the louder flag keeps
/// a debugging session from being silently gagged.
#[must_use]
pub fn log_level_directive(
    trace: bool,
    debug: bool,
    verbose: bool,
    quiet: bool,
) -> Option<&'static str> {
    match (trace, debug, verbose, quiet) {
        (true, _, _, _) => Some("debug,pmat=trace"),
        (_, true, _, _) => Some("warn,pmat=debug"),
        (_, _, true, _) => Some("warn,pmat=info"),
        // "errors only", exactly as `--help` describes it. Everything below
        // ERROR — including the `WARN churn not measured …` line that
        // `analyze defect-prediction --quiet` used to print verbatim — is
        // dropped.
        (_, _, _, true) => Some("error"),
        _ => None,
    }
}

/// The mode `--mode` forces, read straight from argv.
///
/// # Why this is not taken from the parsed `Cli`
///
/// `--help` advertises `--mode <MODE> [possible values: cli, mcp]`, but nothing
/// read it before dispatch: `detect_execution_mode` looked only at
/// `MCP_VERSION`, `argc == 1` and `isatty`. The flag reached
/// [`crate::cli::run`] *after* clap had already required a subcommand, where it
/// started a **second, legacy MCP server** with a disjoint 21-tool inventory —
/// only 7 names shared with the unified server's 20, taking different arguments,
/// 6 of them self-described unimplemented stubs. So `pmat --mode mcp` alone
/// failed ("requires a subcommand") and `pmat --mode mcp list` silently threw
/// the subcommand away and served a different server than `MCP_VERSION=1 pmat`.
///
/// Deciding before clap runs is what makes `pmat --mode mcp` (no subcommand)
/// usable as a host command at all, so the scan happens on raw argv, the same
/// way [`parse_early_for_tracing`] reads `--debug`/`--trace`.
///
/// Only the exact values clap accepts are recognised; anything else is left for
/// clap to reject with its own message. Last occurrence wins, matching clap.
#[must_use]
pub fn forced_mode_from_args(args: &[String]) -> Option<crate::cli::commands::Mode> {
    use crate::cli::commands::Mode;

    let mut forced = None;
    let mut rest = args.iter().skip(1);
    while let Some(arg) = rest.next() {
        let value = if arg == "--mode" {
            rest.next().map(String::as_str)
        } else {
            arg.strip_prefix("--mode=")
        };
        match value {
            Some("mcp") => forced = Some(Mode::Mcp),
            Some("cli") => forced = Some(Mode::Cli),
            _ => {}
        }
    }
    forced
}

/// The `--color` value, read straight from argv.
///
/// Same reason as [`forced_mode_from_args`]: tracing is initialised before clap
/// parses, and `tracing_subscriber::fmt::layer()` defaults to `ansi = true`
/// unconditionally. So `analyze defect-prediction --color never` on a pipe still
/// wrote `\x1b[2m…\x1b[0m WARN churn not measured …` to stderr — the flag was
/// obeyed by the command's own output and ignored by the log beside it.
///
/// Returns `None` when the flag is absent or carries a value clap would reject;
/// the caller then falls back to the documented `auto` behaviour.
#[must_use]
pub fn color_mode_from_args(args: &[String]) -> Option<crate::cli::commands::ColorMode> {
    use crate::cli::commands::ColorMode;

    let mut chosen = None;
    let mut rest = args.iter().skip(1);
    while let Some(arg) = rest.next() {
        let value = if arg == "--color" {
            rest.next().map(String::as_str)
        } else {
            arg.strip_prefix("--color=")
        };
        match value {
            Some("never") => chosen = Some(ColorMode::Never),
            Some("always") => chosen = Some(ColorMode::Always),
            Some("auto") => chosen = Some(ColorMode::Auto),
            _ => {}
        }
    }
    chosen
}

/// Whether the tracing layer should emit ANSI, given `--color` and the
/// environment. Logs go to **stderr**, so that is the stream whose TTY-ness
/// decides `auto`.
#[must_use]
pub fn tracing_ansi_enabled(args: &[String], stderr_is_tty: bool) -> bool {
    let is_set = |k: &str| std::env::var_os(k).is_some_and(|v| !v.is_empty());
    tracing_ansi_from(
        color_mode_from_args(args),
        is_set("NO_COLOR"),
        is_set("CLICOLOR_FORCE"),
        stderr_is_tty,
    )
}

/// Pure decision behind [`tracing_ansi_enabled`], so it is testable without
/// mutating process environment (which races across test threads).
#[must_use]
pub fn tracing_ansi_from(
    flag: Option<crate::cli::commands::ColorMode>,
    no_color_env: bool,
    clicolor_force_env: bool,
    stderr_is_tty: bool,
) -> bool {
    use crate::cli::commands::ColorMode;
    colors::colors_enabled_from(
        matches!(flag, Some(ColorMode::Never)) || no_color_env,
        matches!(flag, Some(ColorMode::Always)) || clicolor_force_env,
        stderr_is_tty,
    )
}

/// Write the process's final diagnostic for a fatal error to `w`.
///
/// Lives in the library, not in `src/bin/pmat.rs`, so that the unit tests below
/// run under the `--lib` suite CI actually executes.
///
/// # Why this is not `tracing::error!`
///
/// It used to be. But [`EarlyCliArgs::is_mcp_server`] causes the binary to
/// install `EnvFilter::new("off")`, which discards every event including the
/// fatal one. `pmat agent mcp-server` therefore exited 1 with both stdout and
/// stderr completely empty, even though the command had already produced an
/// accurate message ("Agent daemon feature not enabled. Build with --features
/// agent-daemon"). The diagnostic existed; the log filter ate it.
///
/// A process's last words must not depend on log configuration. Writing to
/// stderr is safe even under MCP, where only stdout carries JSON-RPC frames.
pub fn write_fatal_error<W: std::io::Write>(mut w: W, error: &anyhow::Error) {
    // `{:#}` renders the full anyhow context chain on one line.
    let _ = writeln!(w, "Error: {error:#}");
}

include!("cli_runtime.rs");

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod language_detection_tests;

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod analysis_utilities_property_tests;
