#![cfg_attr(coverage_nightly, coverage(off))]
//! Compatibility shim for `ast_python` module during migration to new AST architecture
//!
//! This module provides backward compatibility for services still using the old Python AST API.
//! It will be removed once all services are migrated to the new `ast::` module.

use anyhow::Result;
use std::path::Path;

use crate::cli::language_analyzer::{analyze_with_heuristics, Language};
use crate::models::error::TemplateError;
use crate::services::complexity::FileComplexityMetrics;
use crate::services::context::FileContext;
use crate::services::file_classifier::FileClassifier;
use crate::services::unified_python_analyzer::{AnalysisError, UnifiedPythonAnalyzer};

/// Analyze a Python file and return complexity metrics (compatibility function)
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn analyze_python_file_with_complexity(
    path: &Path,
    classifier: Option<&FileClassifier>,
) -> Result<FileComplexityMetrics, TemplateError> {
    // Delegate to the version with classifier
    analyze_python_file_with_complexity_and_classifier(path, classifier).await
}

/// Analyze a Python file with optional classifier (compatibility function)
async fn analyze_python_file_with_complexity_and_classifier(
    path: &Path,
    _classifier: Option<&FileClassifier>,
) -> Result<FileComplexityMetrics, TemplateError> {
    // Read the file content
    let content = tokio::fs::read_to_string(path)
        .await
        .map_err(TemplateError::Io)?;

    // The counter behind `pmat analyze complexity`
    analyze_with_heuristics(path, &content, Language::Python)
        .map_err(|e| TemplateError::InvalidUtf8(e.to_string()))
}

/// Analyze a Python file and return context (compatibility function)
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn analyze_python_file(path: &Path) -> Result<FileContext, TemplateError> {
    analyze_python_file_with_classifier(path, None).await
}

/// Analyze a Python file with optional classifier and return context (compatibility function)
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn analyze_python_file_with_classifier(
    path: &Path,
    _classifier: Option<&FileClassifier>,
) -> Result<FileContext, TemplateError> {
    let analyzer = UnifiedPythonAnalyzer::new(path.to_path_buf());
    let items = analyzer.items_and_imports().await.map_err(|e| match e {
        AnalysisError::Io(e) => TemplateError::Io(e),
        e => TemplateError::InvalidUtf8(e.to_string()),
    })?;

    Ok(FileContext {
        path: path.display().to_string(),
        language: "python".to_string(),
        items,
        complexity_metrics: None,
    })
}

#[cfg(test)]
mod ast_python_compat_tests {
    //! Covers ast_python_compat.rs (45 uncov on broad, 0% cov).
    //! Drives the 4 public async fns through PythonStrategy on a
    //! realistic in-memory Python source so the conversion code paths
    //! (functions/types/imports) execute.
    use super::*;

    fn write_py(tmp: &tempfile::TempDir, name: &str, body: &str) -> std::path::PathBuf {
        let path = tmp.path().join(name);
        std::fs::write(&path, body).unwrap();
        path
    }

    const SAMPLE: &str = r#"
import os
from collections import defaultdict

class MyClass:
    pass

def hello():
    return "world"

def another():
    if True:
        return 1
    return 2
"#;

    #[tokio::test]
    async fn test_analyze_python_file_with_complexity_returns_metrics() {
        let tmp = tempfile::tempdir().unwrap();
        let p = write_py(&tmp, "a.py", SAMPLE);
        let metrics = analyze_python_file_with_complexity(&p, None).await.unwrap();
        // Path roundtrip + non-panic execution.
        assert_eq!(metrics.path, p.to_string_lossy());
    }

    /// GH-2717: the graph showed `class_0` and `function_0`, and no edge.
    #[tokio::test]
    async fn the_graph_has_the_names_and_the_imports_of_the_files() {
        let tmp = tempfile::tempdir().expect("test");
        let shop = "import os.path as p\nfrom .helper import total, tax\nimport shop\n\n\nclass Shop:\n    \
                    async def add(self, a):\n        return total(a)\n\n\ndef _main():\n    pass\n";
        let mut files = Vec::new();
        for (name, text) in [
            ("shop.py", shop),
            ("helper.py", "def total(a):\n    return a\n"),
        ] {
            write_py(&tmp, name, text);
            let mut file = analyze_python_file(&tmp.path().join(name))
                .await
                .expect("test");
            file.path = name.to_string();
            files.push(file);
        }
        let names: Vec<_> = files[0]
            .items
            .iter()
            .map(|item| item.display_name())
            .collect();
        assert_eq!(
            names,
            ["os.path", ".helper", "shop", "Shop", "Shop::add", "_main"]
        );

        let project = crate::services::context::ProjectContext {
            project_type: "python".to_string(),
            files,
            summary: crate::services::context::ProjectSummary {
                total_files: 2,
                total_functions: 3,
                total_structs: 1,
                total_enums: 0,
                total_traits: 0,
                total_impls: 0,
                dependencies: vec![],
            },
            graph: None,
        };
        let graph = crate::services::dag_builder::DagBuilder::build_from_project(&project);
        let line = |id: &str| graph.nodes.get(id).map(|node| node.line_number);
        assert_eq!(line("shop::Shop"), Some(6));
        assert_eq!(line("shop::Shop::add"), Some(7));
        assert_eq!(line("helper::total"), Some(1));
        let edges: Vec<_> = (graph.edges.iter()).map(|e| (&*e.from, &*e.to)).collect();
        assert_eq!(edges, [("shop", "helper")], "one edge, and none to itself");
    }

    /// GH-2717: each function had complexity 1 and 10 lines.
    #[tokio::test]
    async fn the_complexity_is_that_of_the_function() {
        let tmp = tempfile::tempdir().expect("test");
        let path = write_py(&tmp, "a.py", SAMPLE);
        let file = analyze_python_file_with_complexity(&path, None)
            .await
            .expect("test");
        let measured: Vec<_> = (file.functions.iter())
            .map(|f| (&*f.name, f.line_start, f.metrics.cyclomatic))
            .collect();
        assert_eq!(measured, [("hello", 8, 1), ("another", 11, 2)]);
    }

    #[tokio::test]
    async fn test_analyze_python_file_with_complexity_with_classifier() {
        let tmp = tempfile::tempdir().unwrap();
        let p = write_py(&tmp, "b.py", SAMPLE);
        let classifier = FileClassifier::default();
        let _metrics = analyze_python_file_with_complexity(&p, Some(&classifier))
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn test_analyze_python_file_returns_context() {
        let tmp = tempfile::tempdir().unwrap();
        let p = write_py(&tmp, "c.py", SAMPLE);
        let ctx = analyze_python_file(&p).await.unwrap();
        // Items vector should reflect imports + functions + classes.
        assert!(!ctx.items.is_empty(), "items must populate from sample");
    }

    #[tokio::test]
    async fn test_analyze_python_file_with_classifier_path_alias() {
        let tmp = tempfile::tempdir().unwrap();
        let p = write_py(&tmp, "d.py", SAMPLE);
        let classifier = FileClassifier::default();
        let ctx = analyze_python_file_with_classifier(&p, Some(&classifier))
            .await
            .unwrap();
        assert!(!ctx.items.is_empty());
    }

    #[tokio::test]
    async fn test_analyze_python_file_empty_source_no_panic() {
        let tmp = tempfile::tempdir().unwrap();
        let p = write_py(&tmp, "empty.py", "");
        // Even empty source must not panic — items may be empty.
        let _ = analyze_python_file(&p).await.unwrap();
    }

    #[tokio::test]
    async fn test_analyze_python_file_missing_file_returns_err() {
        let p = std::path::Path::new("/tmp/pmat_missing_python_xyz.py");
        let result = analyze_python_file(p).await;
        assert!(result.is_err(), "missing file must propagate as error");
    }

    #[tokio::test]
    async fn test_analyze_python_file_with_complexity_missing_file_returns_err() {
        let p = std::path::Path::new("/tmp/pmat_missing_complexity_xyz.py");
        let result = analyze_python_file_with_complexity(p, None).await;
        assert!(result.is_err());
    }
}
