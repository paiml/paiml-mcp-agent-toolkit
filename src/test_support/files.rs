//! Files that a test writes or reads.

use std::path::{Path, PathBuf};

/// Write `text` to the file `rel` below `root`, and create the folders above it.
pub(crate) fn write_file(root: &Path, rel: &str, text: &str) -> PathBuf {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("create the folder");
    std::fs::write(&path, text).expect("write the fixture");
    path
}

/// Write `text` to the file `name` in the work folder of `ticket`.
pub(crate) fn write_work_file(project: &Path, ticket: &str, name: &str, text: &str) {
    write_file(project, &format!(".pmat-work/{ticket}/{name}"), text);
}

/// The text of a file of this repository.
pub(crate) fn read_source(rel: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(rel);
    std::fs::read_to_string(&path)
        .map_err(|e| format!("{} must be readable: {e}", path.display()))
        .expect("a file of this repository")
}

/// Add every Rust file below `dir` to `out`.
pub(crate) fn rust_files_below(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files_below(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// A crate with `lib_rs`, and `test_rs` as its test.
pub(crate) fn write_crate_with_test(
    manifest: &str,
    lib_rs: &str,
    test_rs: &str,
) -> tempfile::TempDir {
    let project = tempfile::tempdir().expect("tempdir");
    write_file(project.path(), "Cargo.toml", manifest);
    write_file(project.path(), "src/lib.rs", lib_rs);
    write_file(project.path(), "tests/it.rs", test_rs);
    project
}

/// A folder with one file.
pub(crate) fn folder_with(name: &str, text: &str) -> tempfile::TempDir {
    let folder = tempfile::tempdir().expect("tempdir");
    write_file(folder.path(), name, text);
    folder
}
