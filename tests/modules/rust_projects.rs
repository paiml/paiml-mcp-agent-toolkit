//! Rust packages for the scorer tests.

#[path = "../../src/test_support/cargo.rs"]
mod cargo;

pub(super) use cargo::{write_crate, write_rust_project};
use std::path::PathBuf;
use tempfile::TempDir;

const MANIFEST: &str = "[package]
name = \"test-project\"
version = \"0.1.0\"
edition = \"2021\"

[dependencies]
";

const HELLO_WORLD: &str = "
fn main() {
    println!(\"Hello, world!\");
}
";

/// A package that prints a greeting. `more` is added to its program.
pub(super) fn hello_world_project(more: &str) -> TempDir {
    write_rust_project(MANIFEST, &format!("{HELLO_WORLD}{more}"))
}

/// A library. `more` is added to its manifest, behind `[dependencies]`.
pub(super) fn library_project(more: &str, lib_rs: &str) -> TempDir {
    let project = write_rust_project(&format!("{MANIFEST}{more}"), "");
    std::fs::remove_file(project.path().join("src/main.rs")).expect("no program");
    std::fs::write(project.path().join("src/lib.rs"), lib_rs).expect("write lib.rs");
    project
}

/// A folder of this repository that the published crate leaves out, and `document` in it.
///
/// `None` has exactly ONE cause: the published crate excludes `folder` while shipping `tests/`,
/// so a consumer running `cargo test` on the crates.io tarball has the tests but not the
/// document. That is not drift and not something a suite can measure, so it says so and stops.
///
/// Everything else PANICS. If `folder` is present, which it is in every source checkout and
/// every CI job, then a missing or renamed document is drift, and #1228 is the record of what
/// happens when that reads as "ok": five green tests, 0.00s, asserting nothing, while the
/// document they guard drifted 60 commands.
pub(super) fn unshipped_document(folder: &str, document: &str) -> Option<String> {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(folder);
    if !folder.is_dir() {
        eprintln!(
            "NOT-SHIPPED: {} is absent, so this is the packaged crate rather than a source \
             checkout; {document} was never included. Nothing to compare.",
            folder.display()
        );
        return None;
    }
    let path = folder.join(document);
    Some(std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "{document} not found at {} ({e}), but its folder exists, so this is a source \
             checkout and the document has been moved, renamed or deleted. That is drift; it \
             must fail rather than skip (#1228).",
            path.display()
        )
    }))
}
