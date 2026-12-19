//! Lazy shared directory snapshot (`ProjectSnapshot`) for `pmat comply` (#2525).
//!
//! Performs a single superset filesystem walk (skipping `target/`, `.git/`,
//! `node_modules/`, and `.pmat-cache/`) and exposes deterministic, filtered
//! path views so compliance check groups do not repeat redundant walks.

use std::path::{Path, PathBuf};
use walkdir::{DirEntry, WalkDir};

/// Single-pass superset file index for a project root.
#[derive(Debug, Clone, Default)]
pub(crate) struct ProjectSnapshot {
    root: PathBuf,
    rust_files: Vec<PathBuf>,
    toml_files: Vec<PathBuf>,
    workflow_files: Vec<PathBuf>,
    wasm_files: Vec<PathBuf>,
}

fn should_descend(entry: &DirEntry) -> bool {
    if entry.depth() == 0 {
        return true;
    }
    if !entry.file_type().is_dir() {
        return true;
    }
    let name = entry.file_name().to_str().unwrap_or("");
    !matches!(
        name,
        "target" | ".git" | "node_modules" | ".pmat-cache" | "dist" | "build"
    )
}

fn is_workflow_path(root: &Path, path: &Path) -> bool {
    let Ok(rel) = path.strip_prefix(root) else {
        return false;
    };
    let s = rel.to_string_lossy();
    (s.starts_with(".github/workflows/") || s.starts_with(".github\\workflows\\"))
        && matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("yml" | "yaml")
        )
}

impl ProjectSnapshot {
    /// Walk `root` once and partition discovered files into deterministic sorted views.
    #[must_use]
    pub(crate) fn build(root: &Path) -> Self {
        let mut snap = Self {
            root: root.to_path_buf(),
            ..Self::default()
        };
        if !root.exists() {
            return snap;
        }
        let walker = WalkDir::new(root).into_iter().filter_entry(should_descend);
        for entry in walker.flatten() {
            if !entry.file_type().is_file() {
                continue;
            }
            snap.classify_file(entry.into_path());
        }
        snap.rust_files.sort();
        snap.toml_files.sort();
        snap.workflow_files.sort();
        snap.wasm_files.sort();
        snap
    }

    fn classify_file(&mut self, path: PathBuf) {
        if is_workflow_path(&self.root, &path) {
            self.workflow_files.push(path);
            return;
        }
        match path.extension().and_then(|e| e.to_str()) {
            Some("rs") => self.rust_files.push(path),
            Some("toml") => self.toml_files.push(path),
            Some("wasm") => self.wasm_files.push(path),
            _ => {}
        }
    }

    /// Project root captured by this snapshot.
    #[must_use]
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    /// Sorted `.rs` files under `root` (excluding `target/`, `.git/`, `node_modules/`).
    #[must_use]
    pub(crate) fn rust_files(&self) -> &[PathBuf] {
        &self.rust_files
    }

    /// Sorted `.toml` files under `root`.
    #[must_use]
    pub(crate) fn toml_files(&self) -> &[PathBuf] {
        &self.toml_files
    }

    /// Sorted `.github/workflows/*.{yml,yaml}` files under `root`.
    #[must_use]
    pub(crate) fn workflow_files(&self) -> &[PathBuf] {
        &self.workflow_files
    }

    /// Sorted `.wasm` files under `root`.
    #[must_use]
    pub(crate) fn wasm_files(&self) -> &[PathBuf] {
        &self.wasm_files
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_partitions_files_and_skips_build_dirs() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path().join("src")).expect("mkdir src");
        std::fs::create_dir_all(dir.path().join("target/debug")).expect("mkdir target");
        std::fs::create_dir_all(dir.path().join(".github/workflows")).expect("mkdir wf");
        std::fs::write(dir.path().join("Cargo.toml"), "[package]\nname = \"x\"\n").expect("toml");
        std::fs::write(dir.path().join("src/lib.rs"), "pub fn f() {}\n").expect("rs");
        std::fs::write(dir.path().join("target/debug/gen.rs"), "// skip").expect("target rs");
        std::fs::write(dir.path().join(".github/workflows/ci.yml"), "name: CI\n").expect("wf");
        std::fs::write(dir.path().join("app.wasm"), b"\0asm").expect("wasm");

        let snap = ProjectSnapshot::build(dir.path());
        assert_eq!(snap.root(), dir.path());
        assert_eq!(snap.rust_files().len(), 1);
        assert!(snap.rust_files()[0].ends_with("src/lib.rs"));
        assert_eq!(snap.toml_files().len(), 1);
        assert_eq!(snap.workflow_files().len(), 1);
        assert_eq!(snap.wasm_files().len(), 1);
    }

    #[test]
    fn snapshot_on_missing_root_is_empty() {
        let dir = tempfile::tempdir().expect("tempdir");
        let missing = dir.path().join("does-not-exist");
        let snap = ProjectSnapshot::build(&missing);
        assert!(snap.rust_files().is_empty());
        assert!(snap.toml_files().is_empty());
        assert!(snap.workflow_files().is_empty());
        assert!(snap.wasm_files().is_empty());
    }
}
