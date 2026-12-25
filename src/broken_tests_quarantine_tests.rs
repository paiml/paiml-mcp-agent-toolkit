//! #1023, #2730: no code hides behind a cfg that no build sets.
//!
//! 75 files sat behind the cfg `pmat_broken_tests`. No build compiled them, so nobody saw
//! that they had rotted. They are deleted. The compiler refuses the cfg now, because it is
//! unknown, but it only reads what a run compiles: not test code in a run without tests,
//! and nothing inside a feature that is switched off. This test reads the source instead.

use proc_macro2::{TokenStream, TokenTree};
use std::path::{Path, PathBuf};

const MARKER: &str = "pmat_broken_tests";

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

fn has_marker(tokens: TokenStream) -> bool {
    tokens.into_iter().any(|token| match token {
        TokenTree::Group(group) => has_marker(group.stream()),
        // `r#name` is the same name to the compiler.
        TokenTree::Ident(ident) => ident.to_string().trim_start_matches("r#") == MARKER,
        TokenTree::Punct(_) | TokenTree::Literal(_) => false,
    })
}

/// Comments and strings may name the cfg, code may not. A file that names it and cannot be
/// read as Rust counts as code, so that it is looked at.
fn hides_code(source: &str) -> bool {
    source.contains(MARKER) && source.parse::<TokenStream>().map_or(true, has_marker)
}

#[test]
fn no_code_hides_behind_the_cfg() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    for dir in ["src", "tests", "examples", "benches", "crates", "fuzz"] {
        rust_files(&root.join(dir), &mut files);
    }
    assert!(files.len() > 1_000, "only {} files read", files.len());

    let hidden: Vec<_> = files
        .iter()
        .filter(|f| hides_code(&std::fs::read_to_string(f).expect("a readable source file")))
        .collect();
    assert!(
        hidden.is_empty(),
        "no build sets the cfg `{MARKER}`, so this code is never compiled: {hidden:?}. \
         Repair it or delete it."
    );
}

#[test]
fn the_cfg_is_found_in_every_form() {
    for code in [
        "#[cfg(all(test, M))]\nmod a;",
        "#[cfg(\n    all(\n        test,\n        M\n    )\n)]\nmod a;",
        "#![cfg(M)]",
        "fn a() {} #[cfg(M)] fn b() {}",
        "#[cfg_attr(M, ignore)] fn a() {}",
        "#[cfg(feature = \"off\")] mod a { #[cfg(M)] fn b() {} }",
        "fn a() -> bool { cfg!(M) }",
        "macro_rules! m { () => { #[cfg(M)] fn a() {} } }",
        "#[cfg(M)] fn a() {",
        "#[cfg(r#M)]\nmod a;",
        "#[cfg(all(test, r#M))] fn a() {}",
    ] {
        assert!(hides_code(&code.replace('M', MARKER)), "missed: {code}");
    }
}

#[test]
fn a_mention_is_no_code() {
    for text in [
        "// #[cfg(M)]\nfn a() {}",
        "//! gated behind `#[cfg(all(test, M))]`",
        "/* #[cfg(M)] */ fn a() {}",
        "const A: &str = \"#[cfg(M)]\";",
        "const A: &str = r#\"\n#[cfg(M)]\nmod a;\n\"#;",
        "#[cfg(M_2)] fn a() {}",
    ] {
        assert!(!hides_code(&text.replace('M', MARKER)), "wrong: {text}");
    }
}
