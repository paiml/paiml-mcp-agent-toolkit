//! Which files and items of a Rust project are production code.

use std::fs;
use std::path::{Path, PathBuf};
use syn::{Attribute, Pat};

pub(super) fn collect_prod_rs(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && !is_ignored_dir(&path) {
            collect_prod_rs(&path, out);
        } else if is_prod_rs_file(&path) {
            out.push(path);
        }
    }
}

fn is_ignored_dir(path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    matches!(
        name,
        ".git" | "target" | "tests" | "benches" | "examples" | "fixtures" | ".pmat"
    )
}

pub(super) fn is_prod_rs_file(path: &Path) -> bool {
    if path.extension().and_then(|e| e.to_str()) != Some("rs") {
        return false;
    }
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    !name.ends_with("_tests.rs")
        && !name.ends_with("_test.rs")
        && !name.starts_with("tests_")
        && name != "tests.rs"
}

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

pub(super) fn find_line_for_needle(source: &str, needle: &str) -> usize {
    source
        .lines()
        .enumerate()
        .find(|(_, line)| line.contains(needle))
        .map_or(1, |(idx, _)| idx + 1)
}

pub(super) fn pat_binding_name(pat: &Pat) -> Option<String> {
    match pat {
        Pat::Ident(ident) => Some(ident.ident.to_string()),
        Pat::Type(pt) => pat_binding_name(&pt.pat),
        _ => None,
    }
}
