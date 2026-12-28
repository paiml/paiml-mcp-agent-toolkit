// =============================================================================
// Library targets: an exported item of a LIBRARY is a reachability ROOT
// =============================================================================
//
// Reachability analysis needs roots. This engine had exactly one rule for
// finding them — "something called it" — so an item nothing in the tree calls
// was dead, full stop. That rule is right for a program and wrong for a library:
// a library's exported API is un-called *by construction*, because its callers
// are not in the tree. Applied to a Python package it reported the whole of
// `__all__` as dead code at 100%:
//
//   mypkg/__init__.py  from .core import public_api, another_export
//                      __all__ = ["public_api", "another_export"]
//   mypkg/core.py      def public_api(x): ...      -> "never called"
//                      def another_export(y): ...  -> "never called"
//
// #1013 removed the same false positive from the Rust path by routing Rust to
// cargo, where rustc knows the crate's targets. This is that decision made
// explicitly, for the engine that has no compiler to ask: decide whether the
// target is a library, and if it is, seed the roots with its exports.
//
// The decision is only ever made from something the tree DECLARES — a manifest,
// an `__all__`, a `static` keyword. Where nothing declares it, the analyzer says
// so ([`LibraryTarget::Undetermined`]) and the verdict is published in the
// report; it does not guess in either direction, because both guesses are
// expensive. Guessing "library" hides real dead code behind a rule the user
// cannot see; guessing "program" is the false positive above.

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

    /// Are exported items seeded as reachability roots?
    pub fn seeds_exports_as_roots(&self) -> bool {
        matches!(self, Self::Library { .. })
    }
}

/// Seed `called` with every exported definition, so a library's API is not
/// reported dead. Returns how many exported definitions became roots.
///
/// A no-op unless the target was DETERMINED to be a library: an undetermined
/// verdict must not quietly behave like a library one, or the disclosure would
/// describe a decision the analyzer had in fact already made.
fn seed_exported_roots(
    target: &LibraryTarget,
    defined: &[FunctionInfo],
    called: &mut HashSet<String>,
) -> usize {
    if !target.seeds_exports_as_roots() {
        return 0;
    }
    let mut roots = 0;
    for func in defined.iter().filter(|f| f.exported) {
        called.insert(func.name.clone());
        roots += 1;
    }
    roots
}

// ── Rust ────────────────────────────────────────────────────────────────────

/// Is the Rust tree at `path` a library?
///
/// The same rule `CargoDeadCodeAnalyzer` uses to decide `--lib` vs `--bins`, so
/// the two engines cannot disagree about what the crate is; it is re-exported
/// from there rather than reimplemented here.
///
/// The manifest is looked for by walking UP from `path`, because a path inside
/// a crate is a view of that crate and not a crate of its own. Looked for in
/// `path` alone, this answered `NotLibrary` for every subdirectory of every
/// library on earth — a verdict the enclosing `Cargo.toml` flatly contradicts,
/// stated as fact in the published report.
///
/// The walk stops at the nearest `[package]`, not at the nearest `Cargo.toml`.
/// A workspace manifest declares no package, so it has no `[lib]` and no
/// `src/lib.rs` beside it whatever its members are — and reading those absences
/// as evidence produced exactly the same contradicted verdict one level up:
/// "declares no [lib] … which exports nothing to an outside caller", about a
/// file that declares no crate to export anything.
fn detect_rust_library_target(path: &Path) -> LibraryTarget {
    use crate::services::cargo_dead_code_analyzer::CrateRootResolution;

    // A `src/lib.rs` sitting right here is a declaration in its own right, and
    // it is the one this engine can read without a manifest at all.
    if path.join("src/lib.rs").exists() {
        return LibraryTarget::Library {
            evidence: "cargo: this crate has a library target (src/lib.rs), whose `pub` \
                       items are its public API"
                .to_string(),
        };
    }
    let resolution = crate::services::cargo_dead_code_analyzer::resolve_crate_root(path);
    let CrateRootResolution::Package {
        root,
        manifest,
        name,
    } = &resolution
    else {
        return LibraryTarget::Undetermined {
            reason: format!(
                "{}, and no src/lib.rs under it: with no crate declared, whether these \
                 `pub` items are a crate's public API or a binary's internals cannot be \
                 decided from the source alone",
                resolution
                    .no_package_reason(path)
                    .unwrap_or_else(|| "no package encloses this path".to_string())
            ),
        };
    };
    let package = name
        .as_ref()
        .map_or_else(|| "a package".to_string(), |n| format!("package `{n}`"));
    if crate::services::cargo_dead_code_analyzer::project_has_library(root) {
        LibraryTarget::Library {
            evidence: format!(
                "cargo: {} declares {package}, which has a library target (src/lib.rs or \
                 an explicit [lib] section), whose `pub` items are its public API",
                manifest.display()
            ),
        }
    } else {
        LibraryTarget::NotLibrary {
            evidence: format!(
                "cargo: {} declares {package}, which declares no [lib] and has no \
                 src/lib.rs beside it — a binary-only crate, which exports nothing to an \
                 outside caller",
                manifest.display()
            ),
        }
    }
}

// ── Python ──────────────────────────────────────────────────────────────────

/// Can other projects import this Python code, and does it say what they may use?
#[cfg(feature = "python-ast")]
fn python_library_target(
    report: &crate::services::reference_graph::python_project::Report,
) -> LibraryTarget {
    let named = |program: bool| {
        let packages = report.packages.iter().filter(move |p| p.program == program);
        let manifests = packages.map(|package| package.manifest.display().to_string());
        manifests.collect::<Vec<_>>().join(", ")
    };
    let api = match report.exported {
        0 => "no `__all__` and no `__init__.py` names a public API".to_string(),
        n => format!("{n} definition(s) are public API"),
    };
    let (libraries, programs) = (named(false), named(true));
    if !programs.is_empty() {
        let listed = report.packages.iter().any(|package| package.listed);
        return python_program_target(&programs, &libraries, listed, &api);
    }
    if libraries.is_empty() {
        return LibraryTarget::Undetermined {
            reason: format!(
                "no pyproject.toml, setup.py or setup.cfg makes this code a package, so an \
                 unused public function counts as dead; {api}"
            ),
        };
    }
    LibraryTarget::Library {
        evidence: format!(
            "{libraries} makes a package without a command, so other projects may use \
             every public name in it and only private ones can be dead; {api}"
        ),
    }
}

/// A Python package that installs a command. Others can import it all the same.
#[cfg(feature = "python-ast")]
fn python_program_target(
    programs: &str,
    libraries: &str,
    listed: bool,
    api: &str,
) -> LibraryTarget {
    let mixed = match libraries {
        "" => String::new(),
        _ => format!(" ({libraries} installs none, so there every public name counts as used)"),
    };
    if listed {
        return LibraryTarget::NotLibrary {
            evidence: format!(
                "{programs} installs a command, so an unused public function counts as dead \
                 unless the public API lists it{mixed}; {api}"
            ),
        };
    }
    LibraryTarget::Undetermined {
        reason: format!(
            "{programs} installs a command, but other projects can import the code too, so \
             an unused public function counts as uncertain{mixed}. List what others may use \
             as `public_api` under `[dead_code]` in .pmat-gates.toml, or an empty list, and \
             the rest counts as dead; {api}"
        ),
    }
}

// ── C and C++ ───────────────────────────────────────────────────────────────

/// Is the C/C++ tree at `path` a library?
///
/// C and C++ have no manifest of their own, so the only declaration available is
/// the build system's. `add_library`/`library()` says the artefact is linked
/// INTO something else — its non-`static` functions are called from outside the
/// tree — and `add_executable` says the opposite. When neither is present
/// nothing in the tree states which it is, and the verdict is undetermined.
///
/// `static` is then the export rule, and it is the language's own: a function
/// declared `static` has internal linkage and cannot be called from another
/// translation unit, so an un-called one is genuinely dead even in a library.
fn detect_c_family_library_target(path: &Path) -> LibraryTarget {
    for (manifest, library_markers, program_marker) in [
        (
            "CMakeLists.txt",
            &["add_library("][..],
            Some("add_executable("),
        ),
        (
            "meson.build",
            &["library(", "shared_library(", "static_library("][..],
            Some("executable("),
        ),
    ] {
        let Ok(content) = std::fs::read_to_string(path.join(manifest)) else {
            continue;
        };
        let stripped = strip_whitespace_before_parens(&content);
        if library_markers.iter().any(|m| stripped.contains(m)) {
            return LibraryTarget::Library {
                evidence: format!(
                    "{manifest} declares a library target; a non-`static` function in one \
                     has external linkage and is part of its API"
                ),
            };
        }
        if program_marker.is_some_and(|m| stripped.contains(m)) {
            return LibraryTarget::NotLibrary {
                evidence: format!(
                    "{manifest} declares an executable target and no library target, so \
                     nothing here is linked into an outside caller"
                ),
            };
        }
    }

    LibraryTarget::Undetermined {
        reason: "C and C++ declare no library target of their own, and no CMakeLists.txt \
                 or meson.build under this path declares one either. A non-`static` \
                 function has external linkage and may be called from a translation unit \
                 outside this tree, so it cannot be told from a dead one: the functions \
                 below are reported as dead because nothing in this tree calls them"
            .to_string(),
    }
}

/// Normalise `add_library (foo)` to `add_library(foo)` so the marker search does
/// not miss the spelling CMake and meson both allow.
fn strip_whitespace_before_parens(content: &str) -> String {
    let mut out = String::with_capacity(content.len());
    for ch in content.chars() {
        if ch == '(' {
            while out.ends_with(' ') || out.ends_with('\t') {
                out.pop();
            }
        }
        out.push(ch);
    }
    out
}

// ── Lua ─────────────────────────────────────────────────────────────────────

/// Lua's export declaration is the module return: a file ending in `return M`
/// hands `M`'s fields to `require`, which makes them the module's API.
///
/// [`analyze_lua_files`] already reads it — this names the verdict so the report
/// can publish it, and states the gap where there is no such declaration.
fn detect_lua_library_target(modules_returned: usize) -> LibraryTarget {
    if modules_returned > 0 {
        LibraryTarget::Library {
            evidence: format!(
                "{modules_returned} Lua file(s) end in `return <table>`; the functions on \
                 those tables are handed to `require` and are the module's API"
            ),
        }
    } else {
        LibraryTarget::Undetermined {
            reason: "no Lua file under this path ends in `return <table>`, and Lua has no \
                     manifest declaring a library. A bare `function f()` is a GLOBAL and \
                     may be called from any file loaded alongside this tree, so it cannot \
                     be told from a dead one: the functions below are reported as dead \
                     because nothing in this tree calls them"
                .to_string(),
        }
    }
}
