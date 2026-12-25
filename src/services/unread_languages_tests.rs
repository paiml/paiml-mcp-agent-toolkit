use super::*;
use crate::services::complexity::analyze_file_complexity_uncached;
use crate::services::context::AstItem;
use crate::services::deep_context::analysis_functions::analyze_single_file;
use crate::services::satd_detector::SATDDetector;

/// A function `add` in each language of the README, and in those it leaves out.
const SAMPLES: [(&str, &str, &str); 21] = [
    ("Rust", "a.rs", "pub fn add(a: i32) -> i32 {\n    a\n}\n"),
    (
        "Python",
        "a.py",
        "class A:\n    def add(self, a):\n        return a\n",
    ),
    (
        "TypeScript",
        "a.ts",
        "class A {\n  add(a: number): number {\n    return a;\n  }\n}\n",
    ),
    (
        "JavaScript",
        "a.js",
        "class A {\n  add(a) {\n    return a;\n  }\n}\n",
    ),
    ("C", "a.c", "int add(int a) {\n  return a;\n}\n"),
    (
        "C++",
        "a.cpp",
        "class A {\npublic:\n  int add(int a) {\n    return a;\n  }\n};\n",
    ),
    ("Lua", "a.lua", "function add(a)\n  return a\nend\n"),
    ("Lean", "a.lean", "def add (a : Nat) : Nat :=\n  a\n"),
    (
        "Go",
        "a.go",
        "package a\n\nfunc add(a int) int {\n\treturn a\n}\n",
    ),
    (
        "Java",
        "A.java",
        "class A {\n  int add(int a) {\n    return a;\n  }\n}\n",
    ),
    (
        "C#",
        "A.cs",
        "class A {\n  int add(int a) {\n    return a;\n  }\n}\n",
    ),
    ("Kotlin", "a.kt", "fun add(a: Int): Int {\n  return a\n}\n"),
    (
        "Swift",
        "a.swift",
        "func add(a: Int) -> Int {\n  return a\n}\n",
    ),
    ("Ruby", "a.rb", "def add(a)\n  a\nend\n"),
    (
        "PHP",
        "a.php",
        "<?php\nfunction add($a) {\n  return $a;\n}\n",
    ),
    (
        "Scala",
        "a.scala",
        "object A {\n  def add(a: Int): Int = {\n    a\n  }\n}\n",
    ),
    ("Bash", "a.sh", "add() {\n  echo 1\n}\n"),
    ("Haskell", "a.hs", "add :: Int -> Int\nadd a = a\n"),
    ("OCaml", "a.ml", "let add a =\n  a\n"),
    (
        "Elixir",
        "a.ex",
        "defmodule A do\n  def add(a) do\n    a\n  end\nend\n",
    ),
    (
        "SQL",
        "a.sql",
        "CREATE FUNCTION add() RETURNS int AS $$ SELECT 1 $$;\n",
    ),
];

/// What `context`, `query`, `analyze complexity` and `analyze satd` read of a sample.
async fn found(dir: &Path, name: &str, code: &str) -> [bool; 4] {
    let file = dir.join(name);
    std::fs::write(&file, code).expect(name);
    let items = analyze_single_file(&file).await.map(|f| f.items);
    let is_add = |i: &AstItem| matches!(i, AstItem::Function { name, .. } if name.contains("add"));
    let context = items.is_ok_and(|items| items.iter().any(is_add));
    let index = crate::services::agent_context::AgentContextIndex::build(dir).expect(name);
    let query = index
        .functions
        .iter()
        .any(|f| f.function_name.contains("add"));
    // A run for a folder leaves out Scala, `--file` does not.
    let extension = name.split('.').nth(1).unwrap_or_default();
    let complexity = analyze_file_complexity_uncached(&file, None).await;
    let complexity = complexity
        .is_ok_and(|m| m.functions.iter().any(|f| f.name.contains("add")) || in_class(&m))
        && crate::cli::analysis_utilities::get_file_extensions(None).contains(&extension);
    let satd = SATDDetector::new().is_source_file(&file);
    std::fs::remove_file(&file).expect(name);
    [context, query, complexity, satd]
}

fn in_class(metrics: &crate::services::complexity::FileComplexityMetrics) -> bool {
    let mut methods = metrics.classes.iter().flat_map(|c| &c.methods);
    methods.any(|m| m.name.contains("add"))
}

#[tokio::test]
async fn the_languages_are_those_that_each_command_reads() {
    let dir = tempfile::tempdir().expect("folder");
    let readme = include_str!("../../README.md");
    let table = readme
        .split("### Supported Languages")
        .nth(1)
        .expect("table");
    for (language, name, code) in SAMPLES {
        let [context, query, complexity, satd] = found(dir.path(), name, code).await;
        let (_, reads_context, reads_satd) =
            entry(Path::new(name)).unwrap_or((language, true, true));
        assert_eq!((context, satd), (reads_context, reads_satd), "{language}");

        let mut rows = table.lines().filter(|l| l.starts_with("| "));
        let row = rows.find(|row| {
            let names = row.split('|').nth(1).unwrap_or_default();
            names.split(',').any(|n| n.trim() == language)
        });
        let cells = row.map(|row| row.split('|').skip(2).map(|cell| cell.trim() != "no"));
        let shown: Vec<bool> = cells.map_or(vec![false; 3], |cells| cells.take(3).collect());
        // `--features go-ast` and others add to the table.
        if cfg!(not(any(
            feature = "go-ast",
            feature = "java-ast",
            feature = "shell-ast"
        ))) {
            assert_eq!(
                context, query,
                "{language}: the README has one column for both"
            );
            assert_eq!([context, complexity, satd], shown[..], "{language}: README");
        }
    }
}

#[test]
fn unread_files_are_counted_by_language() {
    let dir = tempfile::tempdir().expect("folder");
    std::fs::create_dir(dir.path().join("target")).expect("target");
    for name in [
        "a.sql",
        "b.sql",
        "a.ex",
        "a.lua",
        "a.rs",
        "a.md",
        "target/c.sql",
    ] {
        std::fs::write(dir.path().join(name), "").expect(name);
    }
    let unread = |reader| unread_languages(dir.path(), reader).unwrap_or_default();
    assert_eq!(unread(Reader::Context), "1 Elixir, 2 SQL");
    assert_eq!(unread(Reader::Satd), "1 Elixir, 1 Lua, 2 SQL");
}
