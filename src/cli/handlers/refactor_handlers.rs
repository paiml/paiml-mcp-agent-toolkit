#![cfg_attr(coverage_nightly, coverage(off))]

use crate::cli::{ExplainLevel, RefactorCommands, RefactorMode, RefactorOutputFormat};
use crate::models::refactor::{RefactorConfig, Summary};
use crate::services::cache::unified_manager::UnifiedCacheManager;
use crate::services::refactor_engine::{EngineMode, UnifiedEngine};
use crate::services::unified_ast_engine::UnifiedAstEngine;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// Parameters for the refactor serve command
pub struct RefactorServeParams {
    pub mode: RefactorMode,
    pub config: Option<PathBuf>,
    pub project: PathBuf,
    pub parallel: usize,
    pub memory_limit: usize,
    pub batch_size: usize,
    pub priority: Option<String>,
    pub checkpoint_dir: Option<PathBuf>,
    pub resume: bool,
    pub auto_commit: Option<String>,
    pub max_runtime: Option<u64>,
}

/// These commands printed rates, passes and "Refactors applied: 1" that nothing had computed,
/// and `serve --auto-commit` committed every change in the folder.
pub(crate) fn refactor_not_implemented(command: &str) -> anyhow::Error {
    crate::cli_exit::with_code(
        crate::cli_exit::ExitCode::MisuseError,
        anyhow::anyhow!(
            "`pmat refactor {command}` is not implemented: nothing was read or changed.\n\
             `pmat analyze complexity` names the functions to simplify,\n\
             `pmat analyze satd` finds TODO and FIXME comments, and\n\
             `pmat verify` checks the project after a change."
        ),
    )
}

/// The options of `refactor auto` that are given, and that the check of a Markdown file has no
/// use for. It reads one file and writes none, so `--single-file-mode` and `--dry-run` hold.
fn without_effect_on_markdown(command: &RefactorCommands) -> Vec<&'static str> {
    let RefactorCommands::Auto {
        project_path,
        max_iterations,
        quality_profile,
        skip_compilation,
        skip_tests,
        checkpoint,
        verbose,
        exclude,
        include,
        ignore_file,
        ..
    } = command
    else {
        return Vec::new();
    };
    let given = [
        ("--project-path", project_path != Path::new(".")),
        ("--max-iterations", *max_iterations != 100),
        ("--quality-profile", *quality_profile != Default::default()),
        ("--skip-compilation", *skip_compilation),
        ("--skip-tests", *skip_tests),
        ("--checkpoint", checkpoint.is_some()),
        ("--verbose", *verbose),
        ("--exclude", !exclude.is_empty()),
        ("--include", !include.is_empty()),
        ("--ignore-file", ignore_file.is_some()),
    ];
    let given = given.into_iter().filter(|(_, given)| *given);
    given.map(|(option, _)| option).collect()
}

#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub async fn route_refactor_command(refactor_cmd: RefactorCommands) -> anyhow::Result<()> {
    let ignored = without_effect_on_markdown(&refactor_cmd);
    match refactor_cmd {
        RefactorCommands::Serve { .. } => Err(refactor_not_implemented("serve")),
        RefactorCommands::Interactive { .. } => Err(refactor_not_implemented("interactive")),
        RefactorCommands::Status { .. } => Err(refactor_not_implemented("status")),
        RefactorCommands::Resume { .. } => Err(refactor_not_implemented("resume")),
        RefactorCommands::Auto {
            project_path,
            single_file_mode,
            file,
            max_iterations,
            quality_profile: _,
            format,
            dry_run,
            skip_compilation: _,
            skip_tests: _,
            checkpoint,
            verbose: _,
            exclude,
            include,
            ignore_file,
            test,
            test_name,
            github_issue,
            bug_report_path,
        } => {
            let config = super::refactor_auto_handlers::RefactorAutoConfig {
                project_path,
                single_file_mode,
                file,
                format,
                max_iterations,
                cache_dir: checkpoint,
                dry_run,
                ci_mode: false, // use false for interactive mode
                exclude_patterns: exclude,
                include_patterns: include,
                ignore_file,
                test_file: test,
                test_name,
                github_issue_url: github_issue,
                bug_report_path,
            };
            super::refactor_auto_handlers::refuse_ignored_options(&config, &ignored)?;
            super::refactor_auto_handlers::handle_refactor_auto(config).await
        }
        RefactorCommands::Docs {
            project_path,
            include_docs,
            include_root,
            additional_dirs,
            format,
            dry_run,
            temp_patterns,
            status_patterns,
            artifact_patterns,
            custom_patterns,
            min_age_days,
            max_size_mb,
            recursive,
            preserve_patterns,
            output,
            auto_remove,
            backup,
            backup_dir,
            perf,
        } => {
            super::refactor_docs_handlers::handle_refactor_docs(
                project_path,
                include_docs,
                include_root,
                additional_dirs,
                format,
                dry_run,
                temp_patterns,
                status_patterns,
                artifact_patterns,
                custom_patterns,
                min_age_days,
                max_size_mb,
                recursive,
                preserve_patterns,
                output,
                auto_remove,
                backup,
                backup_dir,
                perf,
            )
            .await
        }
    }
}

/// Refuses, like `pmat refactor serve`.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub async fn handle_refactor_serve(_params: RefactorServeParams) -> anyhow::Result<()> {
    Err(refactor_not_implemented("serve"))
}

/// Refuses, like `pmat refactor interactive`.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn handle_refactor_interactive(
    _project_path: PathBuf,
    _explain: ExplainLevel,
    _checkpoint: PathBuf,
    _target_complexity: u16,
    _steps: Option<u32>,
    _config: Option<PathBuf>,
) -> anyhow::Result<()> {
    Err(refactor_not_implemented("interactive"))
}

/// Refuses, like `pmat refactor status`.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn handle_refactor_status(
    _checkpoint: PathBuf,
    _format: RefactorOutputFormat,
) -> anyhow::Result<()> {
    Err(refactor_not_implemented("status"))
}

/// Refuses, like `pmat refactor resume`.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn handle_refactor_resume(
    _checkpoint: PathBuf,
    _steps: u32,
    _explain: Option<ExplainLevel>,
) -> anyhow::Result<()> {
    Err(refactor_not_implemented("resume"))
}

// The four files below hold the old implementation. Nothing calls it.
// Serve command handler and helpers (run_refactor_serve, ExtractedRefactorParams, etc.)
include!("refactor_handlers_serve.rs");

// Interactive and resume command handlers (run_refactor_interactive, run_refactor_resume)
include!("refactor_handlers_interactive.rs");

// Status command handler and output formatters (run_refactor_status, format_as_json, etc.)
include!("refactor_handlers_status.rs");

// Configuration loading, target discovery, auto-commit, and type conversions
include!("refactor_handlers_config.rs");

#[cfg(test)]
#[path = "refactor_refusal_tests.rs"]
mod refusal_tests;

// Tests extracted to refactor_handlers_tests.rs for file health compliance (CB-040)
// TEMPORARILY DISABLED: File splitting broke syntax
#[cfg(all(test, pmat_broken_tests))]
#[path = "refactor_handlers_tests.rs"]
mod tests;
