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

/// Exit code matching SIGKILL/OOM (128 + 9) when `pmat query` exceeds its RSS cap.
pub(crate) const QUERY_MEMORY_EXIT_CODE: i32 = 137;

/// Polling cadence for the RSS memory cap inside [`QueryDeadlineGuard`].
const RSS_POLL_INTERVAL: Duration = Duration::from_millis(250);

/// Parse `VmRSS:` (in KiB) from Linux `/proc/self/status` contents.
#[cfg(any(target_os = "linux", test))]
pub(crate) fn parse_vm_rss_kib(status_text: &str) -> Option<u64> {
    for line in status_text.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            return rest.split_whitespace().next()?.parse::<u64>().ok();
        }
    }
    None
}

/// Read current process resident set size in bytes (Linux `/proc/self/status`).
#[cfg(target_os = "linux")]
fn read_current_rss_bytes() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    parse_vm_rss_kib(&status).map(|kib| kib.saturating_mul(1024))
}

#[cfg(not(target_os = "linux"))]
fn read_current_rss_bytes() -> Option<u64> {
    None
}

/// Cancellable hard wall-clock and RSS memory watchdog for `pmat query` (FS-2026-PMAT).
///
/// Uses a dedicated OS thread waiting on a [`Condvar`] so synchronous CPU/IO
/// work (tree-sitter indexing, rayon loops, SQLite queries) that cannot be
/// preempted by `tokio::time::timeout` still terminates cleanly at the deadline
/// or when resident memory exceeds `--max-rss-mb`.
pub(crate) struct QueryDeadlineGuard {
    state: Arc<(Mutex<bool>, Condvar)>,
    handle: Option<JoinHandle<()>>,
}

impl QueryDeadlineGuard {
    /// Arm a process-terminating deadline watchdog (`0` disables it).
    #[cfg(test)]
    pub(crate) fn arm(timeout_secs: u64, project_path: PathBuf) -> Option<Self> {
        Self::arm_with_limits(timeout_secs, 0, project_path)
    }

    /// Arm a watchdog enforcing `timeout_secs` (exit 124) and/or `max_rss_mb`
    /// (exit 137 on Linux via `/proc/self/status` `VmRSS`). Passing `0` for a
    /// limit disables that check; on non-Linux targets RSS polling is skipped
    /// completely so no idle polling thread or wakeups occur. Passing `0` for
    /// all active limits spawns no thread and returns `None`.
    pub(crate) fn arm_with_limits(
        timeout_secs: u64,
        max_rss_mb: u64,
        project_path: PathBuf,
    ) -> Option<Self> {
        let timeout = (timeout_secs > 0).then(|| Duration::from_secs(timeout_secs));
        let max_rss_bytes = if cfg!(target_os = "linux") && max_rss_mb > 0 {
            Some(max_rss_mb.saturating_mul(1_048_576))
        } else {
            None
        };
        if timeout.is_none() && max_rss_bytes.is_none() {
            return None;
        }
        let path_for_timeout = project_path.clone();
        let path_for_oom = project_path;
        Some(Self::arm_with_monitors(
            timeout,
            RSS_POLL_INTERVAL,
            max_rss_bytes,
            read_current_rss_bytes,
            move || {
                eprintln!(
                    "error: pmat query exceeded {timeout_secs}s deadline (project_path={}); \
                     pass --timeout <seconds> (or --timeout 0 for unlimited) or run inside a single repository.",
                    path_for_timeout.display()
                );
                std::process::exit(QUERY_TIMEOUT_EXIT_CODE);
            },
            move |rss_bytes| {
                let current_mb = rss_bytes / 1_048_576;
                eprintln!(
                    "error: pmat query exceeded {max_rss_mb} MiB RSS cap (current={current_mb} MiB, project_path={}); \
                     pass --max-rss-mb <MB> (or --max-rss-mb 0 for unlimited) or --max-files <N>.",
                    path_for_oom.display()
                );
                std::process::exit(QUERY_MEMORY_EXIT_CODE);
            },
        ))
    }

    /// Arm a watchdog that invokes `on_expire` if not dropped before `duration`.
    #[cfg(test)]
    pub(crate) fn arm_with_callback<F>(duration: Duration, on_expire: F) -> Self
    where
        F: FnOnce() + Send + 'static,
    {
        Self::arm_with_monitors(Some(duration), duration, None, || None, on_expire, |_| {})
    }

    /// Fully injectable watchdog for deterministic unit testing of both
    /// deadline expiry and RSS cap enforcement.
    ///
    /// Performs an immediate synchronous RSS check before spawning the
    /// background monitor thread so a process already above `max_rss_bytes`
    /// aborts deterministically without racing against short queries.
    pub(crate) fn arm_with_monitors<FRss, FTimeout, FOom>(
        timeout: Option<Duration>,
        poll_interval: Duration,
        max_rss_bytes: Option<u64>,
        mut rss_probe: FRss,
        on_timeout: FTimeout,
        on_oom: FOom,
    ) -> Self
    where
        FRss: FnMut() -> Option<u64> + Send + 'static,
        FTimeout: FnOnce() + Send + 'static,
        FOom: FnOnce(u64) + Send + 'static,
    {
        if let Some(rss) = rss_over_limit(max_rss_bytes, &mut rss_probe) {
            on_oom(rss);
            return Self {
                state: Arc::new((Mutex::new(true), Condvar::new())),
                handle: None,
            };
        }
        let state = Arc::new((Mutex::new(false), Condvar::new()));
        let worker_state = Arc::clone(&state);
        let handle = std::thread::Builder::new()
            .name("pmat-query-deadline".to_string())
            .spawn(move || {
                run_watchdog_loop(
                    &worker_state,
                    timeout,
                    poll_interval,
                    max_rss_bytes,
                    rss_probe,
                    on_timeout,
                    on_oom,
                );
            })
            .ok();
        Self { state, handle }
    }
}

enum WatchdogNext {
    Wait(Duration),
    Timeout,
    Stop,
}

fn rss_over_limit(
    max_rss_bytes: Option<u64>,
    rss_probe: &mut impl FnMut() -> Option<u64>,
) -> Option<u64> {
    let limit = max_rss_bytes?;
    rss_probe().filter(|&rss| rss > limit)
}

fn next_watchdog_step(
    deadline: Option<std::time::Instant>,
    poll_interval: Duration,
    has_rss_cap: bool,
) -> WatchdogNext {
    let Some(dl) = deadline else {
        return if has_rss_cap {
            WatchdogNext::Wait(poll_interval)
        } else {
            WatchdogNext::Stop
        };
    };
    let rem = dl.saturating_duration_since(std::time::Instant::now());
    if rem.is_zero() {
        return WatchdogNext::Timeout;
    }
    let wait = if has_rss_cap {
        rem.min(poll_interval)
    } else {
        rem
    };
    WatchdogNext::Wait(wait)
}

fn run_watchdog_loop<FRss, FTimeout, FOom>(
    state: &(Mutex<bool>, Condvar),
    timeout: Option<Duration>,
    poll_interval: Duration,
    max_rss_bytes: Option<u64>,
    mut rss_probe: FRss,
    on_timeout: FTimeout,
    on_oom: FOom,
) where
    FRss: FnMut() -> Option<u64>,
    FTimeout: FnOnce(),
    FOom: FnOnce(u64),
{
    let (lock, cvar) = state;
    let deadline = timeout.map(|d| std::time::Instant::now() + d);
    let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    while !*guard {
        if let Some(rss) = rss_over_limit(max_rss_bytes, &mut rss_probe) {
            drop(guard);
            on_oom(rss);
            return;
        }
        match next_watchdog_step(deadline, poll_interval, max_rss_bytes.is_some()) {
            WatchdogNext::Wait(wait_for) => {
                let (next_guard, _) = cvar
                    .wait_timeout_while(guard, wait_for, |done| !*done)
                    .unwrap_or_else(|e| e.into_inner());
                guard = next_guard;
            }
            WatchdogNext::Timeout => {
                drop(guard);
                on_timeout();
                return;
            }
            WatchdogNext::Stop => return,
        }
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

/// #2226: extend `files` when `--changed-since <rev>` is given.
pub(crate) fn extend_changed_since(
    files: &mut Vec<String>,
    project_path: &std::path::Path,
    changed_since: Option<&str>,
) -> anyhow::Result<()> {
    if let Some(rev) = changed_since {
        files.extend(resolve_changed_since_files(project_path, rev)?);
        if files.is_empty() {
            eprintln!("No file changed since {rev}.");
            // An empty list means "no filter", an empty path matches no file (GH-2721).
            files.push(String::new());
        }
    }
    Ok(())
}

/// #2226: resolve `--changed-since <rev>` via `git diff --name-only <rev>...HEAD`.
pub(crate) fn resolve_changed_since_files(
    project_path: &std::path::Path,
    rev: &str,
) -> anyhow::Result<Vec<String>> {
    if rev.is_empty() || rev.starts_with('-') {
        anyhow::bail!("--changed-since requires a valid git revision, got {rev:?}");
    }
    let mut cmd = std::process::Command::new("git");
    for var in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
        "GIT_OBJECT_DIRECTORY",
    ] {
        cmd.env_remove(var);
    }
    let range = format!("{rev}...HEAD");
    let out = cmd
        .arg("-C")
        .arg(project_path)
        .args(["diff", "--name-only", &range])
        .output()
        .map_err(|e| anyhow::anyhow!("failed to run git diff for --changed-since {rev}: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        anyhow::bail!("--changed-since {rev} failed: {}", stderr.trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect())
}

/// #2382: the contract modes return before the `--files` filter runs, so the
/// combination is refused by name instead of silently ignoring the filter.
pub(crate) fn refuse_files_with_contract_modes(
    files: &[String],
    contracts: bool,
    contract_gaps: bool,
    asset_contracts: bool,
) -> anyhow::Result<()> {
    if !files.is_empty() && (contracts || contract_gaps || asset_contracts) {
        anyhow::bail!(
            "--files does not apply to --contracts, --contract-gaps or --asset-contracts; drop --files or the contract flag"
        );
    }
    Ok(())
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
            mut files,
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
            rank_fusion,
            raw,
            case_sensitive,
            ignore_case,
            exclude,
            exclude_file,
            files_with_matches,
            count,
            fail_on_empty,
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
            max_files,
            max_rss_mb,
            max_lines_per_result,
            changed_since,
        } = command
        else {
            unreachable!("route_query_command called with non-Query variant");
        };

        let search_mode = crate::cli::handlers::query_handler::rag_fusion::apply_rank_fusion_flag(
            rank_fusion.as_deref(),
            search_mode,
        );
        let _deadline_guard =
            QueryDeadlineGuard::arm_with_limits(timeout, max_rss_mb, project_path.clone());

        // #2572: under --strict-exits, refuse COULD_NOT_TELL (non-git directory,
        // recovered panic) with ExitCode::AnalysisError (5). Checked before the
        // contract modes branch off: they never reach the same check in
        // `handle_query` (#2689).
        crate::utils::verdict_hygiene::enforce_strict_exit(
            crate::utils::verdict_hygiene::strict_exits_enabled(),
            &crate::utils::verdict_hygiene::collect_could_not_tell(&project_path),
        )?;

        extend_changed_since(&mut files, &project_path, changed_since.as_deref())?;
        refuse_files_with_contract_modes(&files, contracts, contract_gaps, asset_contracts)?;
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
            files,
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
            fail_on_empty,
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
            max_files,
            max_lines_per_result,
            // GH-2229: the global `-q/--quiet` is published by `apply_ux_settings`
            // before dispatch; read it back here so it reaches the query handler.
            crate::cli::progress::quiet_mode_enabled(),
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
    fn query_max_files_and_max_rss_cli_defaults_and_overrides() {
        let parse_limits = |args: &[&str]| -> Result<(usize, u64), String> {
            let args: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
            crate::cli::commands::on_big_stack(move || {
                let cmd = Commands::augment_subcommands(clap::Command::new("pmat"));
                let m = cmd.try_get_matches_from(args).map_err(|e| e.to_string())?;
                let sub = m.subcommand_matches("query").ok_or("no query subcommand")?;
                let mf = sub
                    .get_one::<usize>("max_files")
                    .copied()
                    .ok_or_else(|| "missing max_files".to_string())?;
                let rss = sub
                    .get_one::<u64>("max_rss_mb")
                    .copied()
                    .ok_or_else(|| "missing max_rss_mb".to_string())?;
                Ok((mf, rss))
            })
        };

        assert_eq!(
            parse_limits(&["pmat", "query", "foo"]).expect("default limits"),
            (50_000, 4096)
        );
        assert_eq!(
            parse_limits(&[
                "pmat",
                "query",
                "foo",
                "--max-files",
                "123",
                "--max-rss-mb",
                "512"
            ])
            .expect("explicit limits"),
            (123, 512)
        );
        assert_eq!(
            parse_limits(&[
                "pmat",
                "query",
                "foo",
                "--max-files",
                "0",
                "--max-rss-mb",
                "0"
            ])
            .expect("zero disables limits"),
            (0, 0)
        );
    }

    #[test]
    fn parse_vm_rss_kib_parses_linux_proc_status() {
        let sample = "Name:\tpmat\nVmPeak:\t  512000 kB\nVmRSS:\t  131072 kB\nThreads:\t4\n";
        assert_eq!(parse_vm_rss_kib(sample), Some(131_072));
        assert_eq!(parse_vm_rss_kib("Name:\tpmat\nThreads:\t1\n"), None);
        assert_eq!(parse_vm_rss_kib("VmRSS:\tnot-a-number kB\n"), None);
    }

    #[test]
    fn arm_with_limits_zero_zero_disables_watchdog() {
        assert!(QueryDeadlineGuard::arm_with_limits(0, 0, PathBuf::from(".")).is_none());
    }

    #[test]
    fn watchdog_fires_on_oom_when_rss_exceeds_cap_falsifier() {
        // Case 1: Immediate breach at arm time fires synchronously with zero thread race.
        let immediate_oom = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let immediate_oom_cb = Arc::clone(&immediate_oom);
        let immediate_timeout = Arc::new(AtomicBool::new(false));
        let immediate_timeout_cb = Arc::clone(&immediate_timeout);
        {
            let _guard = QueryDeadlineGuard::arm_with_monitors(
                Some(Duration::from_secs(60)),
                Duration::from_millis(10),
                Some(100 * 1_048_576),
                || Some(250 * 1_048_576),
                move || {
                    immediate_timeout_cb.store(true, Ordering::SeqCst);
                },
                move |rss| {
                    immediate_oom_cb.store(rss, Ordering::SeqCst);
                },
            );
            assert_eq!(immediate_oom.load(Ordering::SeqCst), 250 * 1_048_576);
            assert!(!immediate_timeout.load(Ordering::SeqCst));
        }

        // Case 2: Mid-query RSS growth (50 MiB -> 300 MiB) caught by background poll loop.
        let oom_bytes = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let oom_worker = Arc::clone(&oom_bytes);
        let timeout_fired = Arc::new(AtomicBool::new(false));
        let timeout_worker = Arc::clone(&timeout_fired);
        let probe_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let probe_calls_cb = Arc::clone(&probe_calls);
        let start = Instant::now();
        let _guard = QueryDeadlineGuard::arm_with_monitors(
            Some(Duration::from_secs(60)),
            Duration::from_millis(10),
            Some(100 * 1_048_576),
            move || {
                let n = probe_calls_cb.fetch_add(1, Ordering::SeqCst);
                if n == 0 {
                    Some(50 * 1_048_576)
                } else {
                    Some(300 * 1_048_576)
                }
            },
            move || {
                timeout_worker.store(true, Ordering::SeqCst);
            },
            move |rss| {
                oom_worker.store(rss, Ordering::SeqCst);
            },
        );
        while oom_bytes.load(Ordering::SeqCst) == 0 && start.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(oom_bytes.load(Ordering::SeqCst), 300 * 1_048_576);
        assert!(probe_calls.load(Ordering::SeqCst) >= 2);
        assert!(!timeout_fired.load(Ordering::SeqCst));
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

    #[test]
    fn resolve_changed_since_returns_modified_files_and_rejects_bad_rev() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let run = |args: &[&str]| {
            let mut cmd = std::process::Command::new("git");
            for v in [
                "GIT_DIR",
                "GIT_WORK_TREE",
                "GIT_INDEX_FILE",
                "GIT_COMMON_DIR",
            ] {
                cmd.env_remove(v);
            }
            let st = cmd
                .arg("-C")
                .arg(dir.path())
                .args([
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@example.invalid",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(args)
                .status()
                .expect("git");
            assert!(st.success(), "git {args:?} failed");
        };
        run(&["init", "-q"]);
        std::fs::write(dir.path().join("a.rs"), "fn a() {}\n").expect("write a");
        run(&["add", "a.rs"]);
        run(&["commit", "-q", "-m", "c1"]);
        std::fs::write(dir.path().join("b.rs"), "fn b() {}\n").expect("write b");
        run(&["add", "b.rs"]);
        run(&["commit", "-q", "-m", "c2"]);

        let changed = super::resolve_changed_since_files(dir.path(), "HEAD~1").expect("changed");
        assert_eq!(changed, vec!["b.rs".to_string()]);
        assert!(super::resolve_changed_since_files(dir.path(), "nonexistent_rev_xyz").is_err());

        // GH-2721: no changed file gave an empty list, which is "no filter" for everything after it.
        let mut files = Vec::new();
        super::extend_changed_since(&mut files, dir.path(), Some("HEAD")).expect("no change");
        assert_eq!(files, [""]);
    }
}
