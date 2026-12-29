//! Turns a report into the result of `pmat analyze dead-code`, with the rule that was applied.

use super::project::{Finding, Report};
use super::Kind;
use crate::services::dead_code_multi_language::{
    dead_percentage_of, DeadCodeResult, DeadFunction, LibraryTarget,
};
use std::path::Path;

/// What the languages call the same things.
struct Words {
    /// What would say who uses the code.
    manifests: &'static str,
    /// What becomes of an unused public function when nothing says so.
    unknown: &'static str,
    /// Where the language lists a public API.
    api: &'static str,
    /// Why a package counts as a library.
    library: &'static str,
    /// What that means for a program beside it.
    beside: &'static str,
    program: &'static str,
    /// What others may use, and so is not dead in a library.
    public: &'static str,
}

const DEAD: &str = "counts as dead";
const USED: &str = ", so there it counts as used";
const UNCERTAIN: &str = "counts as uncertain, unless `[dead_code] public_api` lists what others \
                         may use";

#[cfg(feature = "python-ast")]
const PYTHON: Words = Words {
    manifests: "pyproject.toml, setup.py or setup.cfg makes this code a package",
    unknown: DEAD,
    beside: USED,
    api: "`__all__` and no `__init__.py`",
    library: "makes a package without a command",
    program: "installs a command",
    public: "public name in it",
};

#[cfg(feature = "typescript-ast")]
const SCRIPT: Words = Words {
    manifests: "package.json makes this code a package",
    unknown: DEAD,
    beside: USED,
    api: "`[dead_code] public_api`",
    library: "makes a package that others can install",
    program: "belongs to a program",
    public: "exported name in it",
};

#[cfg(feature = "go-ast")]
const GO: Words = Words {
    manifests: "go.mod makes this code a package",
    unknown: DEAD,
    beside: USED,
    api: "`[dead_code] public_api`",
    library: "makes a module without a program",
    program: "makes a module with a program",
    public: "exported name outside `internal`",
};

#[cfg(feature = "c-ast")]
const C: Words = Words {
    manifests: "source file defines `main` and no build file makes a library",
    unknown: UNCERTAIN,
    api: "`[dead_code] public_api`",
    library: "builds a library",
    beside: "",
    program: "defines `main`",
    public: "function that a header declares",
};

#[cfg(feature = "lua-ast")]
const LUA: Words = Words {
    manifests: "rockspec or main.lua says who loads this code",
    unknown: UNCERTAIN,
    api: "`[dead_code] public_api`",
    library: "makes a rock without a command",
    beside: USED,
    program: "belongs to a program",
    public: "function in the table that a module returns",
};

const LEAN: Words = Words {
    manifests: "lakefile.toml or lakefile.lean makes this code a Lean 4 package",
    unknown: DEAD,
    beside: USED,
    api: "`[[lean_lib]]` roots",
    library: "makes a Lean 4 proof library",
    program: "makes a Lean 4 executable",
    public: "exported theorem, lemma, or definition in a reachable module",
};

/// The dead code of the project around `path`, or `None` for a language without a reader.
pub(crate) fn analyze(language: &str, path: &Path) -> Option<DeadCodeResult> {
    let (report, words): (Report, Words) = match language {
        #[cfg(feature = "python-ast")]
        "python" => (super::python_project::analyze(path), PYTHON),
        #[cfg(feature = "typescript-ast")]
        "javascript" | "typescript" => (super::script_project::analyze(path), SCRIPT),
        #[cfg(feature = "go-ast")]
        "go" => (super::go_project::analyze(path), GO),
        _ => return analyze_other(language, path),
    };
    Some(result(language, &report, &words))
}

fn analyze_other(language: &str, path: &Path) -> Option<DeadCodeResult> {
    let (report, words): (Report, Words) = match language {
        #[cfg(feature = "c-ast")]
        "c" => (super::c_project::analyze(path), C),
        #[cfg(feature = "cpp-ast")]
        "cpp" => (super::c_project::analyze(path), C),
        #[cfg(feature = "lua-ast")]
        "lua" => (super::lua_project::analyze(path), LUA),
        "lean" => (super::lean_project::analyze(path), LEAN),
        _ => return None,
    };
    Some(result(language, &report, &words))
}

fn result(language: &str, report: &Report, words: &Words) -> DeadCodeResult {
    let mut uncertain: Vec<String> = report.uncertain.iter().map(line).collect();
    uncertain.sort();
    let dead_functions: Vec<DeadFunction> = report.dead.iter().map(dead_function).collect();
    let dead = dead_functions.iter().filter(|item| !item.is_class).count();
    DeadCodeResult {
        language: language.to_string(),
        total_functions: report.functions,
        total_files: report.files,
        dead_code_percentage: dead_percentage_of(dead, report.functions),
        library_target: library_target(report, words),
        exported_roots: report.exported,
        dead_functions,
        uncertain,
    }
}

fn line(item: &Finding) -> String {
    let (file, line) = (item.path.display(), item.line);
    format!("{file}:{line} {}: {}", item.name, item.reason)
}

fn dead_function(item: &Finding) -> DeadFunction {
    DeadFunction {
        name: item.name.clone(),
        file: item.path.display().to_string(),
        line: item.line,
        reason: item.reason.clone(),
        is_class: item.kind == Kind::Class,
        in_test: Some(item.in_test),
        lines: Some(item.lines),
    }
}

/// The manifests of the programs, or of the libraries.
fn manifests(report: &Report, program: bool) -> String {
    let packages = report.packages.iter().filter(|p| p.program == program);
    let mut names = packages.map(|package| package.manifest.display().to_string());
    let shown: Vec<String> = names.by_ref().take(3).collect();
    match names.count() {
        0 => shown.join(", "),
        more => format!("{} and {more} more", shown.join(", ")),
    }
}

/// Can other projects import this code, and does it say what they may use?
fn library_target(report: &Report, words: &Words) -> LibraryTarget {
    let api = match report.exported {
        0 => format!("no {} names a public API", words.api),
        n => format!("{n} definition(s) are public API"),
    };
    let (libraries, programs) = (manifests(report, false), manifests(report, true));
    if !programs.is_empty() {
        return program_target(report, words, &programs, &libraries, &api);
    }
    if libraries.is_empty() {
        return LibraryTarget::Undetermined {
            reason: format!(
                "no {}, so an unused public function {}; {api}",
                words.manifests, words.unknown
            ),
        };
    }
    LibraryTarget::Library {
        evidence: format!(
            "{libraries} {}, so other projects may use every {} and only the rest can be dead; \
             {api}",
            words.library, words.public
        ),
    }
}

/// Others can import a program all the same.
fn program_target(
    report: &Report,
    words: &Words,
    programs: &str,
    libraries: &str,
    api: &str,
) -> LibraryTarget {
    let (program, public) = (words.program, words.public);
    let mixed = match libraries {
        "" => String::new(),
        _ => format!(" ({libraries} {}{})", words.library, words.beside),
    };
    let mut packages = report.packages.iter().filter(|package| package.program);
    if packages.all(|package| package.listed) {
        return LibraryTarget::NotLibrary {
            evidence: format!(
                "{programs} {program}, so an unused public function counts as dead unless the \
                 public API lists it{mixed}; {api}"
            ),
        };
    }
    LibraryTarget::Undetermined {
        reason: format!(
            "{programs} {program}, but other projects can import the code too, so an unused \
             {public} counts as uncertain{mixed}. List what others may use as `public_api` \
             under `[dead_code]` in .pmat-gates.toml, or an empty list, and the rest counts as \
             dead; {api}"
        ),
    }
}
