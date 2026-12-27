//! A planted project, analysed for real: each `dead_` item has to be found, no `live_` item may be.

use super::super::{AccurateDeadCodeReport, CargoDeadCodeAnalyzer};
use std::path::Path;
use std::time::Duration;

const MANIFEST: &str = r#"
[package]
name = "my-planted"
version = "0.1.0"
edition = "2021"
description = "Two\nlines and a `tick`."
[workspace]
[dependencies]
tracing = { path = "tracing" }
[features]
extra = []
off = []
"#;

const LIBRARY: &str = r#"#![allow(dead_code)]
//! Library root.
pub mod a;
pub mod shared;
#[cfg(feature = "off")]
pub mod gated;
mod inc { include!("inc/code.rs"); }
pub use a::dead_reexported;
pub use inc::dead_included;
#[macro_export]
macro_rules! via { () => { $crate::a::live_by_macro() } }
#[macro_export]
macro_rules! a { () => { 1 } }
#[no_mangle]
pub extern "C" fn live_ffi() {}
pub const TEXT: &str = include_str!("../README.txt");
include!(concat!(env!("OUT_DIR"), "/generated.rs"));
"#;

const MODULE: &str = r#"pub fn live_by_bin() { live_private() }
fn live_private() {}
pub fn dead_public() { dead_chain() }
fn dead_chain() {}
pub fn dead_reexported() {}
pub fn live_by_macro() {}
#[tracing::instrument(fields(x = live_in_attribute()))]
pub fn dead_behind_attribute() {}
pub fn live_in_attribute() {}
#[cfg(feature = "extra")]
pub fn live_caller_extra() { live_needs_extra() }
pub fn live_needs_extra() {}
#[cfg(feature = "off")]
pub fn dead_behind_feature() {}
pub struct LiveS { pub live_read: u8, pub dead_field: u8 }
impl LiveS {
    pub fn live_new() -> Self { Self { live_read: 1, dead_field: 2 } }
    pub fn dead_method(&self) {}
}
impl std::fmt::Display for LiveS {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { write!(f, "{}", self.live_read) }
}
pub fn dead_only_tests() {}
pub fn live_by_example() {}
pub enum LiveE { LiveV, DeadV }
pub fn live_on_windows() { live_below_windows() }
fn live_below_windows() {}
#[cfg(windows)]
pub fn live_windows() { live_on_windows() }
#[cfg(test)]
mod tests { #[test] fn t() { super::dead_only_tests(); } fn dead_test_helper() {} }
"#;

const PROGRAM: &str = r#"//! Doc.
#![allow(unused)]
mod shared;
mod tool { pub mod deep; }
use my_planted::a::{LiveE, LiveS};
fn main() -> Result<(), String> {
    my_planted::a::live_by_bin();
    my_planted::via!();
    println!("{}{}{}", LiveS::live_new(), my_planted::TEXT, my_planted::a!());
    if let LiveE::LiveV = LiveE::LiveV {}
    #[cfg(feature = "extra")]
    my_planted::a::live_caller_extra();
    #[cfg(windows)]
    my_planted::a::live_windows();
    crate::shared::live_in_program();
    tool::deep::live_deep();
    crate::say!();
    return Ok(());
}
#[macro_export]
macro_rules! say { () => { my_planted::live_generated() } }
fn dead_in_main() {} // last line
"#;

/// An attribute macro that writes the function out again, as the real one does.
const TRACING: &str = r#"
extern crate proc_macro;
use proc_macro::TokenStream;
#[proc_macro_attribute]
pub fn instrument(_: TokenStream, item: TokenStream) -> TokenStream {
    item.to_string().parse().expect("the same code")
}
"#;
const TRACING_MANIFEST: &str = "[package]\nname = \"tracing\"\nversion = \"0.1.0\"\n\
    edition = \"2021\"\n[lib]\nproc-macro = true\n";

const FILES: [(&str, &str); 16] = [
    ("tracing/Cargo.toml", TRACING_MANIFEST),
    ("tracing/src/lib.rs", TRACING),
    ("Cargo.toml", MANIFEST),
    ("README.txt", "text"),
    ("src/lib.rs", LIBRARY),
    ("src/a.rs", MODULE),
    (
        "src/gated.rs",
        "#[macro_export]\nmacro_rules! gated { () => {} }\n",
    ),
    (
        "src/inc/code.rs",
        "pub fn dead_included() {}\npub mod beside;\n",
    ),
    (
        "src/inc/beside.rs",
        "pub fn dead_beside() { crate::a::live_by_bin() }\n",
    ),
    (
        "src/shared.rs",
        "pub fn live_in_program() { crate::shared::live_nested() }\npub fn live_nested() {}\n\
         pub fn dead_in_both() {}\n",
    ),
    ("src/main.rs", PROGRAM),
    (
        "src/tool/deep.rs",
        "pub fn live_deep() { use crate::tool::deep::live_deeper as d; d() }\n\
         pub fn live_deeper() {}\npub fn dead_deep() {}\n",
    ),
    ("src/bin/two.rs", "fn main() { println!(\"two\"); }\n"),
    (
        "examples/ex.rs",
        "mod common { pub fn live_c() {}\n pub fn dead_c() {} }\n\
         fn main() { my_planted::a::live_by_example(); common::live_c() }\n",
    ),
    (
        "tests/it.rs",
        "#[test] fn it() { my_planted::a::dead_only_tests(); }\n\
         #[test] fn program() { assert!(!env!(\"CARGO_BIN_EXE_two\").is_empty()); }\n",
    ),
    (
        "build.rs",
        "fn main() {\n    let out = std::env::var(\"OUT_DIR\").expect(\"set\");\n    \
         let code = \"pub fn live_generated() {}\\npub fn live_unused_generated() {}\\n\";\n    \
         std::fs::write(format!(\"{out}/generated.rs\"), code).expect(\"written\");\n}\n",
    ),
];

fn plant(folder: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let file = folder.join(name);
        let parent = file.parent().expect("a file has a folder");
        std::fs::create_dir_all(parent).expect("create the folder");
        std::fs::write(file, text).expect("write the file");
    }
}

async fn analyse(folder: &Path) -> AccurateDeadCodeReport {
    CargoDeadCodeAnalyzer::new(folder)
        .without_cache()
        .with_timeout(Duration::from_secs(600))
        .analyze()
        .await
        .expect("the analysis runs")
}

/// The names of the dead items, sorted. One that only tests use has a `*`.
fn dead_names(report: &AccurateDeadCodeReport) -> Vec<String> {
    let files = report.files_with_dead_code.iter();
    let items = files.flat_map(|file| &file.dead_items);
    let mark = |only_tests: bool| if only_tests { "*" } else { "" };
    let mut names: Vec<String> = items
        .map(|item| format!("{}{}", item.name, mark(item.only_tests)))
        .collect();
    names.sort();
    names
}

fn detail(report: &AccurateDeadCodeReport) -> &str {
    let scan = report.compiler_scan.as_ref();
    &scan.expect("the report describes the scan").detail
}

#[cfg(unix)]
#[tokio::test]
async fn every_planted_dead_item_is_found_and_no_live_one() {
    let temp = tempfile::tempdir().expect("a folder");
    plant(temp.path(), &FILES);
    let report = analyse(temp.path()).await;
    let expected = [
        "DeadV",
        "dead_behind_attribute",
        "dead_behind_feature",
        "dead_beside",
        "dead_c",
        "dead_chain",
        "dead_deep",
        "dead_field",
        "dead_in_both",
        "dead_in_main",
        "dead_included",
        "dead_method",
        "dead_only_tests*",
        "dead_public",
        "dead_reexported",
    ];
    assert_eq!(dead_names(&report), expected, "{}", detail(&report));
    let scan = report.compiler_scan.as_ref().expect("a scan");
    assert_eq!(
        scan.uncertain,
        [
            "src/a.rs:9 live_in_attribute",
            "src/a.rs:26 live_on_windows",
            "src/a.rs:27 live_below_windows"
        ]
    );
    assert!(scan.detail.contains("all features"), "{}", scan.detail);
    assert!(!scan.detail.contains("Not measured"), "{}", scan.detail);
}

#[cfg(unix)]
#[tokio::test]
async fn a_listed_item_is_public_and_all_that_it_uses() {
    let temp = tempfile::tempdir().expect("a folder");
    plant(
        temp.path(),
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[workspace]\n",
            ),
            (
                "src/lib.rs",
                "pub fn kept() { below() }\nfn below() {}\npub fn gone() {}\n",
            ),
            ("src/main.rs", "fn main() {}\n"),
            (".pmat-gates.toml", "[dead_code]\npublic_api = [\"kept\"]\n"),
        ],
    );
    assert_eq!(dead_names(&analyse(temp.path()).await), ["gone"]);
}

#[cfg(unix)]
#[tokio::test]
async fn a_library_without_a_program_keeps_its_public_items_and_says_so() {
    let temp = tempfile::tempdir().expect("a folder");
    plant(
        temp.path(),
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[workspace]\n",
            ),
            (
                "src/lib.rs",
                "pub fn kept() {}\nfn gone() {}\nmod m { pub fn hidden() {} }\n",
            ),
        ],
    );
    let report = analyse(temp.path()).await;
    assert_eq!(dead_names(&report), ["gone", "hidden"]);
    let detail = detail(&report);
    assert!(detail.contains("Public items count as used"), "{detail}");
}

/// Edition 2015 paths start at the root of the crate, so they lead nowhere in the copy.
#[cfg(unix)]
#[tokio::test]
async fn a_package_that_cannot_be_copied_is_read_target_by_target_and_says_why() {
    let temp = tempfile::tempdir().expect("a folder");
    plant(
        temp.path(),
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"2015\"\n[workspace]\n",
            ),
            (
                "src/main.rs",
                "mod m;\nfn f() {}\nfn gone() {}\nfn main() { m::g() }\n",
            ),
            ("src/m.rs", "use f;\npub fn g() { f() }\n"),
        ],
    );
    let report = analyse(temp.path()).await;
    assert_eq!(dead_names(&report), ["gone"]);
    let detail = detail(&report);
    assert!(
        detail.contains("could not be read as one program"),
        "{detail}"
    );
    assert!(detail.contains("src/m.rs:1"), "{detail}");
}
