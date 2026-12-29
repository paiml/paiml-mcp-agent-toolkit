//! Rust packages for a test. The tests in `tests/` compile this file too.

use std::path::{Path, PathBuf};

/// Write the package `name` with `lib_rs` as its library. The path of the library comes back.
pub(crate) fn write_crate(dir: &Path, name: &str, lib_rs: &str) -> PathBuf {
    std::fs::create_dir_all(dir.join("src")).expect("mkdir src");
    std::fs::write(
        dir.join("Cargo.toml"),
        format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
    )
    .expect("write Cargo.toml");
    let lib = dir.join("src").join("lib.rs");
    std::fs::write(&lib, lib_rs).expect("write lib.rs");
    lib
}

/// A package with `manifest` and with `main_rs` as its program.
pub(crate) fn write_rust_project(manifest: &str, main_rs: &str) -> tempfile::TempDir {
    let project = tempfile::TempDir::new().expect("tempdir");
    std::fs::create_dir_all(project.path().join("src")).expect("mkdir src");
    std::fs::write(project.path().join("src/main.rs"), main_rs).expect("write main.rs");
    std::fs::write(project.path().join("Cargo.toml"), manifest).expect("write Cargo.toml");
    project
}
