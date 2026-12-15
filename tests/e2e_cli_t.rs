//! Transport gate: the **CLI** interface, exercised against the shipped binary.
//!
//! Declared by `[package.metadata.transports] cli = { e2e = "e2e_cli_t" }` in
//! `Cargo.toml`. The table names this target so the release protocol can run
//! `cargo test --test e2e_cli_t` and get a hard exit 101 if it is missing —
//! a bare `cargo test` cannot prove a transport is covered, because cargo
//! silently skips targets whose `required-features` are off.
//!
//! Every assertion here drives the artifact cargo just built, via
//! `tests/support/pmat_cmd.rs`, as a real child process. Calling the library instead would prove
//! nothing about reachability: a sibling repo's four-way parity suite stayed
//! green for months while two of its transports had no caller from `main.rs`.
//! Spawning the binary is what makes "wired into the entry point" observable.
//!
//! `tests/modules/cli_smoke_test.rs` covers a much wider command matrix, but its
//! main case is `#[ignore]`d as >240s, so it is not a gate. This target is the
//! fast, always-run core: process starts, parses argv, does real work, exits 0.

use std::path::Path;
use std::process::Output;

/// The hygienic constructor. Declared by path because this target is its own
/// test binary and cannot see a module under `tests/modules/`.
#[path = "support/pmat_cmd.rs"]
mod pmat_cmd;

/// Run the shipped binary with `args` and return the raw output.
///
/// `pmat_cmd::pmat()` — not a bare `Command::new` — because this target's very
/// first assertion is that `--version` prints the crate version, and an ambient
/// `MCP_VERSION` makes the binary ignore argv and start the stdio MCP server
/// instead (`src/bin/pmat.rs:41`). Measured on the debug build:
/// `MCP_VERSION=1.0.0 pmat --version` emits **0 bytes** and exits 0. Claude
/// Desktop exports that variable, so the release transport gate for the CLI was
/// one developer's shell away from failing for a reason that has nothing to do
/// with the CLI. The helper also pins `RUST_LOG=error`, which is what the
/// hand-rolled version here used to do, so a failure message stays readable.
fn run(args: &[&str]) -> Output {
    pmat_cmd::pmat()
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("failed to spawn the pmat binary for `{args:?}`: {e}"))
}

fn stdout_of(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).to_string()
}

fn assert_ok(out: &Output, what: &str) {
    assert!(
        out.status.success(),
        "`pmat {what}` must exit 0, got {:?}\nstderr: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// The process starts and reports the version cargo built it from.
///
/// Asserting against `CARGO_PKG_VERSION` rather than a literal ties the check to
/// the crate being released: a binary left over from an older build, picked up
/// by a hand-written path, would fail here instead of quietly passing.
#[test]
fn version_round_trip() {
    let out = run(&["--version"]);
    assert_ok(&out, "--version");
    let stdout = stdout_of(&out);
    assert!(
        stdout.contains("pmat"),
        "--version must name the binary, got: {stdout}"
    );
    assert!(
        stdout.contains(env!("CARGO_PKG_VERSION")),
        "--version must report {}, got: {stdout}",
        env!("CARGO_PKG_VERSION")
    );
}

/// argv parsing is reachable: the top-level command table renders.
#[test]
fn help_lists_subcommands() {
    let out = run(&["--help"]);
    assert_ok(&out, "--help");
    let stdout = stdout_of(&out);
    assert!(
        stdout.contains("Commands:"),
        "--help must list the subcommand table, got: {stdout}"
    );
    for expected in ["analyze", "context", "quality-gate"] {
        assert!(
            stdout.contains(expected),
            "--help must advertise the `{expected}` subcommand, got: {stdout}"
        );
    }
}

/// A subcommand that does real work, on a fixture whose answer is known.
///
/// `--version`/`--help` only prove clap is wired. This drives the analysis
/// pipeline end to end through the process boundary and checks the numbers,
/// so a dispatcher that parses the command and then routes nowhere fails.
#[test]
fn analyze_complexity_produces_the_expected_numbers() {
    let dir = tempfile::tempdir().expect("tempdir");
    // One function, one branch: cyclomatic 2 by the standard definition.
    std::fs::write(
        dir.path().join("main.rs"),
        "fn main() {\n    let x = 1;\n    if x > 0 {\n        println!(\"hi\");\n    }\n}\n",
    )
    .expect("write fixture");

    let path = dir.path().to_str().expect("utf-8 tempdir path");
    let out = run(&["analyze", "complexity", "--project-path", path]);
    assert_ok(&out, "analyze complexity");
    let stdout = stdout_of(&out);

    for expected in [
        "Files analyzed: 1",
        "Total functions: 1",
        "Max Cyclomatic: 2",
    ] {
        assert!(
            stdout.contains(expected),
            "analyze complexity must report `{expected}` for the fixture, got:\n{stdout}"
        );
    }
    assert!(
        stdout.contains("main"),
        "the analysed function must be named in the report, got:\n{stdout}"
    );
}

/// Machine-readable output is a real interface too — agents consume it.
#[test]
fn json_output_is_parseable() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("main.rs"),
        "fn main() {\n    let x = 1;\n    if x > 0 {\n        println!(\"hi\");\n    }\n}\n",
    )
    .expect("write fixture");

    let path = dir.path().to_str().expect("utf-8 tempdir path");
    let out = run(&[
        "analyze",
        "complexity",
        "--project-path",
        path,
        "--format",
        "json",
    ]);
    assert_ok(&out, "analyze complexity --format json");
    let stdout = stdout_of(&out);
    let parsed: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!("--format json must emit exactly one JSON document on stdout: {e}\ngot:\n{stdout}")
    });
    assert!(
        parsed.is_object() || parsed.is_array(),
        "--format json must emit a JSON object or array, got: {parsed}"
    );
}

/// The binary under test is the one cargo built for this run.
///
/// This repo redirects `target-dir`, and a stale artifact at a hand-written path
/// has already produced a fake "fixed" measurement here once. The rest of this
/// file is only meaningful if `CARGO_BIN_EXE_pmat` resolves to a real file.
#[test]
fn the_binary_under_test_exists() {
    let bin = Path::new(env!("CARGO_BIN_EXE_pmat"));
    assert!(
        bin.is_file(),
        "CARGO_BIN_EXE_pmat must point at the freshly built binary, got: {}",
        bin.display()
    );
}

/// GH-2229: `query --raw -l` and `query --raw -c` printed coloured text whatever
/// `--format` said. Both must emit one JSON document when asked for JSON.
#[test]
fn raw_files_and_counts_honour_format_json() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("a.rs"), "fn needle() {}\n").expect("write a.rs");
    std::fs::write(dir.path().join("b.rs"), "fn other() {}\n").expect("write b.rs");
    let path = dir.path().to_str().expect("utf-8 tempdir path");

    let out = run(&[
        "query",
        "needle",
        "--raw",
        "--files-with-matches",
        "--format",
        "json",
        "--project-path",
        path,
    ]);
    assert_ok(&out, "query --raw -l --format json");
    let stdout = stdout_of(&out);
    let files: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!("--raw -l --format json must emit one JSON document: {e}\ngot:\n{stdout}")
    });
    assert_eq!(files.as_array().map(Vec::len), Some(1), "{files}");
    assert!(
        files[0].as_str().is_some_and(|f| f.ends_with("a.rs")),
        "{files}"
    );

    let out = run(&[
        "query",
        "needle",
        "--raw",
        "--count",
        "--format",
        "json",
        "--project-path",
        path,
    ]);
    assert_ok(&out, "query --raw -c --format json");
    let stdout = stdout_of(&out);
    let counts: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!("--raw -c --format json must emit one JSON document: {e}\ngot:\n{stdout}")
    });
    assert_eq!(counts.as_array().map(Vec::len), Some(1), "{counts}");
    assert_eq!(counts[0]["count"], 1, "{counts}");
    assert!(
        counts[0]["file"]
            .as_str()
            .is_some_and(|f| f.ends_with("a.rs")),
        "{counts}"
    );
}

/// GH-2229: `--quiet` must silence the index status lines. A cold query builds
/// the index; "Index built" and "Index saved to" were printed regardless of quiet.
#[test]
fn quiet_cold_query_prints_no_index_status_lines() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("a.rs"), "fn needle() {}\n").expect("write a.rs");
    let path = dir.path().to_str().expect("utf-8 tempdir path");

    let out = run(&[
        "query",
        "needle",
        "--format",
        "json",
        "--quiet",
        "--project-path",
        path,
    ]);
    assert_ok(&out, "query --format json --quiet (cold index)");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_no_cold_status_lines(&stderr, "--format json --quiet (cold index)");
}

/// Every status line a cold index build prints: the index-level lines from
/// `query_handler/indexing.rs`, the SQLite save line, and the annotation pass.
/// None may appear under `--quiet`. Matched case-insensitively, so "Index saved"
/// also catches "SQLite index saved".
const COLD_STATUS_MARKERS: &[&str] = &[
    "Index built",
    "Index saved",
    "SQLite index saved",
    "Computing annotations",
    "Git churn",
    "Applied:",
];

fn assert_no_cold_status_lines(stderr: &str, context: &str) {
    let lower = stderr.to_ascii_lowercase();
    for marker in COLD_STATUS_MARKERS {
        assert!(
            !lower.contains(&marker.to_ascii_lowercase()),
            "{context}: --quiet must silence status line {marker:?}, stderr was:\n{stderr}"
        );
    }
}

/// GH-2229: a warm index with `--format json --quiet` writes nothing to stderr.
/// The first run builds the index; the second reuses it and must be silent.
#[test]
fn quiet_warm_json_query_has_empty_stderr() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("a.rs"), "fn needle() {}\n").expect("write a.rs");
    let path = dir.path().to_str().expect("utf-8 tempdir path");
    let args = [
        "query",
        "needle",
        "--format",
        "json",
        "--quiet",
        "--project-path",
        path,
    ];

    let cold = run(&args);
    assert_ok(&cold, "query --format json --quiet (cold index)");

    let warm = run(&args);
    assert_ok(&warm, "query --format json --quiet (warm index)");
    let stderr = String::from_utf8_lossy(&warm.stderr);
    assert!(
        stderr.is_empty(),
        "warm --format json --quiet must write nothing to stderr, stderr was:\n{stderr}"
    );
}

/// GH-2229: `--quiet` is a global flag, and must silence the index status lines
/// in text mode too. The `--format json` case above passes on the json path
/// alone; this one (text output, cold index) fails unless `--quiet` reaches the
/// query handler and is not implied only by the json format.
#[test]
fn quiet_text_cold_query_prints_no_index_status_lines() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("a.rs"), "fn needle() {}\n").expect("write a.rs");
    let path = dir.path().to_str().expect("utf-8 tempdir path");

    let out = run(&[
        "query",
        "needle",
        "--format",
        "text",
        "--quiet",
        "--project-path",
        path,
    ]);
    assert_ok(&out, "query --format text --quiet (cold index)");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_no_cold_status_lines(&stderr, "--format text --quiet (cold index)");
}

/// GH-2229 control: without `--quiet`, a text-mode cold query still reports the
/// index it built and saved, so the quiet test above proves suppression.
#[test]
fn text_cold_query_prints_index_status_lines_without_quiet() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("a.rs"), "fn needle() {}\n").expect("write a.rs");
    let path = dir.path().to_str().expect("utf-8 tempdir path");

    let out = run(&[
        "query",
        "needle",
        "--format",
        "text",
        "--project-path",
        path,
    ]);
    assert_ok(&out, "query --format text (cold index)");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("Index built")
            && stderr.contains("Index saved to")
            && stderr.contains("SQLite index saved"),
        "without --quiet the index status lines must print, stderr was:\n{stderr}"
    );
}
