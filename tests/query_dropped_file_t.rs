//! A file the index walk stops reading (grown past the size limit, gained a NUL
//! byte, or deleted) must not break `pmat query` on the next run. These tests
//! drive the built binary, the same entry point users run.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// One mebibyte: the largest file the index walk reads.
const ONE_MIB: usize = 1_048_576;

fn write_bytes(path: &Path, bytes: &[u8]) {
    fs::write(path, bytes).expect("write fixture");
}

/// `first_line` followed by a line comment padded with `x` to exactly `total` bytes.
fn sized_text(first_line: &str, total: usize) -> Vec<u8> {
    let mut bytes = format!("{first_line}\n// ").into_bytes();
    bytes.resize(total - 1, b'x');
    bytes.push(b'\n');
    bytes
}

/// `first_line` followed by a comment whose byte at `offset` is NUL.
fn with_nul_at(first_line: &str, offset: usize) -> Vec<u8> {
    let mut bytes = format!("{first_line}\n// ").into_bytes();
    bytes.resize(offset, b'x');
    bytes.push(0);
    bytes.extend_from_slice(b"\n");
    bytes
}

/// `a.rs` holds `alpha_fn`, `b.rs` holds `beta_fn`, `c.rs` holds `gamma_fn`.
fn project(root: &Path) -> PathBuf {
    let src = root.join("src");
    fs::create_dir_all(&src).expect("create src");
    write_bytes(&src.join("a.rs"), b"pub fn alpha_fn() -> u32 { 1 }\n");
    write_bytes(&src.join("b.rs"), b"pub fn beta_fn() -> u32 { 2 }\n");
    write_bytes(&src.join("c.rs"), b"pub fn gamma_fn() -> u32 { 3 }\n");
    src
}

fn pmat_query(root: &Path, query: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_pmat"))
        .current_dir(root)
        .args(["query", query])
        .env("NO_COLOR", "1")
        .output()
        .expect("run pmat query")
}

/// Run a query that must succeed: no panic, exit 0. Returns stdout.
fn query_ok(root: &Path, query: &str) -> String {
    let out = pmat_query(root, query);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !stderr.contains("panicked"),
        "pmat query {query} panicked: {stderr}"
    );
    assert!(out.status.success(), "pmat query {query} failed: {stderr}");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// After the drop, `gamma_fn` comes from `src/c.rs`, `alpha_fn` from `src/a.rs`,
/// and `beta_fn` (its file dropped) is not returned. Run twice: each run reads
/// what the previous run left on disk.
fn assert_b_dropped(root: &Path) {
    for _run in 0..2 {
        let gamma = query_ok(root, "gamma_fn");
        assert!(gamma.contains("src/c.rs"), "gamma_fn lost: {gamma}");
        assert!(!gamma.contains("src/b.rs"), "gamma_fn: {gamma}");
        let alpha = query_ok(root, "alpha_fn");
        assert!(alpha.contains("src/a.rs"), "alpha_fn lost: {alpha}");
        let beta = query_ok(root, "beta_fn");
        assert!(
            !beta.contains("src/b.rs"),
            "dropped beta_fn returned: {beta}"
        );
        assert!(!beta.contains("gamma_fn"), "beta_fn returned gamma: {beta}");
    }
}

fn build(root: &Path) {
    query_ok(root, "alpha_fn");
    assert!(
        root.join(".pmat").exists(),
        "the first query must persist an index"
    );
}

#[test]
fn file_grown_past_the_limit_is_dropped_on_query() {
    let dir = tempfile::tempdir().expect("tempdir");
    let src = project(dir.path());
    build(dir.path());

    write_bytes(
        &src.join("b.rs"),
        &sized_text("pub fn beta_fn() -> u32 { 2 }", ONE_MIB + 1),
    );
    assert_b_dropped(dir.path());
}

#[test]
fn file_gaining_a_nul_byte_is_dropped_on_query() {
    let dir = tempfile::tempdir().expect("tempdir");
    let src = project(dir.path());
    build(dir.path());

    write_bytes(
        &src.join("b.rs"),
        &with_nul_at("pub fn beta_fn() -> u32 { 2 }", 100),
    );
    assert_b_dropped(dir.path());
}

#[test]
fn deleted_file_is_dropped_on_query() {
    let dir = tempfile::tempdir().expect("tempdir");
    let src = project(dir.path());
    build(dir.path());

    fs::remove_file(src.join("b.rs")).expect("delete b.rs");
    assert_b_dropped(dir.path());
}
