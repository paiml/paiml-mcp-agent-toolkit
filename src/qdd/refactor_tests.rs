// Refactoring engine tests
// Included by refactor.rs — shares parent module scope

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    #[allow(unused_imports)]
    use std::io::Write;
    #[allow(unused_imports)]
    use std::path::PathBuf;
    #[allow(unused_imports)]
    use tempfile::NamedTempFile;

    /// GH-2710: it used to return broken code as the refactored version.
    #[tokio::test]
    async fn refactoring_is_refused() {
        let spec = RefactorSpec {
            file_path: PathBuf::from("src/lib.rs"),
            function_name: None,
            target_metrics: QualityProfile::standard().thresholds,
        };
        let engine = QualityRefactoringEngine::new(QualityProfile::standard());
        let refusal = engine.refactor(&spec).await.expect_err("not implemented");
        assert!(refusal.to_string().contains("src/lib.rs is unchanged"));
    }

}
