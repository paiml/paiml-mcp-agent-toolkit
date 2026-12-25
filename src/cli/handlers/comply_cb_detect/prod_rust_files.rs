#![cfg_attr(coverage_nightly, coverage(off))]
//! The production Rust files of a project, and which items in them are tests. Shared by the detectors that parse files.

use super::types::CbPatternViolation;
use std::fs;
use std::path::{Path, PathBuf};
use syn::Attribute;

/// Run `detector(relative path, source)` on every production Rust file under `src/`, or under the project when there is no `src/`.
pub(super) fn scan_prod_rust_files<F>(project_path: &Path, detector: F) -> Vec<CbPatternViolation>
where
    F: Fn(&str, &str) -> Vec<CbPatternViolation> + Sync,
{
    use rayon::prelude::*;
    let src_dir = project_path.join("src");
    let root = if src_dir.is_dir() { &src_dir } else { project_path };
    let mut files = Vec::new();
    collect_prod_rust_files(root, &mut files);
    files.sort();
    files
        .par_iter()
        .flat_map(|path| {
            let Ok(content) = fs::read_to_string(path) else {
                return Vec::new();
            };
            let relative = path.strip_prefix(project_path).unwrap_or(path);
            detector(&relative.to_string_lossy(), &content)
        })
        .collect()
}

fn collect_prod_rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && !is_skipped_dir(&path) {
            collect_prod_rust_files(&path, out);
        } else if is_prod_rust_file(&path) {
            out.push(path);
        }
    }
}

fn is_skipped_dir(path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    matches!(
        name,
        ".git"
            | "target"
            | "tests"
            | "benches"
            | "examples"
            | "fixtures"
            | "node_modules"
            | ".pmat"
    )
}

fn is_prod_rust_file(path: &Path) -> bool {
    if path.extension().and_then(|e| e.to_str()) != Some("rs") {
        return false;
    }
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    !name.ends_with("_tests.rs")
        && !name.ends_with("_test.rs")
        && !name.starts_with("tests_")
        && name != "tests.rs"
}

/// `#[test]`, or a `#[cfg(…)]` that names `test` at its first level.
pub(super) fn has_test_attr(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| {
        if attr.path().is_ident("test") {
            return true;
        }
        if attr.path().is_ident("cfg") {
            let mut found = false;
            let _ = attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("test") {
                    found = true;
                }
                Ok(())
            });
            return found;
        }
        false
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_production_files_are_scanned_with_paths_relative_to_the_project() {
        let dir = tempfile::tempdir().unwrap();
        for file in [
            "src/a.rs",
            "src/deep/b.rs",
            "src/a_tests.rs",
            "src/a_test.rs",
            "src/tests.rs",
            "src/tests_x.rs",
            "src/tests/c.rs",
            "src/node_modules/d.rs",
            "src/fixtures/e.rs",
            "src/readme.md",
            "outside.rs",
        ] {
            let path = dir.path().join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "").unwrap();
        }
        let seen = std::sync::Mutex::new(Vec::new());
        scan_prod_rust_files(dir.path(), |file, _| {
            seen.lock().unwrap().push(file.replace('\\', "/"));
            Vec::new()
        });
        let mut seen = seen.into_inner().unwrap();
        seen.sort();
        assert_eq!(seen, ["src/a.rs", "src/deep/b.rs"]);
    }

    #[test]
    fn test_attributes_are_recognised() {
        let file = syn::parse_file(
            "#[test] fn a() {} #[cfg(test)] mod b {} #[cfg(unix)] fn c() {} #[inline] fn d() {}",
        )
        .unwrap();
        let found: Vec<bool> = file
            .items
            .iter()
            .map(|item| match item {
                syn::Item::Fn(f) => has_test_attr(&f.attrs),
                syn::Item::Mod(m) => has_test_attr(&m.attrs),
                _ => unreachable!("only functions and modules"),
            })
            .collect();
        assert_eq!(found, [true, true, false, false]);
    }
}
