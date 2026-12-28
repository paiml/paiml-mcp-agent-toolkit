//! A LIBRARY's exported items are its entry points, not dead code.
//!
//! The cargo engine gets this right because rustc does: `pub fn` in a `--lib`
//! target is reachable by definition. The multi-language engine — the path taken
//! for every non-Rust tree — had no
//! notion of a target at all. It called every un-called definition dead, so a
//! Python package's whole `__all__` came back as dead code:
//!
//! ```text
//!   mypkg/__init__.py   from .core import public_api, another_export
//!                       __all__ = ["public_api", "another_export"]
//!   mypkg/core.py       def public_api(x): ...      <- reported DEAD
//!                       def another_export(y): ...  <- reported DEAD
//!                       def truly_dead(z): ...      <- reported dead, correctly
//!   dead_percentage: 100.0
//! ```
//!
//! That is the same false positive #1013 removed from the cargo path, relocated.
//! Every test here pins one half of the fix: an export of a determined library is
//! a root, and everything that is *not* an export still gets reported.

use super::*;
use tempfile::TempDir;

// ── Python: `__all__` and `__init__.py` re-exports are the declared API ──────

/// The fixture that reproduced the defect, verbatim.
fn python_package() -> TempDir {
    let temp = TempDir::new().expect("tempdir");
    std::fs::write(
        temp.path().join("pyproject.toml"),
        "[project]\nname = \"mypkg\"\nversion = \"0.1.0\"\n",
    )
    .expect("write pyproject");
    std::fs::create_dir_all(temp.path().join("mypkg")).expect("mkdir mypkg");
    std::fs::write(
        temp.path().join("mypkg/__init__.py"),
        "from .core import public_api, another_export\n\n\
         __all__ = [\"public_api\", \"another_export\"]\n",
    )
    .expect("write __init__.py");
    std::fs::write(
        temp.path().join("mypkg/core.py"),
        "def public_api(x):\n    return _inner(x)\n\n\
         def another_export(y):\n    return y + 1\n\n\
         def _inner(x):\n    return x * 2\n\n\
         def truly_dead(z):\n    return z - 1\n",
    )
    .expect("write core.py");
    temp
}

fn dead_names(result: &DeadCodeResult) -> Vec<String> {
    result
        .dead_functions
        .iter()
        .map(|f| f.name.clone())
        .collect()
}

#[test]
fn a_python_packages_declared_exports_are_not_dead() {
    let temp = python_package();
    let result = analyze_dead_code_multi_language(temp.path()).expect("analysis runs");
    let dead = dead_names(&result);

    for exported in ["public_api", "another_export"] {
        assert!(
            !dead.contains(&exported.to_string()),
            "`{exported}` is named in `__all__` and re-exported by mypkg/__init__.py — \
             it is this package's public API, which is un-called by construction; got {dead:?}"
        );
    }
}

/// The other half: rescuing the API must not rescue everything. Other projects can import any
/// public function of a library, `__all__` or not (#2778). A private one is still dead.
#[test]
fn a_private_python_function_that_nothing_uses_is_still_dead() {
    let temp = python_package();
    let core = temp.path().join("mypkg/core.py");
    let text = std::fs::read_to_string(&core).expect("read core.py");
    std::fs::write(&core, text.replace("truly_dead", "_truly_dead")).expect("write core.py");
    let result = analyze_dead_code_multi_language(temp.path()).expect("analysis runs");
    let dead = dead_names(&result);

    assert!(
        dead == ["_truly_dead"],
        "nothing uses `_truly_dead`, and its name says that it is private; got {dead:?}"
    );
}

/// `__all__` alone is enough: a module that declares its exports has told the
/// analyzer what its API is, whether or not a package `__init__.py` exists.
#[test]
fn dunder_all_alone_declares_the_api() {
    let temp = TempDir::new().expect("tempdir");
    std::fs::write(
        temp.path().join("api.py"),
        "__all__ = [\"exported\"]\n\n\
         def exported():\n    return 1\n\n\
         def not_exported():\n    return 2\n",
    )
    .expect("write api.py");

    let result = analyze_dead_code_multi_language(temp.path()).expect("analysis runs");
    let dead = dead_names(&result);

    assert!(
        !dead.contains(&"exported".to_string()),
        "`__all__` names it; got {dead:?}"
    );
    assert!(
        dead.contains(&"not_exported".to_string()),
        "`__all__` does not name it; got {dead:?}"
    );
}

// ── C: determined by the build manifest, undetermined without one ───────────

const C_LIB_SOURCES: &str = "int mylib_init(int n) { return helper(n); }\n\
                             static int helper(int n) { return n + 1; }\n\
                             static int unused_helper(int n) { return n - 1; }\n";

#[test]
fn a_c_library_exports_its_non_static_functions() {
    let temp = TempDir::new().expect("tempdir");
    std::fs::write(
        temp.path().join("CMakeLists.txt"),
        "cmake_minimum_required(VERSION 3.10)\nproject(mylib C)\nadd_library(mylib src.c)\n",
    )
    .expect("write CMakeLists.txt");
    std::fs::write(temp.path().join("src.c"), C_LIB_SOURCES).expect("write src.c");

    let result = analyze_dead_code_multi_language(temp.path()).expect("analysis runs");
    let dead = dead_names(&result);

    assert!(
        !dead.contains(&"mylib_init".to_string()),
        "`add_library` declares a library; a non-`static` function in one has \
         external linkage and is its API; got {dead:?}"
    );
    assert!(
        dead.contains(&"unused_helper".to_string()),
        "`static` is C's own visibility keyword: an un-called `static` function \
         cannot be called from outside its translation unit; got {dead:?}"
    );
}

/// `add_executable` is the opposite declaration, and it must not be read as a
/// licence to keep everything.
#[test]
fn a_c_executable_target_exports_nothing() {
    let temp = TempDir::new().expect("tempdir");
    std::fs::write(
        temp.path().join("CMakeLists.txt"),
        "cmake_minimum_required(VERSION 3.10)\nproject(app C)\nadd_executable(app src.c)\n",
    )
    .expect("write CMakeLists.txt");
    std::fs::write(
        temp.path().join("src.c"),
        "int main(void) { return 0; }\nint never_called(int n) { return n; }\n",
    )
    .expect("write src.c");

    let result = analyze_dead_code_multi_language(temp.path()).expect("analysis runs");
    let dead = dead_names(&result);

    assert_eq!(
        result.library_target.verdict(),
        "not-a-library",
        "`add_executable` with no `add_library` is a DECIDED verdict, not an absence \
         of one: {:?}",
        result.library_target
    );
    assert_eq!(result.exported_roots, 0);
    assert!(
        dead.contains(&"never_called".to_string()),
        "an executable target has no exported API; got {dead:?}"
    );
}

/// C with no build manifest at all: nothing says who links it, so a function that others can
/// link is uncertain, and only the rest is dead.
#[test]
fn a_c_tree_with_no_build_manifest_is_undetermined() {
    let temp = TempDir::new().expect("tempdir");
    std::fs::write(temp.path().join("mylib.c"), C_LIB_SOURCES).expect("write mylib.c");

    let result = analyze_dead_code_multi_language(temp.path()).expect("analysis runs");

    assert_eq!(result.library_target.verdict(), "undetermined");
    assert_eq!(result.exported_roots, 0);
    let detail = result.library_target.detail();
    assert!(detail.contains("counts as uncertain"), "{detail}");
    assert_eq!(dead_names(&result), ["unused_helper"]);
    let uncertain = result.uncertain.join("\n");
    assert!(uncertain.contains("mylib_init"), "{uncertain}");
}

/// The same question for Lua: a rock offers the table that a module returns.
#[cfg(feature = "lua-ast")]
#[test]
fn a_lua_rock_offers_the_table_that_a_module_returns() {
    let temp = TempDir::new().expect("tempdir");
    let source = "local M = {}\nfunction M.offered() end\nlocal function planted() end\nreturn M\n";
    std::fs::write(temp.path().join("tools.lua"), source).expect("write tools.lua");
    let result = analyze_dead_code_multi_language(temp.path()).expect("analysis runs");
    assert_eq!(result.library_target.verdict(), "undetermined");
    assert_eq!(dead_names(&result), ["planted"]);
    assert_eq!(result.uncertain.len(), 1, "{result:?}");

    std::fs::write(temp.path().join("tools-1.rockspec"), "package = 'tools'\n").expect("write");
    let result = analyze_dead_code_multi_language(temp.path()).expect("analysis runs");
    assert_eq!(result.library_target.verdict(), "library");
    assert_eq!(dead_names(&result), ["planted"]);
    assert_eq!(result.uncertain.len(), 0, "{result:?}");
}
