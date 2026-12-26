use super::super::{scripting, systems};
use super::*;
use crate::cli::language_analyzer::analyze_file_complexity;

/// GH-2718: each function had the number of its whole file, and `if (…) {` was a function.
#[tokio::test]
async fn context_measures_a_function_as_analyze_complexity_does() {
    let js = "function plain(a) {\n  return a;\n}\n\nfunction busy(a) {\n  if (a > 1) {\n    \
              for (const b of a) {\n      while (b) {\n        b();\n      }\n    }\n  }\n  return a;\n}\n";
    let py = "def plain(a):\n    return a\n\n\ndef busy(a):\n    if a > 1:\n        \
              for b in a:\n            while b:\n                b()\n    return a\n";
    let go = "package main\n\nfunc plain(a int) int {\n\treturn a\n}\n\nfunc busy(a int) int {\n\t\
              if a > 1 {\n\t\tfor a > 2 {\n\t\t\tif a > 3 {\n\t\t\t\ta--\n\t\t\t}\n\t\t}\n\t}\n\treturn a\n}\n";
    let lua = "function plain(a)\n  return a\nend\n\nfunction busy(a)\n  if a > 1 then\n    \
               while a > 2 do\n      if a > 3 then\n        a = a - 1\n      end\n    end\n  end\n  return a\nend\n";
    let dir = tempfile::tempdir().expect("a folder");
    for (name, text) in [
        ("a.js", js),
        ("a.ts", js),
        ("a.py", py),
        ("a.go", go),
        ("a.lua", lua),
    ] {
        if name == "a.go" && !cfg!(feature = "go-ast") {
            continue; // this build has no analyzer for Go
        }
        let file = dir.path().join(name);
        std::fs::write(&file, text).expect("a source file");
        match name {
            "a.py" => drop(scripting::analyze_python_language(&file).await),
            "a.go" => drop(systems::analyze_go_language(&file).await),
            "a.lua" => {}
            _ => drop(scripting::analyze_typescript_language(&file).await),
        }
        let shown = |metrics: FileComplexityMetrics| -> Vec<(String, u16, u16)> {
            let functions = metrics.functions.into_iter();
            functions
                .map(|f| (f.name, f.metrics.cyclomatic, f.metrics.cognitive))
                .collect()
        };
        let context = shown(analyze_single_file_complexity(&file).await.expect(name));
        let analyze = shown(analyze_file_complexity(&file, text).await.expect(name));
        assert_eq!(context, analyze, "{name}");
        let names: Vec<_> = context.iter().map(|f| f.0.as_str()).collect();
        assert_eq!(names, ["plain", "busy"], "{name}");
        assert_eq!(context[0].1, 1, "{name}: `plain` has one path");
        assert_eq!(context[1].1, 4, "{name}: `busy` has three branches");
    }
}
