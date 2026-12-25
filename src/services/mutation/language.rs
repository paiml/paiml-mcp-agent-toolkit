#![cfg_attr(coverage_nightly, coverage(off))]
//! Language adapter system for mutation testing

// Sprint 63: Use centralized language detection
use super::operators::MutationOperator;
use anyhow::Result;
use async_trait::async_trait;
use std::path::Path;

/// Trait for language-specific AST operations
#[async_trait]
pub trait LanguageAdapter: Send + Sync {
    /// Language name (e.g., "rust", "python")
    fn name(&self) -> &str;

    /// File extensions for this language
    fn extensions(&self) -> &[&str];

    /// Parse source code to AST
    async fn parse(&self, source: &str) -> Result<String>;

    /// Unparse AST back to source code
    async fn unparse(&self, ast: &str) -> Result<String>;

    /// Get mutation operators for this language
    fn mutation_operators(&self) -> Vec<Box<dyn MutationOperator>>;

    /// Run tests for this language
    async fn run_tests(&self, source_file: &Path) -> Result<TestRunResult>;
}

/// Test run result
#[derive(Debug, Clone)]
pub struct TestRunResult {
    pub passed: bool,
    pub failures: Vec<String>,
    pub execution_time_ms: u64,
    pub stdout: String,
    pub stderr: String,
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    struct MockAdapter;

    #[async_trait]
    impl LanguageAdapter for MockAdapter {
        fn name(&self) -> &str {
            "mock"
        }

        fn extensions(&self) -> &[&str] {
            &["mock"]
        }

        async fn parse(&self, source: &str) -> Result<String> {
            Ok(source.to_string())
        }

        async fn unparse(&self, ast: &str) -> Result<String> {
            Ok(ast.to_string())
        }

        fn mutation_operators(&self) -> Vec<Box<dyn MutationOperator>> {
            vec![]
        }

        async fn run_tests(&self, _source_file: &Path) -> Result<TestRunResult> {
            Ok(TestRunResult {
                passed: true,
                failures: vec![],
                execution_time_ms: 100,
                stdout: String::new(),
                stderr: String::new(),
            })
        }
    }

    // Sprint 25: Dogfooding - Additional edge case tests

    #[test]
    fn test_test_run_result_construction() {
        let result = TestRunResult {
            passed: true,
            failures: vec!["test1".to_string()],
            execution_time_ms: 250,
            stdout: "output".to_string(),
            stderr: "errors".to_string(),
        };

        assert!(result.passed);
        assert_eq!(result.failures.len(), 1);
        assert_eq!(result.execution_time_ms, 250);
        assert_eq!(result.stdout, "output");
        assert_eq!(result.stderr, "errors");
    }

    // Sprint 63: Multi-Language Detection Integration Tests
}
