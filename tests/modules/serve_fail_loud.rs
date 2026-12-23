//! R17-4 / KAIZEN-0191: `pmat serve` must fail loudly, not hang silently.
//!
//! Prior to this fix the command printed a misleading "Server ready!" banner
//! and then blocked on `ctrl_c().await` without binding a socket, returning
//! HTTP 000 for every request while exiting 0. These tests pin the honest-
//! failure contract so we never regress back to the silent footgun.
//!
//! `tests/e2e_http_serve_t.rs` covers a server that runs.

use super::pmat_cmd::{pmat, pmat_with_env};
use std::process::{Command, Output};
use std::time::Duration;

/// Long enough for a debug binary on a busy host.
const DEADLINE: Duration = Duration::from_secs(90);

/// Run a command for at most `limit`. One that is still running then is killed, and
/// has no exit code.
fn run_for(cmd: Command, limit: Duration) -> Output {
    assert_cmd::Command::from_std(cmd)
        .timeout(limit)
        .output()
        .expect("failed to spawn pmat binary")
}

/// Run a command that must exit by itself. If it does not, it fails its own test
/// instead of using up the whole CI job.
fn output_of(cmd: Command) -> Output {
    let out = run_for(cmd, DEADLINE);
    assert!(
        out.status.code().is_some(),
        "pmat must exit by itself within {DEADLINE:?}, got {}\nstdout: {}\nstderr: {}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    out
}

fn run_serve(args: &[&str]) -> Output {
    run_serve_with_env(args, &[])
}

/// `run_serve`, plus environment the CALLER wants the child to start from. The scrub
/// in `pmat_with_env` comes after it, so no caller can put a scrubbed variable back.
fn run_serve_with_env(args: &[&str], extra: &[(&str, &str)]) -> Output {
    let mut cmd = pmat_with_env(extra);
    cmd.arg("serve").args(args);
    output_of(cmd)
}

/// `pmat serve` on a free loopback port keeps running, so `run_for` has to stop it. A
/// test that waited for it without a limit held up CI until the job was cancelled.
#[cfg(feature = "mcp-http")]
#[test]
fn a_server_that_keeps_running_is_stopped_at_the_limit() {
    let mut cmd = pmat();
    cmd.args(["serve", "--port", "0"]);
    let out = run_for(cmd, Duration::from_secs(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        None,
        "the server must run until it is killed, got {}\nstderr: {stderr}",
        out.status
    );
    // A server that crashes has no exit code either. This one must end by our SIGKILL.
    #[cfg(unix)]
    assert_eq!(
        std::os::unix::process::ExitStatusExt::signal(&out.status),
        Some(9),
        "the server must run until it is killed, got {}\nstderr: {stderr}",
        out.status
    );
}

/// Without a token, `--transport http` must refuse an address that other machines can
/// reach, and say why. On a loopback address pmat makes up a token and starts.
#[test]
fn pmat_serve_without_a_token_refuses_a_public_address_and_says_why() {
    let out = run_serve(&["--host", "0.0.0.0", "--port", "0"]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    // A missing token is a misconfiguration, and pmat has a documented code for
    // that: `ExitCode::ConfigurationError` = 4 (src/bin/pmat.rs). Measured 4 in
    // both the default and the `--features mcp-http` build. `!success()` alone
    // would keep passing if the code drifted to 1 (GeneralError) — which is
    // precisely what happens if the diagnostic is ever reworded past the
    // "config" substring `categorize_error` matches on.
    assert_eq!(
        out.status.code(),
        Some(4),
        "refusing to start over a missing token is a configuration error \
         (exit 4), got {:?}\nstderr: {stderr}",
        out.status
    );
    // The security property, not an exit-code literal: pmcp serves every
    // request when no auth provider is wired, so "no token" must mean "no
    // server", and the diagnostic must name the variable to set.
    assert!(
        stderr.contains("PMAT_MCP_HTTP_TOKEN"),
        "stderr must name the token variable, got: {stderr}"
    );
    // This asserted on `PMAT_PMCP_MCP=1` for as long as the hint named it —
    // an environment variable no code reads. The test did not catch that
    // because it pinned the string rather than the behaviour.
    for dead in ["PMAT_PMCP_MCP", "agent mcp-server"] {
        assert!(
            !stderr.contains(dead),
            "stderr must not name `{dead}`, which does not start this server, got: {stderr}"
        );
    }
}

/// An ambient `MCP_VERSION` must not be able to answer for `pmat serve`.
///
/// This is the flake that failed the 3.32.0 release dogfood: the full-feature
/// run reported `left: Some(0), right: Some(2)` for the websocket test, and the
/// same test passed when run alone. Cargo runs a binary's tests as parallel
/// THREADS in one process, so a sibling's process-wide `set_var` was visible to
/// any child spawned in that window. Those setters are gone, but Claude Desktop
/// exports the variable to every process it starts.
///
/// With the variable set, pmat ignores the subcommand and starts the stdio MCP
/// server; the harness closes stdin; the server reads EOF and exits 0. Every
/// exit-code assertion in this file is then comparing against a different
/// program. Measured:
///
/// ```text
/// env -u MCP_VERSION  pmat serve --transport web-socket  -> exit 2
/// MCP_VERSION=1.0.0   pmat serve --transport web-socket  -> exit 0, 0 bytes
/// ```
///
/// The variable is passed HERE as explicit child environment rather than set on
/// this process, because setting it process-wide would recreate for every other
/// test the exact race this test exists to close.
#[test]
fn an_ambient_mcp_version_cannot_defeat_the_serve_contract() {
    let out = run_serve_with_env(&["--transport", "web-socket"], &[("MCP_VERSION", "1.0.0")]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(2),
        "the harness must scrub MCP_VERSION so an unimplemented transport still \
         fails loudly; exit 0 means pmat ran the MCP stdio server instead and \
         hit EOF\nstderr: {stderr}"
    );
    assert!(
        stderr.contains("websocket"),
        "the refusal must still name the transport, got: {stderr}"
    );
}

#[test]
fn pmat_serve_websocket_fails_loudly() {
    let out = run_serve(&["--transport", "web-socket"]);
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("websocket"),
        "stderr must echo the requested transport, got: {stderr}"
    );
}

/// Echoing the request back is a property of the *unimplemented* path, so it
/// is exercised on a transport that is unimplemented.
#[test]
fn pmat_serve_echoes_host_and_port() {
    let out = run_serve(&[
        "--transport",
        "web-socket",
        "--host",
        "0.0.0.0",
        "--port",
        "12345",
    ]);
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("0.0.0.0"),
        "stderr must echo requested host, got: {stderr}"
    );
    assert!(
        stderr.contains("12345"),
        "stderr must echo requested port, got: {stderr}"
    );
}

#[test]
fn pmat_serve_help_does_not_advertise_a_dead_route() {
    // `pmat serve --help` renders the doc comment on the `Serve` variant. That
    // comment recommended `pmat agent mcp-server` while the runtime hint two
    // files away had already been corrected, so the help text and the error
    // text disagreed about how to start an MCP server.
    // Through `run_serve`, not a bare Command, so it inherits the scrubs. With
    // an ambient MCP_VERSION this spawn produced exit 0 and ZERO bytes — pmat
    // runs the stdio MCP server and never renders the help at all — and the
    // assertion below then fails on an empty string. Measured:
    //   env -u MCP_VERSION  pmat serve --help  -> 2274 bytes, "MCP_VERSION=1" x2
    //   MCP_VERSION=1.0.0   pmat serve --help  ->    0 bytes
    let out = run_serve(&["--help"]);
    let help = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        help.contains("MCP_VERSION=1"),
        "serve help must name the working route, got: {help}"
    );
    for dead in ["PMAT_PMCP_MCP", "agent mcp-server"] {
        assert!(
            !help.contains(dead),
            "serve help must not name `{dead}`, got: {help}"
        );
    }
}

/// A non-zero exit must always be accompanied by a diagnostic.
///
/// `pmat agent mcp-server` sets `EarlyCliArgs::is_mcp_server`, which installs
/// `EnvFilter::new("off")`. The fatal error was logged with `tracing::error!`,
/// so the filter discarded it and the command exited 1 with both streams
/// empty — the user got a failure with no way to learn why.
#[test]
fn fatal_errors_are_never_silent() {
    let mut cmd = pmat();
    cmd.args(["agent", "mcp-server"]);
    let out = output_of(cmd);

    // Built without `--features agent-daemon` (not in `default`), this must
    // fail. If the feature *is* enabled the command is a long-running server,
    // so only assert the contract when it actually exited non-zero.
    if out.status.success() {
        return;
    }
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !stderr.trim().is_empty(),
        "a non-zero exit must explain itself on stderr; got an empty stream, \
         which is the silent-failure regression this test exists to catch"
    );
    assert!(
        stderr.contains("Error:"),
        "fatal diagnostic must be present, got: {stderr}"
    );
}

/// On a loopback address no token is needed, so pmat gets as far as binding the port.
/// The old stub never bound one: it said "Server ready!" and waited for ctrl-c.
#[cfg(feature = "mcp-http")]
#[test]
fn pmat_serve_on_a_taken_port_fails_loudly_and_claims_no_server() {
    let taken = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port");
    let addr = taken.local_addr().expect("the address it got");
    let out = run_serve(&["--port", &addr.port().to_string()]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "stdout: {stdout}\nstderr: {stderr}");
    assert!(
        stderr.contains(&addr.to_string()),
        "stderr must name the address it could not bind, got: {stderr}"
    );
    // Not a bare "ready": the bind error says "Address already in use".
    for claim in ["listening on", "ready!"] {
        assert!(
            !stdout.contains(claim) && !stderr.contains(claim),
            "no server runs, so nothing may say `{claim}`\nstdout: {stdout}\nstderr: {stderr}"
        );
    }
}
