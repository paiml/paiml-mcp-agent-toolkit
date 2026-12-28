#![cfg_attr(coverage_nightly, coverage(off))]
//! Compatibility shim for `ast_python` module during migration to new AST architecture
//!
//! This module provides backward compatibility for services still using the old Python AST API.
//! It will be removed once all services are migrated to the new `ast::` module.

use anyhow::Result;
use std::path::Path;

use crate::models::error::TemplateError;
use crate::services::context::FileContext;
use crate::services::file_classifier::FileClassifier;
use crate::services::unified_python_analyzer::{AnalysisError, UnifiedPythonAnalyzer};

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
}
