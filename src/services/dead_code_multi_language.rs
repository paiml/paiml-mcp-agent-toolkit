//! Dead code in every language but Rust, which the compiler judges.
//!
//! The reference graph over the syntax trees (`reference_graph`) does the work. This module
//! picks the language and holds the result.

#![cfg_attr(coverage_nightly, coverage(off))]
use anyhow::Result;
use std::path::Path;
use tracing::{debug, info};
use walkdir::WalkDir;

/// Dead code analysis result
#[derive(Debug, Clone, PartialEq)]
pub struct DeadCodeResult {
    pub language: String,
    pub dead_functions: Vec<DeadFunction>,
    pub total_functions: usize,
    /// Source files the strategy actually walked (#720).
    ///
    /// The caller used to report `total_functions.max(1)` as its file count, so a
    /// 2-file Python fixture with 4 functions printed "Files Analyzed | 4" while
    /// the summary beside it correctly said 2. Every strategy already has the
    /// file list in hand, so this is the count of that list -- never a function
    /// count, and never `.max(1)` inventing a file for an empty project.
    pub total_files: usize,
    pub dead_code_percentage: f64,
    /// Whether the analysed target is a LIBRARY, and hence whether its exported
    /// items were treated as reachability roots rather than as dead code.
    ///
    /// A library's public API is un-called by construction — its callers are
    /// outside the tree — so an engine that has only "nothing calls it" to go on
    /// reports the whole API as dead. This records which way the question was
    /// answered, INCLUDING when it could not be answered, because the reader has
    /// to know whether an un-called export was kept or listed. See
    /// [`LibraryTarget`].
    pub library_target: LibraryTarget,
    /// How many exported definitions `library_target` turned into reachability
    /// roots. Always `0` unless the verdict is
    /// [`LibraryTarget::Library`] — an undetermined verdict seeds nothing, which
    /// is the fact the disclosure exists to convey.
    pub exported_roots: usize,
    /// `file:line name: reason` of each item that looks dead, but that something may use which
    /// the analysis cannot see. It is not in the list of dead items.
    pub uncertain: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
/// Dead function.
pub struct DeadFunction {
    pub name: String,
    pub file: String,
    pub line: usize,
    pub reason: String,
    pub is_class: bool,
    /// Is it in a test? `None` where the analyzer does not know.
    pub in_test: Option<bool>,
    /// The lines from the first to the last one, where the analyzer knows them.
    pub lines: Option<usize>,
}

/// What the analyzer could decide about the analysed target being a LIBRARY,
/// and hence about whether its exported items are entry points.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LibraryTarget {
    /// A library, on the evidence named. Its exported items were enumerated and
    /// seeded as reachability roots, so an un-called export is not dead.
    Library { evidence: String },
    /// Not a library, on the evidence named: nothing here is reachable from
    /// outside the tree, so an un-called item is dead.
    NotLibrary { evidence: String },
    /// Could not be decided. Exports were NOT seeded as roots — so an un-called
    /// export IS listed as dead — and `reason` says why the analyzer could not
    /// tell one from the other. Stated rather than assumed: this is the case
    /// where a reader has to apply their own knowledge of the project, and they
    /// can only do that if the report admits the gap.
    Undetermined { reason: String },
}

impl LibraryTarget {
    /// The one-word verdict published in the report.
    pub fn verdict(&self) -> &'static str {
        match self {
            Self::Library { .. } => "library",
            Self::NotLibrary { .. } => "not-a-library",
            Self::Undetermined { .. } => "undetermined",
        }
    }

    /// The evidence behind the verdict, or — when undetermined — what could not
    /// be decided and why.
    pub fn detail(&self) -> &str {
        match self {
            Self::Library { evidence } | Self::NotLibrary { evidence } => evidence,
            Self::Undetermined { reason } => reason,
        }
    }
}

/// Languages with a dead-code strategy, and the extensions that identify them.
///
/// Used to answer "is there anything here I *can* analyse?" when the project's
/// dominant language has no strategy.
const DEAD_CODE_SUPPORTED_LANGUAGES: &[(&str, &[&str])] = &[
    ("c", &["c", "h"]),
    ("cpp", &["cpp", "cc", "cxx", "hpp", "hxx"]),
    ("python", &["py"]),
    ("lua", &["lua"]),
    ("go", &["go"]),
    ("typescript", &["ts", "tsx", "mts", "cts"]),
    ("javascript", &["js", "jsx", "mjs", "cjs"]),
];

/// Is there a file with one of these endings below `path`?
fn has_files(path: &Path, endings: &[&str]) -> bool {
    let files = WalkDir::new(path).max_depth(10).into_iter().flatten();
    let mut files = files.filter(|entry| entry.file_type().is_file());
    files.any(|entry| {
        let ending = entry.path().extension().and_then(|ending| ending.to_str());
        ending.is_some_and(|ending| endings.contains(&ending))
    })
}

/// The language that is measured: the dominant one, or one that is there and can be measured.
fn measured_language(path: &Path, dominant: &str) -> Result<&'static str> {
    if dominant == "rust" {
        anyhow::bail!("the compiler judges Rust: use `pmat analyze dead-code` on its package");
    }
    let mut languages = DEAD_CODE_SUPPORTED_LANGUAGES.iter();
    if let Some((name, _)) = languages.find(|(name, _)| *name == dominant) {
        return Ok(name);
    }
    let mut languages = DEAD_CODE_SUPPORTED_LANGUAGES.iter();
    if let Some((name, _)) = languages.find(|(_, endings)| has_files(path, endings)) {
        debug!("{dominant} cannot be measured; falling back to {name}");
        return Ok(name);
    }
    let supported = DEAD_CODE_SUPPORTED_LANGUAGES.iter().map(|(name, _)| *name);
    let supported: Vec<&str> = supported.collect();
    anyhow::bail!(
        "Dead code analysis not supported for language: {dominant}, and no {} source files were found under {}",
        supported.join(", "),
        path.display()
    )
}

/// Analyze dead code in the language of the project
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn analyze_dead_code_multi_language(path: &Path) -> Result<DeadCodeResult> {
    info!("Starting multi-language dead code analysis at: {:?}", path);

    // Without this check the answer was "not supported for language: unknown".
    if !path.exists() {
        return Err(anyhow::anyhow!("Path not found: {}", path.display()));
    }
    let detection =
        crate::services::enhanced_language_detection::detect_project_language_enhanced(path);
    let language = measured_language(path, &detection.language)?;
    read(language, path).ok_or_else(|| not_built(language))
}

#[cfg(any(
    feature = "python-ast",
    feature = "typescript-ast",
    feature = "go-ast",
    feature = "c-ast",
    feature = "lua-ast"
))]
fn read(language: &str, path: &Path) -> Option<DeadCodeResult> {
    crate::services::reference_graph::result::analyze(language, path)
}

#[cfg(not(any(
    feature = "python-ast",
    feature = "typescript-ast",
    feature = "go-ast",
    feature = "c-ast",
    feature = "lua-ast"
)))]
fn read(_language: &str, _path: &Path) -> Option<DeadCodeResult> {
    None
}

fn not_built(language: &str) -> anyhow::Error {
    let feature = match language {
        "javascript" => "typescript",
        language => language,
    };
    anyhow::anyhow!(
        "{language} was not measured: this pmat is built without the feature {feature}-ast"
    )
}

/// Dead functions as a percentage of defined ones, and `0.0` over no functions
/// at all rather than a division by zero.
///
pub(crate) fn dead_percentage_of(dead: usize, total: usize) -> f64 {
    if total > 0 {
        #[allow(clippy::cast_precision_loss)]
        {
            (dead as f64 / total as f64) * 100.0
        }
    } else {
        0.0
    }
}

#[cfg(test)]
mod dead_percentage_of_tests {
    use super::dead_percentage_of;

    #[test]
    fn one_dead_of_four_is_twenty_five_percent() {
        assert_eq!(dead_percentage_of(1, 4), 25.0);
    }

    #[test]
    fn three_dead_of_eight_is_thirty_seven_point_five_percent() {
        assert_eq!(dead_percentage_of(3, 8), 37.5);
    }

    #[test]
    fn zero_total_gives_zero() {
        assert_eq!(dead_percentage_of(0, 0), 0.0);
        assert_eq!(dead_percentage_of(5, 0), 0.0);
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
#[path = "dead_code_multi_language_library_tests.rs"]
mod library_tests;

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_c_dead_code_detection() {
        let temp = create_test_c_project();
        let result = analyze_dead_code_multi_language(temp.path()).unwrap();

        eprintln!("C dead code result: {:?}", result);
        eprintln!("Dead functions: {:?}", result.dead_functions);

        assert_eq!(result.language, "c");
        assert_eq!(
            result.total_functions, 3,
            "main, used_function and unused_function"
        );
        assert_eq!(
            result.dead_functions.len(),
            1,
            "Should find 1 dead function"
        );
        assert_eq!(result.dead_functions[0].name, "unused_function");
    }

    #[test]
    fn test_python_dead_code_detection() {
        let temp = create_test_python_project();
        let result = analyze_dead_code_multi_language(temp.path()).unwrap();

        assert_eq!(result.language, "python");
        let dead: Vec<_> = result.dead_functions.iter().map(|f| &f.name).collect();
        assert_eq!(dead, ["_unused_function"]);
    }

    /// #720: `total_files` must be a FILE count. The caller used to report
    /// `total_functions.max(1)` as its file count, so this 1-file / 3-function
    /// Python project printed "Files Analyzed | 3".
    #[test]
    fn test_total_files_is_a_file_count_not_a_function_count() {
        let temp = create_test_python_project();
        let result = analyze_dead_code_multi_language(temp.path()).unwrap();

        assert_eq!(
            result.total_files, 1,
            "one .py file was walked, but total_files reported {}",
            result.total_files
        );
        assert_eq!(
            result.total_functions, 3,
            "sanity: the fixture has 3 functions, `main` among them"
        );
        assert_ne!(
            result.total_files, result.total_functions,
            "a function count must never be reported as a file count"
        );
    }

    /// #720: two C files, two functions -- the two counts happen to be equal in
    /// the other fixture, so this one separates them in the opposite direction.
    #[test]
    fn test_total_files_counts_every_walked_file() {
        let temp = TempDir::new().unwrap();
        std::fs::write(
            temp.path().join("main.c"),
            "int main() { used_function(); return 0; }\n",
        )
        .unwrap();
        std::fs::write(temp.path().join("a.c"), "void used_function() {}\n").unwrap();
        std::fs::write(temp.path().join("b.c"), "void dead_one() {}\n").unwrap();

        let result = analyze_dead_code_multi_language(temp.path()).unwrap();

        assert_eq!(
            result.total_files, 3,
            "three .c files were walked, got {}",
            result.total_files
        );
    }

    /// A nonexistent path used to be reported as "not supported for language:
    /// unknown" — a language verdict for a path that was never read.
    #[test]
    fn test_missing_path_is_a_path_error_not_a_language_verdict() {
        let err = analyze_dead_code_multi_language(Path::new(
            "/does/not/exist/pmat-dead-code-missing-path",
        ))
        .expect_err("a missing path must be an error");
        let msg = err.to_string();
        assert!(msg.contains("Path not found"), "{msg}");
        assert!(
            !msg.contains("unknown"),
            "must not report a detected language for a path that does not exist: {msg}"
        );
    }

    /// One unsupported dominant language used to abort the whole run, even when
    /// every supported file under the path was analysable.
    #[test]
    fn test_unsupported_dominant_language_still_analyses_supported_files() {
        let temp = TempDir::new().unwrap();
        // Enough Java to win language detection...
        for i in 0..5 {
            std::fs::write(
                temp.path().join(format!("App{i}.java")),
                "class App { int f() { return 1; } }\n",
            )
            .unwrap();
        }
        // ...plus one analysable Python file.
        std::fs::write(
            temp.path().join("main.py"),
            "def main():\n    used()\n\ndef used():\n    pass\n\ndef dead_one():\n    pass\n",
        )
        .unwrap();

        let result = analyze_dead_code_multi_language(temp.path())
            .expect("supported files are present, so the run must not abort");
        assert_eq!(result.language, "python");
        assert!(
            result.dead_functions.iter().any(|d| d.name == "dead_one"),
            "the Python file must actually have been analysed: {result:?}"
        );
    }

    /// ...but a tree with nothing analysable in it must still say so.
    #[test]
    fn test_no_supported_files_still_errors() {
        let temp = TempDir::new().unwrap();
        std::fs::write(
            temp.path().join("App.java"),
            "class App { int f() { return 1; } }\n",
        )
        .unwrap();
        let err =
            analyze_dead_code_multi_language(temp.path()).expect_err("nothing analysable here");
        assert!(err.to_string().contains("no c, cpp, python, lua, go"));
    }

    #[cfg(all(feature = "typescript-ast", feature = "go-ast"))]
    #[test]
    fn test_scripts_and_go_are_measured() {
        let cases = [
            (
                "typescript",
                "package.json",
                "{\"private\": true}",
                "main.ts",
                "function used(): void {}\nfunction dead_one(): void {}\nused();\n",
            ),
            (
                "javascript",
                "package.json",
                "{\"private\": true}",
                "main.js",
                "function used() {}\nfunction dead_one() {}\nmodule.exports = used;\n",
            ),
            (
                "go",
                "go.mod",
                "module example.com/a\n",
                "main.go",
                "package main\n\nfunc main() { used() }\nfunc used() {}\nfunc dead_one() {}\n",
            ),
        ];
        for (language, manifest, about, file, source) in cases {
            let temp = TempDir::new().expect("a folder");
            std::fs::write(temp.path().join(manifest), about).expect("a manifest");
            std::fs::write(temp.path().join(file), source).expect("a source file");
            let result = analyze_dead_code_multi_language(temp.path()).expect(language);
            assert_eq!(result.language, language);
            let dead: Vec<&str> = result
                .dead_functions
                .iter()
                .map(|f| f.name.as_str())
                .collect();
            assert_eq!(dead, ["dead_one"], "{language}: {result:?}");
            let detail = result.library_target.detail();
            assert!(detail.contains(manifest), "{language}: {detail}");
        }
    }

    fn create_test_c_project() -> TempDir {
        let temp = TempDir::new().unwrap();
        std::fs::write(
            temp.path().join("main.c"),
            "int main() { used_function(); return 0; }\nvoid used_function() {}\nvoid unused_function() {}\n",
        ).unwrap();
        temp
    }

    fn create_test_python_project() -> TempDir {
        let temp = TempDir::new().unwrap();
        std::fs::write(
            temp.path().join("main.py"),
            "def main():\n    used_function()\n\ndef used_function():\n    pass\n\ndef _unused_function():\n    pass\n",
        ).unwrap();
        std::fs::write(
            temp.path().join("pyproject.toml"),
            "[project]\nname=\"test\"\n",
        )
        .unwrap();
        temp
    }
}
