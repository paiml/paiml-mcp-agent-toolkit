//! Integration test for `pmat query --files <path>` (repeatable).
//!
//! Two files in one temp project both define `foo`. `--files` must keep only
//! the rows whose indexed file path equals a given path, accept the flag more
//! than once, and apply before `--limit` truncates the ranked list.

use std::fs;
use std::process::Output;
use tempfile::TempDir;

#[path = "support/pmat_cmd.rs"]
mod pmat_cmd;

const A_RS: &str = "pub fn foo(x: u64) -> u64 {\n    x + 1\n}\n";
// The doc comment repeats the query word, so b.rs is the best-ranked hit.
const B_RS: &str =
    "/// foo: the foo function. foo returns foo.\npub fn foo(x: u64) -> u64 {\n    x + 2\n}\n";

fn project() -> TempDir {
    let tmp = TempDir::new().expect("create tempdir");
    fs::write(tmp.path().join("a.rs"), A_RS).expect("write a.rs");
    fs::write(tmp.path().join("b.rs"), B_RS).expect("write b.rs");
    tmp
}

/// Runs `pmat query foo --format json --project-path <tmp> <extra...>`.
fn query(tmp: &TempDir, extra: &[&str]) -> Output {
    let root = tmp.path().to_str().expect("utf8 path");
    let mut args = vec!["query", "foo", "--format", "json", "--project-path", root];
    args.extend_from_slice(extra);
    pmat_cmd::pmat()
        .args(&args)
        .output()
        .expect("spawn pmat query")
}

/// File paths of the JSON rows, in the order pmat returned them.
/// Panics with stdout and stderr when the query did not succeed.
fn files(output: &Output) -> Vec<String> {
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        output.status.success(),
        "pmat query failed ({:?})\nstdout: {stdout}\nstderr: {stderr}",
        output.status.code()
    );
    let rows: Vec<serde_json::Value> = serde_json::from_str(&stdout)
        .unwrap_or_else(|e| panic!("stdout is not a JSON array ({e}): {stdout}"));
    rows.iter()
        .map(|r| r["file_path"].as_str().unwrap_or_default().to_string())
        .collect()
}

fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v
}

#[test]
fn files_flag_keeps_only_the_named_file() {
    let tmp = project();
    let unfiltered = sorted(files(&query(&tmp, &[])));
    assert_eq!(
        unfiltered,
        vec!["a.rs".to_string(), "b.rs".to_string()],
        "precondition: both files define foo"
    );
    assert_eq!(files(&query(&tmp, &["--files", "a.rs"])), vec!["a.rs"]);
}

#[test]
fn repeated_files_flag_keeps_each_named_file() {
    let tmp = project();
    let got = sorted(files(&query(&tmp, &["--files", "a.rs", "--files", "b.rs"])));
    assert_eq!(got, vec!["a.rs".to_string(), "b.rs".to_string()]);
}

#[test]
fn files_flag_applies_before_limit() {
    let tmp = project();
    let best = files(&query(&tmp, &["--limit", "1"]));
    assert_eq!(best, vec!["b.rs"], "precondition: b.rs ranks first");
    assert_eq!(
        files(&query(&tmp, &["--limit", "1", "--files", "a.rs"])),
        vec!["a.rs"],
        "the filter must run before the limit truncates"
    );
}

#[test]
fn leading_dot_slash_is_normalised() {
    let tmp = project();
    assert_eq!(files(&query(&tmp, &["--files", "./a.rs"])), vec!["a.rs"]);
}

#[test]
fn path_matching_nothing_returns_no_rows() {
    let tmp = project();
    let got = files(&query(&tmp, &["--files", "nothing_here.rs"]));
    assert!(got.is_empty(), "expected no rows, got {got:?}");
}

/// `--files` is not wired into the hybrid or lexical paths yet. Those modes
/// must refuse it, and the error must name `--files` and the mode.
#[test]
fn files_flag_refuses_hybrid_and_lexical_by_name() {
    let tmp = project();
    for mode in ["hybrid", "lexical"] {
        let out = query(&tmp, &["--files", "a.rs", "--search-mode", mode]);
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(
            !out.status.success(),
            "--search-mode {mode} must refuse --files"
        );
        assert!(
            stderr.contains("--files"),
            "stderr must name --files: {stderr}"
        );
        assert!(stderr.contains(mode), "stderr must name {mode}: {stderr}");
    }
}
