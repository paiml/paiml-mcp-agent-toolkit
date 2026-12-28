// =============================================================================
// Rust Dead Code Strategy
// =============================================================================

struct RustDeadCodeStrategy;

impl DeadCodeStrategy for RustDeadCodeStrategy {

    fn analyze(&self, path: &Path) -> Result<DeadCodeResult> {
        debug!("Running Rust dead code analysis (no cargo)");

        // `pmat analyze dead-code` routes Rust to `cargo check`, so this is the
        // engine that answers when there is no cargo to ask — and it must reach
        // the same verdict about a library's `pub` API that rustc does.
        let library_target = detect_rust_library_target(path);
        let rust_files = find_files_by_extension(path, &["rs"]);
        let (defined_functions, mut called_functions) = analyze_rust_files(&rust_files)?;
        let exported_roots =
            seed_exported_roots(&library_target, &defined_functions, &mut called_functions);
        let dead_functions = find_uncalled_functions(&defined_functions, &called_functions);

        let total_functions = defined_functions.len();
        let dead_percentage = dead_percentage_of(dead_functions.len(), total_functions);

        Ok(DeadCodeResult {
            language: "rust".to_string(),
            dead_functions,
            total_functions,
            total_files: rust_files.len(),
            dead_code_percentage: dead_percentage,
            library_target,
            exported_roots,
            uncertain: Vec::new(),
        })
    }
}

// =============================================================================
// C Dead Code Strategy
// =============================================================================

struct CDeadCodeStrategy;

impl DeadCodeStrategy for CDeadCodeStrategy {

    fn analyze(&self, path: &Path) -> Result<DeadCodeResult> {
        debug!("Running C dead code analysis (AST-based)");

        // Find C source files (.c only, not .h headers which are just declarations)
        let c_impl_files = find_files_by_extension(path, &["c"]);
        // Find all C files (including headers) for call analysis
        let c_all_files = find_files_by_extension(path, &["c", "h"]);

        // Extract function definitions from .c files only
        let (defined_functions, _) = analyze_c_files(&c_impl_files)?;
        // Extract calls from all files (including headers)
        let (_, mut called_functions) = analyze_c_files(&c_all_files)?;

        let library_target = detect_c_family_library_target(path);
        let exported_roots =
            seed_exported_roots(&library_target, &defined_functions, &mut called_functions);

        // Find dead functions (defined but never called)
        let dead_functions = find_uncalled_functions(&defined_functions, &called_functions);

        let total_functions = defined_functions.len();
        let dead_percentage = dead_percentage_of(dead_functions.len(), total_functions);

        Ok(DeadCodeResult {
            language: "c".to_string(),
            dead_functions,
            total_functions,
            // Every .c/.h file walked for call analysis (#720).
            total_files: c_all_files.len(),
            dead_code_percentage: dead_percentage,
            library_target,
            exported_roots,
            uncertain: Vec::new(),
        })
    }
}

// =============================================================================
// C++ Dead Code Strategy
// =============================================================================

struct CppDeadCodeStrategy;

impl DeadCodeStrategy for CppDeadCodeStrategy {

    fn analyze(&self, path: &Path) -> Result<DeadCodeResult> {
        debug!("Running C++ dead code analysis (AST-based)");

        // Find all C++ source files.
        //
        // `.c` is in this list because a CMakeLists.txt scores `cpp` +85
        // whatever the sources are (`enhanced_language_detection.rs`), so a
        // pure-C project with a CMake build is dispatched HERE — and this list
        // omitting `.c` meant it analysed no files at all: `add_executable(app
        // src.c)` with a dead function in `src.c` reported "0 files analyzed, 0
        // with dead code". A C++ project containing C translation units is
        // ordinary besides; `analyze_cpp_files` is `analyze_c_files`, so there
        // is nothing to dispatch differently.
        let cpp_files =
            find_files_by_extension(path, &["cpp", "cc", "cxx", "hpp", "hxx", "h", "c"]);

        // Extract function definitions and calls (similar to C)
        let (defined_functions, mut called_functions) = analyze_cpp_files(&cpp_files)?;

        let library_target = detect_c_family_library_target(path);
        let exported_roots =
            seed_exported_roots(&library_target, &defined_functions, &mut called_functions);

        // Find dead functions
        let dead_functions = find_uncalled_functions(&defined_functions, &called_functions);

        let total_functions = defined_functions.len();
        let dead_percentage = dead_percentage_of(dead_functions.len(), total_functions);

        Ok(DeadCodeResult {
            language: "cpp".to_string(),
            dead_functions,
            total_functions,
            // Every C++ source/header file walked (#720).
            total_files: cpp_files.len(),
            dead_code_percentage: dead_percentage,
            library_target,
            exported_roots,
            uncertain: Vec::new(),
        })
    }
}

// =============================================================================
// Python Dead Code Strategy
// =============================================================================

struct PythonDeadCodeStrategy;

impl DeadCodeStrategy for PythonDeadCodeStrategy {
    #[cfg(not(feature = "python-ast"))]
    fn analyze(&self, _path: &Path) -> Result<DeadCodeResult> {
        anyhow::bail!("Python was not measured: this pmat is built without the feature python-ast")
    }

    #[cfg(feature = "python-ast")]
    fn analyze(&self, path: &Path) -> Result<DeadCodeResult> {
        use crate::services::reference_graph::python_project::{analyze, Finding};
        use crate::services::reference_graph::Kind;

        let report = analyze(path);
        let mut uncertain: Vec<String> = report
            .uncertain
            .iter()
            .map(|item: &Finding| {
                let (file, line) = (item.path.display(), item.line);
                format!("{file}:{line} {}: {}", item.name, item.reason)
            })
            .collect();
        uncertain.sort();
        let dead = report.dead.iter();
        let dead_functions: Vec<DeadFunction> = dead
            .map(|item| DeadFunction {
                name: item.name.clone(),
                file: item.path.display().to_string(),
                line: item.line,
                reason: item.reason.clone(),
                is_class: item.kind == Kind::Class,
                in_test: Some(item.in_test),
                lines: Some(item.lines),
            })
            .collect();
        let dead_count = dead_functions.iter().filter(|item| !item.is_class).count();
        Ok(DeadCodeResult {
            language: "python".to_string(),
            total_functions: report.functions,
            total_files: report.files,
            dead_code_percentage: dead_percentage_of(dead_count, report.functions),
            library_target: python_library_target(&report),
            exported_roots: report.exported,
            dead_functions,
            uncertain,
        })
    }
}

// =============================================================================
// Lua Dead Code Strategy (with module export awareness)
// =============================================================================

struct LuaDeadCodeStrategy;

impl DeadCodeStrategy for LuaDeadCodeStrategy {

    fn analyze(&self, path: &Path) -> Result<DeadCodeResult> {
        debug!("Running Lua dead code analysis (module-export-aware)");

        let lua_files = find_files_by_extension(path, &["lua"]);
        let (defined_functions, mut called_functions) = analyze_lua_files(&lua_files)?;

        // Lua already treated a returned module's fields as reachable; this
        // names the verdict so the report can publish it, and seeds the same
        // roots through the one mechanism every language now uses.
        let library_target = detect_lua_library_target(count_lua_module_returns(&lua_files));
        let exported_roots =
            seed_exported_roots(&library_target, &defined_functions, &mut called_functions);

        // Find dead functions (defined but never called AND not exported)
        let dead_functions = find_uncalled_functions(&defined_functions, &called_functions);

        let total_functions = defined_functions.len();
        let dead_percentage = dead_percentage_of(dead_functions.len(), total_functions);

        Ok(DeadCodeResult {
            language: "lua".to_string(),
            dead_functions,
            total_functions,
            // Every .lua file walked (#720).
            total_files: lua_files.len(),
            dead_code_percentage: dead_percentage,
            library_target,
            exported_roots,
            uncertain: Vec::new(),
        })
    }
}

// =============================================================================
// Helper Functions
// =============================================================================

/// Dead functions as a percentage of defined ones, and `0.0` over no functions
/// at all rather than a division by zero.
///
/// One implementation: this was written out five times, once per strategy.
fn dead_percentage_of(dead: usize, total: usize) -> f64 {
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
