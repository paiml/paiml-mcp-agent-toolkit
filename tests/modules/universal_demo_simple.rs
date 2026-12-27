//! Simple integration tests for Universal Demo
//!
//! These tests verify basic functionality works.

#[cfg(test)]
mod tests {
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn test_import_variants() {
        use pmat::services::context::AstItem;

        // Test that Import variant exists and works
        let import = AstItem::Import {
            module: "test".to_string(),
            items: vec![],
            alias: None,
            line: 1,
        };

        assert_eq!(import.display_name(), "test");
    }

    #[tokio::test]
    async fn test_local_repo_analysis() {
        use pmat::services::deep_context::{DeepContextAnalyzer, DeepContextConfig};

        // Create a temporary directory with some files
        let temp_dir = TempDir::new().unwrap();
        let test_file = temp_dir.path().join("test.py");
        fs::write(&test_file, "# Test file\nimport os\nprint('hello')").unwrap();

        // Analyze it
        let config = DeepContextConfig::default();
        let analyzer = DeepContextAnalyzer::new(config);
        let path = temp_dir.path().to_path_buf();
        let result = analyzer.analyze_project(&path).await.unwrap();

        // Basic validation
        assert!(result.metadata.project_root.exists());
        assert!(result.qa_verification.is_some());
    }

    #[tokio::test]
    async fn test_quality_gates_pass() {
        use pmat::services::deep_context::{DeepContextAnalyzer, DeepContextConfig};
        use pmat::services::quality_gates::VerificationStatus;

        // Create a test project
        let temp_dir = TempDir::new().unwrap();

        // Add multiple files
        for i in 0..5 {
            let file = temp_dir.path().join(format!("file{}.py", i));
            fs::write(&file, format!("# File {}\nprint('test')", i)).unwrap();
        }

        // Analyze
        let config = DeepContextConfig::default();
        let analyzer = DeepContextAnalyzer::new(config);
        let path = temp_dir.path().to_path_buf();
        let result = analyzer.analyze_project(&path).await.unwrap();

        // Check quality gates
        if let Some(qa) = result.qa_verification {
            // Should pass or be partial (not fail)
            assert_ne!(
                qa.overall,
                VerificationStatus::Fail,
                "Quality gates should not fail for simple project"
            );
        }
    }
}
