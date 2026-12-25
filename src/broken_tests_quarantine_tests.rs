//! No item may hide behind the cfg `pmat_broken_tests` (#1023).
//!
//! No build sets it, so what is behind it is never compiled. 47 modules with tests that
//! never ran were deleted on 2026-12-25. A test that does not compile is repaired or deleted.

use std::path::Path;

const MARKER: &str = "pmat_broken_tests";

/// The lines of `source` that are attributes with the marker. A comment may name it.
fn quarantined(source: &str) -> Vec<usize> {
    let lines = source.lines().enumerate();
    let is_site = |l: &str| l.trim_start().starts_with("#[") && l.contains(MARKER);
    lines
        .filter(|(_, l)| is_site(l))
        .map(|(n, _)| n + 1)
        .collect()
}

#[test]
fn a_quarantined_item_is_found_and_a_comment_is_not() {
    let source = format!("// {MARKER}\n#[cfg(all(test, {MARKER}))]\nmod t;\n");
    assert_eq!(quarantined(&source), [2]);
}

#[test]
fn nothing_is_quarantined() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let (mut files, mut sites) = (0, Vec::new());
    for entry in walkdir::WalkDir::new(src) {
        let path = entry.expect("read src").into_path();
        if path.extension().is_some_and(|e| e == "rs") {
            files += 1;
            let source = std::fs::read_to_string(&path).expect("read");
            sites.extend(
                quarantined(&source)
                    .into_iter()
                    .map(|n| format!("{}:{n}", path.display())),
            );
        }
    }
    assert!(files > 1000, "only {files} files read");
    assert!(sites.is_empty(), "never compiled: {sites:?}");
}
