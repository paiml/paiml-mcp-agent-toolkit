//! Command dispatch and handler functions for hooks subcommands

#![cfg_attr(coverage_nightly, coverage(off))]

use super::hooks_command::HooksCommand;
use super::tdg_hooks::install_tdg_hooks_wrapper;
use super::types::{HookInstallResult, HookRunResult, HookStatus, HookVerificationResult};
use crate::cli::colors as c;
use crate::cli::commands::HooksCommands;
use crate::tdg::hooks_cache::{CacheResult, HooksCacheManager};
use anyhow::Result;
use std::ffi::OsString;
use std::path::Path;

/// Handle hooks subcommand
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub async fn handle_hooks_command(cmd: &HooksCommands) -> Result<()> {
    run_hooks_command(&HooksCommand::for_current_repo()?, cmd).await
}

/// [`handle_hooks_command`] on the hooks directory of `hooks_cmd`. Tests pass their own:
/// the current directory's hooks are the developer's.
pub(super) async fn run_hooks_command(hooks_cmd: &HooksCommand, cmd: &HooksCommands) -> Result<()> {
    match cmd {
        HooksCommands::Init {
            interactive,
            force,
            backup,
            tdg_enforcement,
            strict,
        } => {
            handle_install(
                hooks_cmd,
                *force,
                *backup,
                *interactive,
                *tdg_enforcement,
                *strict,
            )
            .await
        }
        HooksCommands::Install {
            interactive,
            force,
            backup,
            tdg_enforcement,
            strict,
            stack,
            update,
        } => {
            if *stack {
                // AD-03: the stack installer writes its own lightweight pre-commit hook and
                // no commit-msg hook, so --strict would change nothing there. A flag that
                // changes nothing must refuse, not pass (PMAT-659 tracks stack-wide strict).
                if *strict {
                    anyhow::bail!(
                        "--strict is not supported together with --stack: the stack installer \
                         writes a lightweight pre-commit hook and no commit-msg hook, so strict \
                         mode would silently change nothing. Run `pmat hooks install --strict` \
                         in each repository (PMAT-659)."
                    );
                }
                return crate::cli::handlers::hooks_stack_handler::handle_hooks_install_stack(
                    *update,
                )
                .await;
            }
            handle_install(
                hooks_cmd,
                *force,
                *backup,
                *interactive,
                *tdg_enforcement,
                *strict,
            )
            .await
        }
        HooksCommands::Uninstall { restore_backup } => {
            handle_uninstall(hooks_cmd, *restore_backup).await
        }
        HooksCommands::Status { stack, format } => {
            if *stack {
                return crate::cli::handlers::hooks_stack_handler::handle_hooks_status_stack(
                    format,
                )
                .await;
            }
            handle_status(hooks_cmd).await
        }
        HooksCommands::Verify { fix } => handle_verify(hooks_cmd, *fix).await,
        HooksCommands::Refresh => handle_refresh(hooks_cmd).await,
        HooksCommands::Run {
            all_files,
            verbose,
            cache,
        } => handle_run(hooks_cmd, *all_files, *verbose, *cache).await,
        HooksCommands::Cache { action } => super::cache_handlers::handle_cache(action).await,
    }
}

/// Handle hooks install command
async fn handle_install(
    hooks_cmd: &HooksCommand,
    force: bool,
    backup: bool,
    interactive: bool,
    tdg_enforcement: bool,
    strict: bool,
) -> Result<()> {
    // Handle TDG enforcement installation (Sprint 66 Phase 3)
    if tdg_enforcement {
        println!(
            "{}",
            c::label("Installing PMAT hooks with TDG enforcement...")
        );
        return install_tdg_hooks_wrapper(force).await;
    }

    println!("{}", c::label("Installing pre-commit hooks..."));
    if interactive {
        println!("  {}", c::dim("Interactive mode enabled"));
    }
    if force {
        println!("  {}", c::dim("Force installation enabled"));
    }

    // `--strict` or `[hooks] strict = true` — either turns the warnings into refusals.
    let strict = strict
        || crate::services::configuration_service::configuration()
            .get_config()
            .map(|c| c.hooks.strict)
            .unwrap_or(false);
    if strict {
        println!(
            "  {}",
            c::dim("Strict mode: SATD over the threshold and unticketed commits are refused")
        );
    }
    let result = hooks_cmd
        .install(force, backup, interactive, strict)
        .await?;
    print_install_result(&result)
}

/// Print which hooks were installed, then what happened to the user's own. A refusal is an error.
pub(crate) fn print_install_result(result: &HookInstallResult) -> Result<()> {
    if !result.success {
        println!("{}", c::fail(&result.message));
        anyhow::bail!(result.message.clone());
    }
    let mut lines = result.message.lines();
    println!("{}", c::pass(lines.next().unwrap_or_default()));
    for note in lines {
        println!("  {}", c::warn(note));
    }
    Ok(())
}

/// Handle hooks uninstall command
async fn handle_uninstall(hooks_cmd: &HooksCommand, restore_backup: bool) -> Result<()> {
    println!("{}", c::label("Uninstalling pre-commit hooks..."));
    if restore_backup {
        println!("  {}", c::dim("Restoring backup enabled"));
    }

    let result = hooks_cmd.uninstall(restore_backup).await?;

    if result.backup_restored {
        println!("  {}", c::pass("Backup restored"));
    } else if restore_backup {
        println!("  {}", c::skip("No backup of a hook of yours was found"));
    }
    if result.success {
        println!("{}", c::pass(&result.message));
    } else {
        println!("{}", c::fail(&result.message));
        return Err(anyhow::anyhow!(result.message));
    }

    Ok(())
}

/// Handle hooks status command
async fn handle_status(hooks_cmd: &HooksCommand) -> Result<()> {
    let status = hooks_cmd.status().await?;

    println!("{}", c::header("Pre-commit Hook Status:"));
    println!(
        "  {}: {}",
        c::dim("Installed"),
        if status.installed {
            c::pass("Yes")
        } else {
            c::fail("No")
        }
    );

    if status.installed {
        print_installed_status(&status);
    }

    Ok(())
}

/// Print detailed status for installed hook
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub(crate) fn print_installed_status(status: &HookStatus) {
    println!(
        "  {}: {}",
        c::dim("PMAT-managed"),
        if status.is_pmat_managed {
            c::pass("Yes")
        } else {
            c::fail("No")
        }
    );
    println!(
        "  {}: {}",
        c::dim("Config up-to-date"),
        if status.config_up_to_date {
            c::pass("Yes")
        } else {
            c::warn("No")
        }
    );

    if let Some(last_updated) = &status.last_updated {
        println!("  {}: {last_updated}", c::dim("Last updated"));
    }

    if let Some(preview) = &status.hook_content_preview {
        println!("\n  {}:", c::dim("Hook preview"));
        for line in preview.lines() {
            println!("    {}", c::dim(line));
        }
    }
}

/// Handle hooks verify command
async fn handle_verify(hooks_cmd: &HooksCommand, fix: bool) -> Result<()> {
    println!("{}", c::label("Verifying pre-commit hooks..."));

    if fix {
        println!("  {}", c::dim("Auto-fix enabled"));
    }

    let result = hooks_cmd.verify(fix).await?;

    print_verification_issues(&result);
    print_verification_fixes(&result);

    if result.is_valid {
        println!("{}", c::pass("Pre-commit hooks verified successfully"));
    } else {
        println!("{}", c::fail("Pre-commit hooks verification failed"));
        if !fix {
            println!(
                "   {}",
                c::dim("Run with --fix to attempt automatic repairs")
            );
        }
        return Err(anyhow::anyhow!("Hook verification failed"));
    }

    Ok(())
}

/// Print verification issues
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub(crate) fn print_verification_issues(result: &HookVerificationResult) {
    if !result.issues.is_empty() {
        println!("  {}:", c::subheader("Issues found"));
        for issue in &result.issues {
            println!("    {}", c::warn(issue));
        }
    }
}

/// Print verification fixes applied
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub(crate) fn print_verification_fixes(result: &HookVerificationResult) {
    if !result.fixes_applied.is_empty() {
        println!("  {}:", c::subheader("Fixes applied"));
        for fix_msg in &result.fixes_applied {
            println!("    {}", c::pass(fix_msg));
        }
    }
}

/// Handle hooks refresh command
async fn handle_refresh(hooks_cmd: &HooksCommand) -> Result<()> {
    println!(
        "{}",
        c::label("Refreshing pre-commit hooks from configuration...")
    );

    let result = hooks_cmd.refresh().await?;

    if result.success {
        if result.config_changes_detected {
            println!("  {}", c::pass("Configuration changes detected"));
        }
        if result.hook_updated {
            println!("  {}", c::pass("Hook updated with new configuration"));
        }
        println!("{}", c::pass(&result.message));
    } else {
        println!("{}", c::fail(&result.message));
        return Err(anyhow::anyhow!(result.message));
    }

    Ok(())
}

/// Handle hooks run command with O(1) cache check
async fn handle_run(
    hooks_cmd: &HooksCommand,
    all_files: bool,
    verbose: bool,
    use_cache: bool,
) -> Result<()> {
    let start_time = std::time::Instant::now();

    let project_root = super::hooks_command::working_tree_root(&std::env::current_dir()?);
    let cache_manager = use_cache.then(|| run_cache(&project_root, all_files));

    // O(1) cache check if enabled
    if let Some(cache_manager) = &cache_manager {
        // Initialize cache if it doesn't exist
        if !project_root.join(".pmat/hooks-cache").exists() {
            let _ = cache_manager.init();
        }
        if let Some(outcome) = consult_hooks_cache(cache_manager, verbose, start_time) {
            return outcome;
        }
    }

    // Run full hooks
    let before = cache_manager
        .as_ref()
        .and_then(HooksCacheManager::content_key);
    let result = hooks_cmd.run(all_files, verbose).await?;
    let elapsed = start_time.elapsed();
    print_run_results(&result, elapsed, verbose);
    let verdict = run_verdict(&result);

    // Update cache if enabled
    if let Some(cache_manager) = &cache_manager {
        update_hooks_cache(cache_manager, before, verdict, elapsed, verbose);
    }

    println!();
    match verdict {
        CacheResult::Pass => println!("{}", c::pass("All pre-commit checks passed")),
        CacheResult::Warn => println!("{}", c::warn(OPEN_FINDINGS)),
        CacheResult::Fail => {
            println!("{}", c::fail("Pre-commit checks failed"));
            anyhow::bail!("Pre-commit checks failed");
        }
    }
    Ok(())
}

/// The cache for the hook that runs in `project`, for the staged files or for all files.
pub(super) fn run_cache(project: &Path, all_files: bool) -> HooksCacheManager {
    cache_with(project, all_files, &pmat_settings(std::env::vars_os()))
}

pub(super) fn cache_with(project: &Path, all_files: bool, settings: &str) -> HooksCacheManager {
    let hook = super::hooks_command::resolve_hooks_dir(project).join("pre-commit");
    HooksCacheManager::new(project).for_run(&hook, all_files, settings)
}

/// The `PMAT_…` variables. The hook reads some of them, and the pmat that it starts reads others.
pub(super) fn pmat_settings(vars: impl Iterator<Item = (OsString, OsString)>) -> String {
    let mut settings: Vec<String> = vars
        .map(|(name, value)| format!("{name:?}={value:?}"))
        .filter(|setting| setting.starts_with("\"PMAT_"))
        .collect();
    settings.sort();
    settings.join("\n")
}

const OPEN_FINDINGS: &str = "The hook refuses nothing, but a check found something or did not run";

/// What the hooks of `hooks install` and of `--tdg-enforcement` say when they only warn,
/// and when the settings switch the checks off.
const HOOK_WARNS: [&str; 3] = [
    "Not refused, but",
    "Commit allowed, but",
    "TDG enforcement disabled",
];

/// A hook that only warns exits with 0. That is not "All pre-commit checks passed".
pub(super) fn run_verdict(result: &HookRunResult) -> CacheResult {
    let warned = HOOK_WARNS.iter().any(|end| result.output.contains(end));
    let open = result.checks_failed > 0 || warned;
    match (result.success, open) {
        (false, _) => CacheResult::Fail,
        (true, true) => CacheResult::Warn,
        (true, false) => CacheResult::Pass,
    }
}

/// A cache HIT decides the run (`Some(outcome)`); a miss, a partial hit or a cache
/// error fall through to the full run (`None`).
fn consult_hooks_cache(
    cache_manager: &HooksCacheManager,
    verbose: bool,
    start_time: std::time::Instant,
) -> Option<Result<()>> {
    use crate::tdg::hooks_cache::CacheCheckResult;
    match cache_manager.check() {
        Ok(CacheCheckResult::Hit { result, cached_at }) => {
            let elapsed = start_time.elapsed();
            if verbose {
                println!("{} O(1) Cache HIT - Skipping full analysis", c::pass(""));
                println!("   {}: {:?}", c::dim("Cached result"), result);
                println!(
                    "   {}: {}",
                    c::dim("Cached at"),
                    cached_at.format("%Y-%m-%d %H:%M:%S UTC")
                );
                println!(
                    "   {}: {:.2}ms",
                    c::dim("Check time"),
                    elapsed.as_secs_f64() * 1000.0
                );
            }
            // Record the cache hit
            let _ = cache_manager.record_run(true, elapsed.as_millis() as u64);
            Some(cached_outcome(result))
        }
        Ok(CacheCheckResult::Miss { reason }) => {
            if verbose {
                println!("{} Cache MISS: {}", c::dim(""), reason);
                println!("   {}", c::dim("Running full analysis..."));
            }
            None
        }
        Ok(CacheCheckResult::Partial { .. }) => {
            if verbose {
                println!(
                    "{}",
                    c::warn("Partial cache hit - running remaining gates...")
                );
            }
            None
        }
        Err(e) => {
            if verbose {
                println!("{}", c::warn(&format!("Cache check failed: {}", e)));
                println!("   {}", c::dim("Running full analysis..."));
            }
            None
        }
    }
}

fn cached_outcome(result: CacheResult) -> Result<()> {
    match result {
        CacheResult::Pass => {
            println!(
                "{} {}",
                c::pass("All quality gates passed"),
                c::dim("(cached)")
            );
            Ok(())
        }
        CacheResult::Fail => {
            println!("{} {}", c::fail("Quality gates failed"), c::dim("(cached)"));
            Err(anyhow::anyhow!("Pre-commit checks failed (cached)"))
        }
        CacheResult::Warn => {
            println!("{} {}", c::warn(OPEN_FINDINGS), c::dim("(cached)"));
            Ok(())
        }
    }
}

fn print_run_results(
    result: &super::types::HookRunResult,
    elapsed: std::time::Duration,
    verbose: bool,
) {
    if !verbose {
        // Non-verbose: just print output
        println!("{}", result.output);
        return;
    }
    println!();
    println!("{}", c::subheader("Results:"));
    println!(
        "  {}: {}",
        c::dim("Checks passed"),
        c::number(&result.checks_passed.to_string())
    );
    println!(
        "  {}: {}",
        c::dim("Checks failed"),
        if result.checks_failed > 0 {
            format!("{}{}{}", c::RED, result.checks_failed, c::RESET)
        } else {
            result.checks_failed.to_string()
        }
    );
    println!(
        "  {}: {:.2}ms",
        c::dim("Duration"),
        elapsed.as_secs_f64() * 1000.0
    );
    println!();
    println!("{}:", c::dim("Output"));
    println!("{}", result.output);
}

/// Keep the result, unless something changed since `before`, when the checks began.
pub(super) fn update_hooks_cache(
    cache_manager: &HooksCacheManager,
    before: Option<String>,
    verdict: CacheResult,
    elapsed: std::time::Duration,
    verbose: bool,
) {
    if cache_manager.content_key() != before {
        if verbose {
            println!(
                "{}",
                c::dim("Not cached: a file changed during the checks, or cannot be compared")
            );
        }
    } else if let Err(e) = cache_manager.update(verdict, std::collections::HashMap::new()) {
        if verbose {
            println!("{}", c::warn(&format!("Failed to update cache: {}", e)));
        }
    }
    // Record the cache miss run
    let _ = cache_manager.record_run(false, elapsed.as_millis() as u64);
}
