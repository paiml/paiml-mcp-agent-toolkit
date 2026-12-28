//! BUG-004: dead code in projects of several languages, without a Cargo.toml.

use tempfile::TempDir;

// Import the actual implementation
use pmat::services::dead_code_multi_language::analyze_dead_code_multi_language;

// =============================================================================
// RED TEST 1: C Project Dead Code Analysis
// =============================================================================

#[test]
fn test_c_project_dead_code_without_cargo_toml() {
    // Arrange: Create C project (no Cargo.toml)
    let project = create_c_project_with_dead_code();

    // Act: Analyze dead code
    let result = analyze_dead_code_multi_language(project.path());

    // Assert: Should succeed and detect C language
    assert!(
        result.is_ok(),
        "Should succeed on C project without Cargo.toml"
    );
    let result = result.unwrap();

    assert_eq!(result.language, "c", "Should detect C language");
    assert_eq!(result.total_functions, 3, "`main` counts as well");
    assert_eq!(
        result.dead_functions.len(),
        1,
        "Should find 1 dead function"
    );

    let dead_fn = &result.dead_functions[0];
    assert_eq!(dead_fn.name, "unused_function");
    assert!(dead_fn.file.contains("utils.c"));
}

#[test]
fn test_cpp_project_dead_code_with_cmake() {
    // Arrange: Create C++ project with CMakeLists.txt
    let project = create_cpp_project_with_dead_code();

    // Act: Analyze dead code
    let result = analyze_dead_code_multi_language(project.path());

    // Assert: Should detect C++ and find dead code
    assert!(result.is_ok());
    let result = result.unwrap();

    assert_eq!(result.language, "cpp", "Should detect C++ language");
    assert!(
        !result.dead_functions.is_empty(),
        "Should find dead C++ functions"
    );
}

// =============================================================================
// RED TEST 2: Python Project Dead Code Analysis
// =============================================================================

#[test]

fn test_python_project_dead_code_without_cargo_toml() {
    // Arrange: Create Python project (no Cargo.toml)
    let project = create_python_project_with_dead_code();

    // Act: Analyze dead code
    let result = analyze_dead_code_multi_language(project.path());

    // Assert: Should succeed and detect Python language
    assert!(
        result.is_ok(),
        "Should succeed on Python project without Cargo.toml"
    );
    let result = result.unwrap();

    assert_eq!(result.language, "python", "Should detect Python language");
    assert!(
        result.total_functions >= 2,
        "Should find at least 2 functions"
    );
    assert!(
        !result.dead_functions.is_empty(),
        "Should find at least 1 dead function"
    );

    // Check that unused_function is detected as dead
    assert!(
        result
            .dead_functions
            .iter()
            .any(|f| f.name.contains("unused")),
        "Should detect unused_function as dead code"
    );
}

// =============================================================================
// Rust belongs to the compiler
// =============================================================================

#[test]
fn test_rust_is_left_to_the_compiler() {
    let project = create_rust_project_with_dead_code();
    let result = analyze_dead_code_multi_language(project.path());
    let error = result.expect_err("no guess from the text").to_string();
    assert!(error.contains("the compiler judges Rust"), "{error}");
}

// =============================================================================
// RED TEST 4: Unsupported Language Error
// =============================================================================

#[test]
fn test_unsupported_language_returns_error() {
    // Arrange: Create project with unsupported language (e.g., Fortran)
    let project = create_fortran_project();

    // Act: Analyze dead code
    let result = analyze_dead_code_multi_language(project.path());

    // Assert: Should return error with helpful message
    assert!(
        result.is_err(),
        "Should return error for unsupported language"
    );
    let error = result.unwrap_err().to_string();
    assert!(
        error.contains("not supported") || error.contains("unsupported"),
        "Error should mention unsupported language: {}",
        error
    );
}

// =============================================================================
// Planted dead code beside look-alikes, in the output of the program
// =============================================================================

/// The language, its files, and the names that are dead.
#[cfg(all(
    feature = "python-ast",
    feature = "typescript-ast",
    feature = "go-ast",
    feature = "cpp-ast",
    feature = "lua-ast"
))]
type Planted = (
    &'static str,
    &'static [(&'static str, &'static str)],
    &'static [&'static str],
);

#[cfg(all(
    feature = "python-ast",
    feature = "typescript-ast",
    feature = "go-ast",
    feature = "cpp-ast",
    feature = "lua-ast"
))]
const PLANTED: &[Planted] = &[
    (
        "python",
        &[
            (
                "main.py",
                "from tools import used\n\n\ndef dead_one():\n    pass\n\n\nused()\n",
            ),
            (
                "tools.py",
                "def used():\n    pass\n\n\n# dead_two() stands in a comment\ndef dead_two():\n    pass\n",
            ),
        ],
        &["dead_one", "dead_two"],
    ),
    (
        "typescript",
        &[
            ("package.json", "{\"private\": true}\n"),
            (
                "src/main.ts",
                "import { used as other } from './tools';\nfunction dead_one(): void {}\nother();\n",
            ),
            (
                "src/tools.ts",
                "export function used(): void {}\n// dead_two()\nexport const dead_two = () => 1;\n",
            ),
        ],
        &["dead_one", "dead_two"],
    ),
    (
        "javascript",
        &[
            ("package.json", "{\"private\": true}\n"),
            (
                "main.js",
                "const { used } = require('./tools');\nfunction dead_one() {}\nused();\n",
            ),
            (
                "tools.js",
                "function used() {}\nfunction dead_two() {}\nmodule.exports = { used, dead_two };\n",
            ),
        ],
        &["dead_one", "dead_two"],
    ),
    (
        "go",
        &[
            ("go.mod", "module example.com/planted\n\ngo 1.22\n"),
            (
                "main.go",
                "package main\n\nimport \"example.com/planted/internal/tools\"\n\nfunc main() { tools.Used() }\n\nfunc dead_one() {}\n",
            ),
            (
                "internal/tools/tools.go",
                "package tools\n\nfunc Used() { handle(step) }\n\nfunc handle(f func()) { f() }\n\nfunc step() {}\n\nfunc Dead_two() {}\n",
            ),
        ],
        &["Dead_two", "dead_one"],
    ),
    (
        "c",
        &[
            ("Makefile", "app: main.c tools.c\n\tcc -o app main.c tools.c\n"),
            (
                "main.c",
                "#include \"tools.h\"\nstatic void by_name(void) {}\n#define RUN(f) f()\nstatic void dead_one(void) {}\nint main(void) { RUN(by_name); return used(1); }\n",
            ),
            (
                "tools.c",
                "#include \"tools.h\"\nstatic int step(int x) { return x; }\nstatic int (*steps[])(int) = { step };\nint used(int x) { return steps[0](x); }\n/* dead_two() */\nint dead_two(int x) { return x; }\n",
            ),
            ("tools.h", "int used(int x);\nint dead_two(int x);\n"),
        ],
        &["dead_one", "dead_two"],
    ),
    (
        "cpp",
        &[
            ("CMakeLists.txt", "project(app CXX)\nadd_executable(app main.cpp)\n"),
            (
                "shape.hpp",
                "class Shape {\n public:\n  virtual int area() const { return side(); }\n  int side() const { return 1; }\n  int dead_two() const { return 2; }\n};\n",
            ),
            (
                "main.cpp",
                "#include \"shape.hpp\"\nnamespace {\ntemplate <typename T> int twice(T x) { return 2 * x; }\nint dead_one() { return 1; }\n}\nint main() { Shape s; return twice<int>(s.area()); }\n",
            ),
        ],
        &["dead_one", "dead_two"],
    ),
    (
        "lua",
        &[
            (
                "main.lua",
                "local tools = require('tools')\nlocal function dead_one() end\ntools.used()\n",
            ),
            (
                "tools.lua",
                "local M = {}\nlocal function step() end\nfunction M.used() step() end\n-- M.dead_two()\nfunction M.dead_two() end\nreturn M\n",
            ),
        ],
        &["dead_one", "dead_two"],
    ),
];

#[cfg(all(
    feature = "python-ast",
    feature = "typescript-ast",
    feature = "go-ast",
    feature = "cpp-ast",
    feature = "lua-ast"
))]
#[test]
fn test_the_program_finds_planted_dead_code_and_no_look_alike() {
    for (language, files, expected) in PLANTED {
        let folder = TempDir::new().expect("a folder");
        for (name, text) in *files {
            let path = folder.path().join(name);
            std::fs::create_dir_all(path.parent().expect("a parent")).expect("a folder");
            std::fs::write(path, text).expect("a file");
        }
        let run = super::pmat_cmd::pmat()
            .args(["analyze", "dead-code", "--format", "json", "--path"])
            .arg(folder.path())
            .output()
            .expect("a run");
        let json: serde_json::Value = serde_json::from_slice(&run.stdout).expect(language);
        let files = json["files"].as_array().expect("files").iter();
        let items = files.flat_map(|file| file["items"].as_array().expect("items"));
        let mut names: Vec<&str> = items.filter_map(|item| item["name"].as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, *expected, "{language}: {json:#}");
        let uncertain = &json["uncertain"];
        assert!(uncertain.is_null(), "{language}: {uncertain}");
    }
}

// =============================================================================
// RED TEST 5: Language Detection Integration
// =============================================================================

#[test]
fn test_uses_enhanced_language_detection() {
    // Arrange: Create polyglot project (C++ primary, Python secondary)
    let project = create_polyglot_project();

    // Act: Analyze dead code
    let result = analyze_dead_code_multi_language(project.path());

    // Assert: Should use enhanced language detection from BUG-011 fix
    assert!(result.is_ok());
    let result = result.unwrap();

    // Should detect C++ as primary (has CMakeLists.txt)
    assert_eq!(
        result.language, "cpp",
        "Should use enhanced_language_detection to identify C++ as primary"
    );
}

// =============================================================================
// RED TEST 6: Dead Code Percentage Calculation
// =============================================================================

#[test]
fn test_dead_code_percentage_calculation() {
    // Arrange: Project with known dead code ratio (1 dead out of 4 functions)
    let project = create_project_with_known_ratio();

    // Act: Analyze dead code
    let result = analyze_dead_code_multi_language(project.path()).unwrap();

    // Assert: Should calculate percentage correctly
    assert_eq!(result.total_functions, 4, "`main` counts as well");
    assert_eq!(
        result.dead_functions.len(),
        1,
        "Should find 1 dead function"
    );

    let expected_percentage = 25.0;
    assert!(
        (result.dead_code_percentage - expected_percentage).abs() < 0.1,
        "Dead code percentage should be 25%, got {}",
        result.dead_code_percentage
    );
}

// =============================================================================
// Mock Project Creators
// =============================================================================

fn create_c_project_with_dead_code() -> TempDir {
    use std::fs;

    let temp = TempDir::new().unwrap();
    let base = temp.path();

    fs::create_dir_all(base.join("src")).unwrap();
    fs::create_dir_all(base.join("include")).unwrap();

    // main.c
    fs::write(
        base.join("src/main.c"),
        r#"
#include <stdio.h>
#include "utils.h"

int main() {
    used_function();
    return 0;
}
"#,
    )
    .unwrap();

    // utils.c with dead code
    fs::write(
        base.join("src/utils.c"),
        r#"
#include <stdio.h>
#include "utils.h"

void used_function() {
    printf("Used\n");
}

void unused_function() {
    printf("DEAD CODE!\n");
}
"#,
    )
    .unwrap();

    // utils.h
    fs::write(
        base.join("include/utils.h"),
        r#"
#ifndef UTILS_H
#define UTILS_H

void used_function();
void unused_function();

#endif
"#,
    )
    .unwrap();

    // Makefile (C projects often use Make instead of CMake)
    fs::write(base.join("Makefile"), "CC=gcc\nCFLAGS=-Wall\n\nall: main\n").unwrap();

    temp
}

fn create_cpp_project_with_dead_code() -> TempDir {
    use std::fs;

    let temp = TempDir::new().unwrap();
    let base = temp.path();

    fs::create_dir_all(base.join("src")).unwrap();

    // main.cpp
    fs::write(
        base.join("src/main.cpp"),
        r#"
#include <iostream>

void used_function() {
    std::cout << "Used" << std::endl;
}

void unused_function() {
    std::cout << "DEAD CODE!" << std::endl;
}

int main() {
    used_function();
    return 0;
}
"#,
    )
    .unwrap();

    // CMakeLists.txt
    fs::write(
        base.join("CMakeLists.txt"),
        "cmake_minimum_required(VERSION 3.10)\nproject(Test CXX)\n",
    )
    .unwrap();

    temp
}

fn create_python_project_with_dead_code() -> TempDir {
    use std::fs;

    let temp = TempDir::new().unwrap();
    let base = temp.path();

    // main.py
    fs::write(
        base.join("main.py"),
        r#"
from utils import used_function

def main():
    used_function()

if __name__ == "__main__":
    main()
"#,
    )
    .unwrap();

    // utils.py with dead code
    fs::write(
        base.join("utils.py"),
        r#"
def used_function():
    print("Used")

def unused_function():
    print("DEAD CODE!")
"#,
    )
    .unwrap();

    // pyproject.toml
    // It configures a tool and makes no package, so nobody else can import the code.
    fs::write(base.join("pyproject.toml"), "[tool.black]\n").unwrap();

    temp
}

fn create_rust_project_with_dead_code() -> TempDir {
    use std::fs;

    let temp = TempDir::new().unwrap();
    let base = temp.path();

    fs::create_dir_all(base.join("src")).unwrap();

    // main.rs
    fs::write(
        base.join("src/main.rs"),
        r#"
fn used_function() {
    println!("Used");
}

fn unused_function() {
    println!("DEAD CODE!");
}

fn main() {
    used_function();
}
"#,
    )
    .unwrap();

    // Cargo.toml
    fs::write(
        base.join("Cargo.toml"),
        "[package]\nname = \"test\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();

    temp
}

fn create_fortran_project() -> TempDir {
    use std::fs;

    let temp = TempDir::new().unwrap();
    let base = temp.path();

    // main.f90
    fs::write(
        base.join("main.f90"),
        r#"
program main
    print *, "Hello"
end program main
"#,
    )
    .unwrap();

    temp
}

fn create_polyglot_project() -> TempDir {
    use std::fs;

    let temp = TempDir::new().unwrap();
    let base = temp.path();

    fs::create_dir_all(base.join("src")).unwrap();

    // C++ files (primary)
    for i in 0..70 {
        fs::write(
            base.join(format!("src/file_{}.cpp", i)),
            "int main() { return 0; }",
        )
        .unwrap();
    }

    // Python files (secondary)
    for i in 0..30 {
        fs::write(base.join(format!("src/tool_{}.py", i)), "print('hello')").unwrap();
    }

    // CMakeLists.txt (indicates C++ primary)
    fs::write(
        base.join("CMakeLists.txt"),
        "cmake_minimum_required(VERSION 3.10)\nproject(Test CXX)\n",
    )
    .unwrap();

    temp
}

fn create_project_with_known_ratio() -> TempDir {
    use std::fs;

    let temp = TempDir::new().unwrap();
    let base = temp.path();

    fs::write(
        base.join("main.py"),
        r#"
def used1():
    print("Used 1")

def used2():
    print("Used 2")

def unused():
    print("DEAD CODE!")

def main():
    used1()
    used2()

if __name__ == "__main__":
    main()
"#,
    )
    .unwrap();

    // It configures a tool and makes no package, so nobody else can import the code.
    fs::write(base.join("pyproject.toml"), "[tool.black]\n").unwrap();

    temp
}

/// The command itself: what is planted is found, and what only looks dead is no finding (#2778).
#[cfg(feature = "python-ast")]
#[test]
fn the_command_finds_planted_python_and_lists_look_alikes_as_uncertain() {
    let project = TempDir::new().expect("a directory");
    let write = |name: &str, text: &str| {
        std::fs::write(project.path().join(name), text).expect("a file");
    };
    write(
        "setup.cfg",
        "[metadata]\nname = app\n[options]\npackages = app\n",
    );
    write(
        "app.py",
        "import sys\n\n\nclass Walker:\n    def walk(self, kind):\n        \
         return getattr(self, '_visit_' + kind)()\n\n    def _visit_leaf(self):\n        \
         return 1\n\n    def _planted_method(self):\n        return 2\n\n\n\
         def _planted():\n    return 3\n\n\ndef main():\n    \
         Walker().walk(sys.argv[1])\n\n\nif __name__ == '__main__':\n    main()\n",
    );
    let output = super::pmat_cmd::pmat()
        .args(["analyze", "dead-code", "--format", "json", "--path"])
        .arg(project.path())
        .output()
        .expect("spawn pmat");
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).expect("JSON");
    let items = report["files"][0]["items"].as_array().expect("items");
    let mut names: Vec<_> = items.iter().filter_map(|i| i["name"].as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["_planted", "_planted_method"], "{report:#}");
    let uncertain = report["uncertain"].to_string();
    assert!(uncertain.contains("app.py:8 _visit_leaf"), "{uncertain}");
}

/// CB-304 on a real binary: old dead code is accepted once, new dead code fails, and the list never
/// grows.
#[test]
fn comply_fails_only_on_new_dead_code() {
    let project = tempfile::tempdir().expect("a folder");
    let main = project.path().join("main.py");
    let old = "def used():\n    pass\n\ndef old():\n    pass\n\nused()\n";
    std::fs::write(&main, old).expect("write");
    let run = |args: &[&str]| {
        let mut command = super::pmat_cmd::pmat();
        let output = command.args(args).current_dir(project.path()).output();
        let output = output.expect("pmat runs");
        let text = String::from_utf8_lossy(&output.stdout).to_string();
        (
            output.status.success(),
            text + &String::from_utf8_lossy(&output.stderr),
        )
    };
    let check = ["comply", "check", "--checks", "CB-304"];
    let accept = ["analyze", "dead-code", "--write-baseline"];
    assert!(run(&accept).0);
    let (passed, text) = run(&check);
    assert!(passed && text.contains("no new dead code"), "{text}");

    std::fs::write(&main, format!("{old}\ndef new():\n    pass\n")).expect("write");
    let (passed, text) = run(&check);
    assert!(!passed && text.contains("new in main.py"), "{text}");
    let (accepted, text) = run(&accept);
    assert!(!accepted && text.contains("does not grow"), "{text}");
}
