//! The smallest package that pmat takes for a Rust project.

use std::fs;
use std::path::Path;

/// Writes `Cargo.toml` for a package `name`, and `library` as its only source.
pub(crate) fn write_min_project_files(root: &Path, name: &str, library: &str) {
    let manifest =
        format!("[package]\nname = \"{name}\"\nversion = \"0.0.1\"\nedition = \"2021\"\n");
    fs::write(root.join("Cargo.toml"), manifest).expect("write Cargo.toml");
    let src = root.join("src");
    fs::create_dir_all(&src).expect("mkdir src");
    fs::write(src.join("lib.rs"), library).expect("write lib.rs");
}
