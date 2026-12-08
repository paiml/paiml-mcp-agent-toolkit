//! `Commands::Query` routing — extracted from `command_routing.rs` for CB-040 file health.
//!
//! Owns the full 50-field `Query` dispatch: contract delegations, gaps, asset
//! contracts, and the mainline `handle_query` call.
#![cfg_attr(coverage_nightly, coverage(off))]

use super::CommandDispatcher;
use crate::cli::commands::Commands;
use crate::cli::handlers;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

/// Exit code matching GNU `timeout(1)` when `pmat query` exceeds its deadline.
pub(crate) const QUERY_TIMEOUT_EXIT_CODE: i32 = 124;

/// Cancellable hard wall-clock watchdog for `pmat query` (FS-2026-PMAT).
///
/// Uses a dedicated OS thread waiting on a [`Condvar`] so synchronous CPU/IO
/// work (tree-sitter indexing, rayon loops, SQLite queries) that cannot be
/// preempted by `tokio::time::timeout` still terminates cleanly at the deadline.
pub(crate) struct QueryDeadlineGuard {
    state: Arc<(Mutex<bool>, Condvar)>,
    handle: Option<JoinHandle<()>>,
}

impl QueryDeadlineGuard {
    /// Arm a process-terminating watchdog for `timeout_secs` (0 disables it).
    pub(crate) fn arm(timeout_secs: u64, project_path: PathBuf) -> Option<Self> {
        if timeout_secs == 0 {
            return None;
        }
        let duration = Duration::from_secs(timeout_secs);
        Some(Self::arm_with_callback(duration, move || {
            eprintln!(
                "error: pmat query exceeded {timeout_secs}s deadline (project_path={}); \
                 pass --timeout <seconds> (or --timeout 0 for unlimited) or run inside a single repository.",
                project_path.display()
            );
            std::process::exit(QUERY_TIMEOUT_EXIT_CODE);
        }))
    }

    /// Arm a watchdog that invokes `on_expire` if not dropped before `duration`.
    pub(crate) fn arm_with_callback<F>(duration: Duration, on_expire: F) -> Self
    where
        F: FnOnce() + Send + 'static,
    {
        let state = Arc::new((Mutex::new(false), Condvar::new()));
        let worker_state = Arc::clone(&state);
        let handle = std::thread::Builder::new()
            .name("pmat-query-deadline".to_string())
            .spawn(move || {
                let (lock, cvar) = &*worker_state;
                let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                let (done, _) = cvar
                    .wait_timeout_while(guard, duration, |done| !*done)
                    .unwrap_or_else(|e| e.into_inner());
                if !*done {
                    on_expire();
                }
            })
            .ok();
        Self { state, handle }
    }
}

impl Drop for QueryDeadlineGuard {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.state;
        let mut done = lock.lock().unwrap_or_else(|e| e.into_inner());
        *done = true;
        cvar.notify_all();
        drop(done);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl CommandDispatcher {
    /// Route `Commands::Query` to the appropriate query handler.
    pub(super) async fn route_query_command(command: Commands) -> anyhow::Result<()> {
        let Commands::Query {
            query,
            limit,
            min_grade,
            max_complexity,
            language,
            path,
            project_path,
            format,
            include_source,
            rebuild_index,
            exclude_tests,
            rank_by,
            min_pagerank,
            include_project,
            churn,
            duplicates,
            entropy,
            faults,
            coverage,
            uncovered_only,
            coverage_diff,
            coverage_file,
            coverage_gaps,
            include_excluded,
            definition_type,
            summary,
            git_history,
            regex,
            literal,
            search_mode,
            raw,
            case_sensitive,
            ignore_case,
            exclude,
            exclude_file,
            files_with_matches,
            count,
            after_context,
            before_context,
            context_lines,
            ptx_flow,
            ptx_diagnostics,
            suggest_rename,
            apply,
            no_docs,
            docs_only,
            extract_candidates,
            max_module_lines,
            contracts,
            contract_gaps,
            min_level,
            max_level,
            contract_score,
            asset_contracts,
            timeout,
        } = command
        else {
            unreachable!("route_query_command called with non-Query variant");
        };

        let _deadline_guard = QueryDeadlineGuard::arm(timeout, project_path.clone());

        // Delegate to pv query for contract searches
        if contracts {
            return crate::cli::command_dispatcher::contract_query_handlers::handle_pv_query_delegation(&query, limit, &format);
        }
        // Contract gaps: show functions without bindings
        if contract_gaps {
            return crate::cli::command_dispatcher::contract_query_handlers::handle_contract_gaps(
                &project_path,
                limit,
                &format,
            );
        }
        // Asset contracts: validate non-code assets
        if asset_contracts {
            return crate::cli::command_dispatcher::contract_query_handlers::handle_asset_contracts(
                &project_path,
                &format,
            );
        }
        // min-level/max-level/contract-score require ContractIndex integration
        // into the query pipeline — not yet implemented. Error explicitly.
        if min_level.is_some() || max_level.is_some() || contract_score {
            eprintln!("error: --min-level, --max-level, --contract-score not yet implemented.");
            eprintln!("  Use --contract-gaps to find functions without bindings.");
            eprintln!("  Use --asset-contracts to check non-code asset compliance.");
            eprintln!("  Track at: docs/specifications/components/commit-level-contract-enforcement.md R-6");
            std::process::exit(2);
        }
        // Default is to show code; --summary disables it
        let show_code = !summary;
        let effective_docs = !no_docs;
        handlers::handle_query(
            query,
            limit,
            min_grade,
            max_complexity,
            language,
            path,
            project_path,
            format,
            include_source,
            rebuild_index,
            exclude_tests,
            rank_by,
            min_pagerank,
            include_project,
            churn,
            duplicates,
            entropy,
            faults,
            coverage,
            uncovered_only,
            coverage_diff,
            coverage_file,
            coverage_gaps,
            include_excluded,
            definition_type,
            show_code,
            git_history,
            regex,
            literal,
            search_mode,
            raw,
            case_sensitive,
            ignore_case,
            exclude,
            exclude_file,
            files_with_matches,
            count,
            after_context,
            before_context,
            context_lines,
            ptx_flow,
            ptx_diagnostics,
            suggest_rename,
            apply,
            effective_docs,
            docs_only,
            extract_candidates,
            max_module_lines,
        )
        .await
    }
}

#[cfg(test)]
mod query_deadline_tests {
    use super::*;
    use clap::Subcommand;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Instant;

    #[test]
    fn query_timeout_cli_default_and_overrides() {
        let parse_timeout = |args: &[&str]| -> Result<u64, String> {
            let args: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
            crate::cli::commands::on_big_stack(move || {
                let cmd = Commands::augment_subcommands(clap::Command::new("pmat"));
                let m = cmd.try_get_matches_from(args).map_err(|e| e.to_string())?;
                let sub = m.subcommand_matches("query").ok_or("no query subcommand")?;
                sub.get_one::<u64>("timeout")
                    .copied()
                    .ok_or_else(|| "missing timeout".to_string())
            })
        };

        assert_eq!(parse_timeout(&["pmat", "query", "foo"]).unwrap(), 60);
        assert_eq!(
            parse_timeout(&["pmat", "query", "foo", "--timeout", "15"]).unwrap(),
            15
        );
        assert_eq!(
            parse_timeout(&["pmat", "query", "foo", "--timeout", "0"]).unwrap(),
            0
        );
        assert!(parse_timeout(&["pmat", "query", "foo", "--timeout", "bogus"]).is_err());
    }

    #[test]
    fn arm_zero_disables_deadline() {
        assert!(QueryDeadlineGuard::arm(0, PathBuf::from(".")).is_none());
    }

    #[test]
    fn watchdog_cancels_cleanly_before_deadline() {
        let fired = Arc::new(AtomicBool::new(false));
        let fired_worker = Arc::clone(&fired);
        let start = Instant::now();
        {
            let _guard =
                QueryDeadlineGuard::arm_with_callback(Duration::from_secs(60), move || {
                    fired_worker.store(true, Ordering::SeqCst);
                });
        }
        assert!(
            start.elapsed() < Duration::from_secs(1),
            "dropping guard must cancel immediately without waiting for timeout"
        );
        assert!(!fired.load(Ordering::SeqCst));
    }

    #[test]
    fn watchdog_fires_when_deadline_exceeded_falsifier() {
        let fired = Arc::new(AtomicBool::new(false));
        let fired_worker = Arc::clone(&fired);
        let start = Instant::now();
        let _guard = QueryDeadlineGuard::arm_with_callback(Duration::from_millis(40), move || {
            fired_worker.store(true, Ordering::SeqCst);
        });
        while !fired.load(Ordering::SeqCst) && start.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            fired.load(Ordering::SeqCst),
            "watchdog must fire when query exceeds deadline"
        );
        assert!(
            start.elapsed() < Duration::from_secs(1),
            "watchdog must fire promptly after deadline"
        );
    }
}
