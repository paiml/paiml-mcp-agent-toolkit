#![cfg_attr(coverage_nightly, coverage(off))]

//! The index walk's size and binary filter must hold on the incremental path
//! too: a file the full build skips is never indexed by `build_incremental`,
//! and a file that grows past the limit or gains a NUL byte is dropped.

use super::types::AgentContextIndex;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// One mebibyte: the largest file the index walk reads.
const ONE_MIB: usize = 1_048_576;

fn write_bytes(dir: &Path, name: &str, bytes: &[u8]) {
    fs::write(dir.join(name), bytes).expect("write fixture");
}

/// `first_line` followed by a line comment padded with `x` to exactly `total` bytes.
fn sized_text(first_line: &str, total: usize) -> Vec<u8> {
    let head = format!("{first_line}\n// ");
    assert!(head.len() <= total, "first line longer than the fixture");
    let mut bytes = head.into_bytes();
    bytes.resize(total - 1, b'x');
    bytes.push(b'\n');
    bytes
}

/// `first_line` followed by a comment whose byte at `offset` is NUL.
fn with_nul_at(first_line: &str, offset: usize) -> Vec<u8> {
    let head = format!("{first_line}\n// ");
    assert!(head.len() < offset, "first line longer than the NUL offset");
    let mut bytes = head.into_bytes();
    bytes.resize(offset, b'x');
    bytes.push(0);
    bytes.extend_from_slice(b"\n");
    bytes
}

/// Relative paths of every file the index holds.
fn indexed_files(idx: &AgentContextIndex) -> BTreeSet<String> {
    idx.manifest.file_checksums.keys().cloned().collect()
}

fn names(paths: &[&str]) -> BTreeSet<String> {
    paths.iter().map(|p| (*p).to_string()).collect()
}

fn has_function(idx: &AgentContextIndex, name: &str) -> bool {
    idx.functions.iter().any(|f| f.function_name == name)
}


#[test]
fn incremental_update_keeps_the_full_build_filter() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_bytes(dir.path(), "small.rs", b"pub fn small_fn() -> u32 { 1 }\n");
    write_bytes(
        dir.path(),
        "big.rs",
        &sized_text("pub fn big_fn() -> u32 { 2 }", ONE_MIB + 1),
    );
    write_bytes(
        dir.path(),
        "bin.rs",
        &with_nul_at("pub fn bin_fn() -> u32 { 3 }", 100),
    );

    let full = AgentContextIndex::build(dir.path()).expect("full build");
    assert_eq!(indexed_files(&full), names(&["small.rs"]));

    let incremental = AgentContextIndex::build_incremental(dir.path(), &full).expect("incremental");
    assert_eq!(indexed_files(&incremental), names(&["small.rs"]));
    assert!(has_function(&incremental, "small_fn"));
    assert!(!has_function(&incremental, "big_fn"));
    assert!(!has_function(&incremental, "bin_fn"));
}

#[test]
fn file_grown_past_the_limit_loses_its_functions() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_bytes(dir.path(), "small.rs", b"pub fn small_fn() -> u32 { 1 }\n");
    let full = AgentContextIndex::build(dir.path()).expect("full build");
    assert!(has_function(&full, "small_fn"));

    write_bytes(
        dir.path(),
        "small.rs",
        &sized_text("pub fn small_fn() -> u32 { 1 }", ONE_MIB + 1),
    );
    let incremental = AgentContextIndex::build_incremental(dir.path(), &full).expect("incremental");
    assert!(!has_function(&incremental, "small_fn"));
    assert!(indexed_files(&incremental).is_empty());
}

#[test]
fn file_gaining_a_nul_byte_loses_its_functions() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_bytes(dir.path(), "small.rs", b"pub fn small_fn() -> u32 { 1 }\n");
    let full = AgentContextIndex::build(dir.path()).expect("full build");
    assert!(has_function(&full, "small_fn"));

    write_bytes(
        dir.path(),
        "small.rs",
        &with_nul_at("pub fn small_fn() -> u32 { 1 }", 100),
    );
    let incremental = AgentContextIndex::build_incremental(dir.path(), &full).expect("incremental");
    assert!(!has_function(&incremental, "small_fn"));
    assert!(indexed_files(&incremental).is_empty());
}

#[test]
fn size_and_nul_boundaries_hold_on_incremental_update() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_bytes(
        dir.path(),
        "anchor.rs",
        b"pub fn anchor_fn() -> u32 { 0 }\n",
    );
    let full = AgentContextIndex::build(dir.path()).expect("full build");

    write_bytes(
        dir.path(),
        "exact.rs",
        &sized_text("pub fn exact_fn() -> u32 { 1 }", ONE_MIB),
    );
    write_bytes(
        dir.path(),
        "over.rs",
        &sized_text("pub fn over_fn() -> u32 { 2 }", ONE_MIB + 1),
    );
    write_bytes(
        dir.path(),
        "nul_8191.rs",
        &with_nul_at("pub fn nul8191_fn() -> u32 { 3 }", 8191),
    );
    write_bytes(
        dir.path(),
        "nul_8192.rs",
        &with_nul_at("pub fn nul8192_fn() -> u32 { 4 }", 8192),
    );

    let incremental = AgentContextIndex::build_incremental(dir.path(), &full).expect("incremental");
    assert_eq!(
        indexed_files(&incremental),
        names(&["anchor.rs", "exact.rs", "nul_8192.rs"]),
        "1 MiB is kept, 1 MiB + 1 is dropped, NUL at 8191 is dropped, NUL at 8192 is kept"
    );
    assert!(!has_function(&incremental, "over_fn"));
    assert!(!has_function(&incremental, "nul8191_fn"));
}

/// A project file the filter refuses must not be replaced by a same-named file
/// under the process current directory. `src/lib.rs` exists in the crate root
/// that `cargo test` runs from, so the fallback would read its first line.
#[test]
fn refused_project_file_takes_no_source_from_current_directory() {
    let dir = tempfile::tempdir().expect("tempdir");
    fs::create_dir_all(dir.path().join("src")).expect("create src");
    write_bytes(
        dir.path(),
        "src/lib.rs",
        b"pub fn refused_fn() -> u32 { 1 }\n",
    );
    let mut idx = AgentContextIndex::build(dir.path()).expect("full build");
    assert!(has_function(&idx, "refused_fn"));

    write_bytes(
        dir.path(),
        "src/lib.rs",
        &sized_text("pub fn refused_fn() -> u32 { 1 }", ONE_MIB + 1),
    );
    for f in &mut idx.functions {
        f.source.clear();
    }
    idx.db_path = None;

    idx.load_all_source();
    let refused = idx
        .functions
        .iter()
        .find(|f| f.function_name == "refused_fn")
        .expect("entry is still held");
    assert!(
        refused.source.is_empty(),
        "refused file took source from the current directory: {:?}",
        refused.source
    );
}
