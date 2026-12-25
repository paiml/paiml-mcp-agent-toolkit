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

    refuse_unsupported_strict_exits(cli.strict_exits, &cli.command)?;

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

/// Whether `command` reports `COULD_NOT_TELL` under `--strict-exits`.
fn honours_strict_exits(command: &commands::Commands) -> bool {
    use commands::{Commands, ComplyCommands};
    matches!(
        command,
        Commands::QualityGate { .. }
            | Commands::Query { .. }
            | Commands::Comply {
                command: None
                    | Some(ComplyCommands::Check {
                        list: false,
                        actionability_report: false,
                        ..
                    })
            }
    )
}

/// Refuse `--strict-exits` on a command that would ignore it.
///
/// The flag is global, so clap accepts it everywhere. Ignoring it would let a
/// caller who asked to fail closed read exit 0 as a verdict (#2689).
#[provable_contracts_macros::contract(
    "verdict-hygiene-v1.yaml",
    equation = "strict_exits_taxonomy"
)]
fn refuse_unsupported_strict_exits(
    strict_exits: bool,
    command: &commands::Commands,
) -> anyhow::Result<()> {
    if !strict_exits || honours_strict_exits(command) {
        return Ok(());
    }
    Err(crate::cli_exit::with_code(
        crate::cli_exit::ExitCode::MisuseError,
        anyhow::anyhow!(
            "this command does not implement --strict-exits; it is supported by \
             `quality-gate`, `query` and `comply check`"
        ),
    ))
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
    crate::utils::verdict_hygiene::set_strict_exits(cli.strict_exits);
    crate::utils::output_budget::set_cli_max_output_bytes(cli.max_output_bytes);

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
    parse_with_suggestions_from(std::env::args_os())
}

/// [`parse_with_suggestions`] over an explicit argv, so the `--help` /
/// `--version` exits (and their SIGPIPE reset) can be driven from a test.
#[cfg_attr(coverage_nightly, coverage(off))]
fn parse_with_suggestions_from<I, T>(args: I) -> Result<Cli, String>
where
    I: IntoIterator<Item = T>,
    T: Into<std::ffi::OsString> + Clone,
{
    use clap::Parser;

    // Try to parse normally first
    match Cli::try_parse_from(args) {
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

/// What `pmat --version` and `pmat -V` print, `None` for any other call.
///
/// The binary answers these two before it starts a runtime or builds the
/// command tree. The text is the one clap would print (#2745).
#[must_use]
pub fn version_text(args: &[String]) -> Option<String> {
    let version = match args {
        [_, flag] if flag == "--version" => commands::LONG_VERSION,
        [_, flag] if flag == "-V" => env!("CARGO_PKG_VERSION"),
        _ => return None,
    };
    Some(format!("pmat {version}\n"))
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

/// GH-285: no subcommand, stdin is not a terminal, and no `MCP_VERSION`.
///
/// Prints the help on stdout, a one-line reason on stderr, and exits 2
/// (misuse), matching the convention for "no command supplied" on a terminal.
/// Outside MCP mode SIGPIPE is reset first, so `pmat < /dev/null | head` ends
/// on SIGPIPE like any other short-lived Unix filter.
///
/// Lives in the library (not `src/bin/pmat.rs`) so the reset is testable.
#[cfg_attr(coverage_nightly, coverage(off))]
pub fn print_help_and_exit_for_piped_stdin(is_mcp_server: bool) -> ! {
    #[cfg(unix)]
    if !is_mcp_server {
        reset_sigpipe_default();
    }
    #[cfg(not(unix))]
    let _ = is_mcp_server;
    let mut cmd = <commands::Cli as clap::CommandFactory>::command();
    let _ = cmd.print_help();
    // Names only the route that has been run end-to-end. This used
    // to also offer `pmat agent mcp-server`, which is compiled out
    // unless `--features agent-daemon` is set (it is not in
    // `default`), so on every published binary it exits 1 — and,
    // until `write_fatal_error` existed, did so in total silence.
    eprintln!(
        "\nerror: no subcommand given and stdin is not a terminal. \
         Set MCP_VERSION=1 to start the MCP server (`MCP_VERSION=1 pmat`)."
    );
    std::process::exit(crate::cli_exit::ExitCode::MisuseError as i32);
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

    /// Env var that turns `sigpipe_child_entry_helper` on in a child process,
    /// and selects which entry point it drives.
    #[cfg(unix)]
    const CHILD_ENV: &str = "PMAT_SIGPIPE_TEST_CHILD";

    /// Replace fd 1 with the write end of a pipe whose read end is already
    /// closed, so the next write to stdout gets `EPIPE` (or `SIGPIPE`). This is
    /// deterministic: no reader exists at any point, so no write can succeed.
    #[cfg(unix)]
    fn redirect_stdout_to_broken_pipe() {
        use std::io::Write;
        let _ = std::io::stdout().flush();
        let mut fds: [libc::c_int; 2] = [0; 2];
        // SAFETY: `pipe` fills `fds` with two fds this function owns; closing
        // the read end and `dup2`-ing the write end onto fd 1 touches no
        // memory and no fd owned by other code.
        unsafe {
            assert_eq!(libc::pipe(fds.as_mut_ptr()), 0, "pipe() failed");
            libc::close(fds[0]);
            assert!(
                libc::dup2(fds[1], libc::STDOUT_FILENO) >= 0,
                "dup2() failed"
            );
            libc::close(fds[1]);
        }
    }

    #[cfg(unix)]
    fn sigpipe_mode_direct_reset() {
        super::reset_sigpipe_default();
        println!("pmat-sigpipe-probe-line");
    }

    #[cfg(unix)]
    fn sigpipe_mode_no_reset() {
        println!("pmat-sigpipe-probe-line");
    }

    #[cfg(unix)]
    fn sigpipe_mode_display_help() {
        let _ = super::parse_with_suggestions_from(["pmat", "--help"]);
    }

    #[cfg(unix)]
    fn sigpipe_mode_display_version() {
        let _ = super::parse_with_suggestions_from(["pmat", "--version"]);
    }

    #[cfg(unix)]
    fn sigpipe_mode_help_and_exit() {
        super::print_help_and_exit_for_piped_stdin(false);
    }

    #[cfg(unix)]
    fn sigpipe_mode_help_and_exit_mcp() {
        super::print_help_and_exit_for_piped_stdin(true);
    }

    #[cfg(unix)]
    const SIGPIPE_CHILD_MODES: &[(&str, fn())] = &[
        ("direct_reset", sigpipe_mode_direct_reset),
        ("no_reset", sigpipe_mode_no_reset),
        ("display_help", sigpipe_mode_display_help),
        ("display_version", sigpipe_mode_display_version),
        ("help_and_exit", sigpipe_mode_help_and_exit),
        ("help_and_exit_mcp", sigpipe_mode_help_and_exit_mcp),
    ];

    #[cfg(unix)]
    fn resolve_sigpipe_child_mode(mode: &str) -> Result<fn(), String> {
        SIGPIPE_CHILD_MODES
            .iter()
            .find_map(|(name, action)| (*name == mode).then_some(*action))
            .ok_or_else(|| format!("unknown {CHILD_ENV} mode {mode:?}"))
    }

    /// Child entry point. Does nothing unless [`CHILD_ENV`] is set, so in the
    /// normal suite it passes trivially. In a child it parses [`CHILD_ENV`],
    /// points stdout at a broken pipe, and drives one real entry point:
    ///
    /// - `direct_reset`: `reset_sigpipe_default()` then `println!`
    /// - `no_reset`: `println!` only (control: proves the pipe is broken)
    /// - `display_help` / `display_version`: `parse_with_suggestions_from`
    ///   with `--help` / `--version`, the clap `DisplayHelp` / `DisplayVersion`
    ///   branches
    /// - `help_and_exit` / `help_and_exit_mcp`: the GH-285 `HelpAndExit` path
    ///   with `is_mcp_server` false / true
    #[cfg(unix)]
    #[test]
    fn sigpipe_child_entry_helper() -> Result<(), String> {
        let Ok(raw_mode) = std::env::var(CHILD_ENV) else {
            return Ok(());
        };
        let action = resolve_sigpipe_child_mode(&raw_mode)?;
        redirect_stdout_to_broken_pipe();
        commands::on_big_stack(action);
        Ok(())
    }

    /// Re-run this test binary with only `sigpipe_child_entry_helper` selected.
    ///
    /// The test path comes from `module_path!()` (minus the crate name), so it
    /// cannot drift from where this module really lives. A child that matched
    /// zero tests would exit 0 with no signal, which fails every assertion
    /// below, so a wrong path cannot pass vacuously.
    #[cfg(unix)]
    fn run_sigpipe_child(mode: &str) -> std::process::Output {
        use std::process::{Command, Stdio};
        let module = module_path!()
            .split_once("::")
            .map_or(module_path!(), |(_, rest)| rest);
        let test_name = format!("{module}::sigpipe_child_entry_helper");
        let exe = std::env::current_exe().expect("current test binary");
        Command::new(exe)
            .args([
                "--exact",
                test_name.as_str(),
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CHILD_ENV, mode)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .expect("spawn sigpipe child")
    }

    /// The child for `mode` must die of `SIGPIPE`, not panic in `print!`.
    #[cfg(unix)]
    fn assert_child_killed_by_sigpipe(mode: &str) {
        use std::os::unix::process::ExitStatusExt;
        let output = run_sigpipe_child(mode);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            !stderr.contains("panicked"),
            "{mode}: a write after the SIGPIPE reset must not panic: {stderr}"
        );
        assert_eq!(
            output.status.signal(),
            Some(libc::SIGPIPE),
            "{mode}: expected termination by SIGPIPE (13), got {:?}; stderr: {stderr}",
            output.status
        );
    }

    /// Control: with SIGPIPE still ignored, the broken pipe makes `println!`
    /// panic. Proves the harness really produces `EPIPE`, so the SIGPIPE
    /// assertions below measure the reset and not the harness.
    #[cfg(unix)]
    #[test]
    fn test_broken_pipe_without_reset_panics_control() {
        use std::os::unix::process::ExitStatusExt;
        let output = run_sigpipe_child("no_reset");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.signal(), None, "stderr: {stderr}");
        assert!(!output.status.success(), "stderr: {stderr}");
        assert!(
            stderr.contains("failed printing to stdout"),
            "expected the EPIPE panic from println!, stderr: {stderr}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_reset_sigpipe_default_ends_writer_on_sigpipe() {
        assert_child_killed_by_sigpipe("direct_reset");
    }

    /// `pmat --help | head -1`: the clap `DisplayHelp` branch resets SIGPIPE.
    #[cfg(unix)]
    #[test]
    fn test_display_help_resets_sigpipe() {
        assert_child_killed_by_sigpipe("display_help");
    }

    /// `pmat --version | head -1`: the clap `DisplayVersion` branch resets SIGPIPE.
    /// The shortcut in the binary prints what clap would print, the commit
    /// included: from 3.73.0 to 3.75.1 it printed only the number (#2745).
    #[cfg(unix)]
    #[test]
    fn test_display_version_names_the_commit_and_resets_sigpipe() {
        let shortcut = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(ToString::to_string).collect();
            super::version_text(&args)
        };
        for flag in ["--version", "-V"] {
            let clap = commands::on_big_stack(move || {
                commands::Cli::try_parse_from(["pmat", flag]).map_err(|e| e.to_string())
            });
            assert_eq!(shortcut(&["pmat", flag]), clap.err(), "{flag}");
        }
        let long = shortcut(&["pmat", "--version"]).unwrap_or_default();
        assert!(long.contains("\ncommit: ") && long.contains("\nsource: "), "{long}");
        assert_eq!(shortcut(&["pmat", "query", "--version"]), None);
        assert_child_killed_by_sigpipe("display_version");
    }

    /// `pmat < /dev/null | head -1`: the GH-285 `HelpAndExit` path resets SIGPIPE.
    #[cfg(unix)]
    #[test]
    fn test_help_and_exit_resets_sigpipe() {
        assert_child_killed_by_sigpipe("help_and_exit");
    }

    /// In MCP mode the `HelpAndExit` path keeps `SIG_IGN`: the failed help
    /// write is ignored and the process exits 2 (misuse), not by signal.
    #[cfg(unix)]
    #[test]
    fn test_help_and_exit_in_mcp_mode_keeps_sigpipe_ignored() {
        use std::os::unix::process::ExitStatusExt;
        let output = run_sigpipe_child("help_and_exit_mcp");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.signal(), None, "stderr: {stderr}");
        assert_eq!(output.status.code(), Some(2), "stderr: {stderr}");
        assert!(
            stderr.contains("no subcommand given"),
            "the misuse reason must still reach stderr: {stderr}"
        );
    }

    /// An unrecognized `CHILD_ENV` value must fail loudly before redirecting
    /// stdout to a broken pipe, rather than exiting cleanly or dying by signal.
    #[cfg(unix)]
    #[test]
    fn test_unknown_sigpipe_child_mode_fails_loudly() {
        use std::os::unix::process::ExitStatusExt;
        assert!(
            resolve_sigpipe_child_mode("direct_reset").is_ok(),
            "known mode must resolve"
        );
        let empty_err = resolve_sigpipe_child_mode("").expect_err("empty mode must fail");
        assert!(empty_err.contains(CHILD_ENV), "err: {empty_err}");

        let output = run_sigpipe_child("bogus_mode");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.signal(), None, "stderr: {stderr}");
        assert!(!output.status.success(), "stderr: {stderr}");
        let expected = format!("unknown {CHILD_ENV} mode");
        assert!(
            stderr.contains(&expected),
            "expected unknown-mode error ({expected}) on stderr, got: {stderr}"
        );
    }
}
