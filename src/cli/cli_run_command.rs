// Core CLI execution: run(), apply_ux_settings(), and parse_with_suggestions().
// These functions handle CLI argument parsing and command dispatch.

#[cfg_attr(coverage_nightly, coverage(off))]
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub async fn run(server: Arc<StatelessTemplateServer>) -> anyhow::Result<()> {
    let cli = match parse_with_suggestions() {
        Ok(cli) => cli,
        Err(suggestion_msg) => {
            eprintln!("{suggestion_msg}");
            std::process::exit(2); // Exit with "misuse" code for command errors
        }
    };

    debug!("CLI arguments parsed");

    // Apply UX settings (TICKET-PMAT-6006)
    apply_ux_settings(&cli);

    // Handle forced mode.
    //
    // The binary decides this before clap runs (`cli::forced_mode_from_args`),
    // so this branch is only reached by other embedders of `cli::run`. It used
    // to call `crate::run_mcp_server`, a *second* MCP server whose 21-tool
    // inventory shares only 7 names with the unified server's 20 — and those 7
    // take different arguments (`project_path` string vs `paths` array), with 7
    // of the 21 describing themselves as "(unimplemented stub — KAIZEN-0200)"
    // (that server has since been deleted, #696). `--mode mcp` must not reach a
    // different server than
    // `MCP_VERSION=1 pmat` does — #697: this branch built its own
    // `UnifiedServer` while the binary built another, so "the same server" was
    // an unenforced coincidence. Both now call the one entry point.
    if let Some(commands::Mode::Mcp) = cli.mode {
        info!("Forced MCP mode detected");
        return crate::mcp_pmcp::run_stdio_server().await;
    }

    // Restore default POSIX SIGPIPE only for short-lived CLI subcommands,
    // never for MCP server mode or long-running server commands (`serve`, `mcp`, `agent`).
    #[cfg(unix)]
    if should_reset_sigpipe(false, &cli) {
        reset_sigpipe_default();
    }

    // Use command dispatcher for improved modularity
    let result = CommandDispatcher::execute_command(cli.command, server).await;

    // `maintain bug-report` reads a captured-error store that nothing in the
    // product ever wrote — `capture_command_error*` had no caller outside its
    // own unit tests — so it always answered "No captured error found. Run a
    // pmat command that fails first" even immediately after one did. The
    // failing command is what has to write it.
    if let Err(e) = &result {
        crate::cli::handlers::bug_report_handler::capture_cli_failure(
            &std::env::args().collect::<Vec<_>>(),
            e,
        );
    }

    result
}

/// Apply UX settings from CLI flags (TICKET-PMAT-6006)
///
/// CC=3: Quiet mode + color mode checks
fn apply_ux_settings(cli: &commands::Cli) {
    // Publish quiet mode on the one channel handlers can see. The env var name
    // and both its writer and its reader live in `cli::progress`, so there is
    // one rule with one implementation; see `progress::quiet_mode_enabled`.
    //
    // Note this only reaches code that *asks*. The log level `--help` promises
    // ("errors only") is applied earlier, in `src/bin/pmat.rs` via
    // `cli::log_level_directive`, because tracing is initialised before clap
    // parses.
    crate::cli::progress::set_quiet_mode(cli.quiet);

    // Handle color mode
    match cli.color {
        commands::ColorMode::Never => {
            std::env::set_var("NO_COLOR", "1");
        }
        commands::ColorMode::Always => {
            std::env::set_var("CLICOLOR_FORCE", "1");
        }
        commands::ColorMode::Auto => {
            // Auto mode - respect existing environment
        }
    }
}

/// Parse CLI with command suggestions on failure
#[cfg_attr(coverage_nightly, coverage(off))]
fn parse_with_suggestions() -> Result<Cli, String> {
    use clap::Parser;

    // Try to parse normally first
    match Cli::try_parse() {
        Ok(cli) => Ok(cli),
        Err(clap_error) => {
            // Handle special cases where clap handles --version and --help
            use clap::error::ErrorKind;
            match clap_error.kind() {
                ErrorKind::DisplayHelp => {
                    #[cfg(unix)]
                    reset_sigpipe_default();
                    // Print the help message to stdout
                    print!("{clap_error}");
                    std::process::exit(0);
                }
                ErrorKind::DisplayVersion => {
                    #[cfg(unix)]
                    reset_sigpipe_default();
                    // Print the version to stdout
                    print!("{clap_error}");
                    std::process::exit(0);
                }
                // Clap's own error, verbatim.
                //
                // This used to hand the argv to `CommandSuggester` and, whenever
                // it returned anything at all, REPLACE clap's error with
                // "error: unrecognized subcommand" plus a guess. The diagnosis
                // was wrong for every failure that is not an unknown
                // subcommand, and the most common one is a bad flag:
                //
                //     $ pmat analyze complexity --bogus-flag
                //     error: unrecognized subcommand
                //     Did you mean 'pmat analyze complexity'?
                //
                // The subcommand IS recognized, the suggestion is the command
                // the user already typed, and `--bogus-flag` — the actual
                // problem — is never named. Clap says
                // "unexpected argument '--bogus-flag' found" and offers a real
                // suggestion, and it knows which of the ~40 error kinds it
                // raised; a Levenshtein pass over argv does not.
                _ => Err(format!("{clap_error}")),
            }
        }
    }
}

/// Restore default POSIX SIGPIPE handling in short-lived CLI mode so piping
/// output (e.g. `pmat query ... | head -n 5`) exits cleanly instead of panicking
/// in Rust's `println!`. Never called in MCP or long-running server mode.
#[cfg(unix)]
pub fn reset_sigpipe_default() {
    // SAFETY: Setting SIGPIPE to SIG_DFL is async-signal-safe and standard
    // POSIX CLI behavior.
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }
}

/// Decide whether default POSIX SIGPIPE handling should be restored for a
/// parsed CLI invocation.
///
/// Uses an explicit allowlist of short-lived read/output CLI subcommands
/// (`query`) so MCP server mode and all server/network commands (`serve`,
/// `mcp`, `agent`, `demo`, etc.) keep Rust's `SIG_IGN` and receive `EPIPE`
/// on client disconnects rather than terminating.
#[must_use]
pub fn should_reset_sigpipe(is_mcp_server: bool, cli: &commands::Cli) -> bool {
    if is_mcp_server || matches!(cli.mode, Some(commands::Mode::Mcp)) {
        return false;
    }
    matches!(cli.command, commands::Commands::Query { .. })
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod sigpipe_policy_tests {
    use super::{commands, should_reset_sigpipe};
    use clap::Parser;

    #[test]
    fn test_sigpipe_reset_only_for_cli_not_mcp_server() {
        commands::on_big_stack(|| {
            let query_cli = commands::Cli::try_parse_from(["pmat", "query", "hello"])
                .expect("parse query");
            assert!(
                should_reset_sigpipe(false, &query_cli),
                "short-lived CLI query should reset SIGPIPE to SIG_DFL"
            );
            assert!(
                !should_reset_sigpipe(true, &query_cli),
                "is_mcp_server=true must never reset SIGPIPE"
            );

            let mode_mcp_cli =
                commands::Cli::try_parse_from(["pmat", "--mode", "mcp", "query", "hello"])
                    .expect("parse --mode mcp");
            assert!(
                !should_reset_sigpipe(false, &mode_mcp_cli),
                "--mode mcp must never reset SIGPIPE"
            );

            for argv in [
                vec!["pmat", "serve"],
                vec!["pmat", "agent", "mcp-server"],
                vec!["pmat", "mcp", "connect"],
                vec!["pmat", "demo"],
            ] {
                let parsed = commands::Cli::try_parse_from(&argv).expect("parse server cmd");
                assert!(
                    !should_reset_sigpipe(false, &parsed),
                    "{argv:?} must never reset SIGPIPE"
                );
            }
        });
    }

    /// Child helper invoked by `test_sigpipe_default_child_exits_cleanly_on_closed_pipe`.
    /// Calls `reset_sigpipe_default()` directly and writes to stdout so the parent can
    /// verify real `SIGPIPE` termination without Rust `println!` panicking.
    #[cfg(unix)]
    #[test]
    fn sigpipe_child_writer_helper() {
        if std::env::var_os("PMAT_SIGPIPE_TEST_CHILD").is_none() {
            return;
        }
        super::reset_sigpipe_default();
        for _ in 0..100_000 {
            println!("pmat-sigpipe-probe-line");
        }
    }

    #[cfg(unix)]
    #[test]
    fn test_sigpipe_default_child_exits_cleanly_on_closed_pipe() {
        use std::io::Read;
        use std::os::unix::process::ExitStatusExt;
        use std::process::{Command, Stdio};

        let exe = std::env::current_exe().expect("current test binary");
        let mut writer = Command::new(exe)
            .args([
                "--exact",
                "cli::sigpipe_policy_tests::sigpipe_child_writer_helper",
                "--nocapture",
            ])
            .env("PMAT_SIGPIPE_TEST_CHILD", "1")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn sigpipe child");

        // Read a single byte then drop stdout pipe to trigger SIGPIPE on writer
        {
            let mut out = writer.stdout.take().expect("stdout pipe");
            let mut buf = [0u8; 1];
            let _ = out.read(&mut buf);
        }

        let output = writer.wait_with_output().expect("wait writer");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            !stderr.contains("panicked"),
            "SIGPIPE after reset_sigpipe_default() must not panic: {stderr}"
        );
        assert_eq!(
            output.status.signal(),
            Some(libc::SIGPIPE),
            "expected child to terminate via SIGPIPE (13), got {:?}, stderr: {stderr}",
            output.status
        );
    }
}
