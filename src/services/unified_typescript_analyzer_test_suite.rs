// Included by unified_typescript_analyzer.rs — do NOT add `use` or `#!` attributes here.

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::NamedTempFile;

    // === UnifiedTypeScriptAnalyzer creation tests ===

    #[test]
    fn test_analyzer_initial_parse_count() {
        let path = PathBuf::from("test.ts");
        let analyzer = UnifiedTypeScriptAnalyzer::new(path);
        assert_eq!(analyzer.parse_count(), 0);
    }

    // === Analyze tests ===

    #[tokio::test]
    async fn test_parse_count_increments() {
        let temp_file = NamedTempFile::with_suffix(".ts").expect("internal error");
        std::fs::write(temp_file.path(), "function main() {}").expect("internal error");

        let analyzer = UnifiedTypeScriptAnalyzer::new(temp_file.path().to_path_buf());

        assert_eq!(analyzer.parse_count(), 0);

        let _ = analyzer.analyze().await;
        assert_eq!(analyzer.parse_count(), 1);
    }

    #[tokio::test]
    async fn test_analyze_simple_function() {
        let temp_file = NamedTempFile::with_suffix(".ts").expect("internal error");
        std::fs::write(
            temp_file.path(),
            "function greet(name: string) { return 'Hello ' + name; }",
        )
        .expect("internal error");

        let analyzer = UnifiedTypeScriptAnalyzer::new(temp_file.path().to_path_buf());
        let result = analyzer.analyze().await;

        assert!(result.is_ok());
        let analysis = result.unwrap();
        assert!(!analysis.file_metrics.functions.is_empty());
    }

    #[tokio::test]
    async fn test_analyze_multiple_functions() {
        let temp_file = NamedTempFile::with_suffix(".ts").expect("internal error");
        std::fs::write(
            temp_file.path(),
            r#"
            function foo() { return 1; }
            function bar() { return 2; }
            const baz = () => 3;
            "#,
        )
        .expect("internal error");

        let analyzer = UnifiedTypeScriptAnalyzer::new(temp_file.path().to_path_buf());
        let result = analyzer.analyze().await;

        assert!(result.is_ok());
        let analysis = result.unwrap();
        assert!(analysis.file_metrics.functions.len() >= 2);
    }

    async fn check_analyze(content: &str) {
        let temp_file = NamedTempFile::with_suffix(".ts").expect("internal error");
        std::fs::write(temp_file.path(), content).expect("internal error");

        let analyzer = UnifiedTypeScriptAnalyzer::new(temp_file.path().to_path_buf());
        let result = analyzer.analyze().await;

        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_analyze_async_function() {
        check_analyze("async function fetchData() { return await fetch('url'); }").await;
    }

    #[tokio::test]
    async fn test_analyze_arrow_function() {
        check_analyze("const add = (a: number, b: number) => a + b;").await;
    }

    #[tokio::test]
    async fn test_analyze_class_with_methods() {
        check_analyze(
            r#"
            class Calculator {
                add(a: number, b: number) { return a + b; }
                subtract(a: number, b: number) { return a - b; }
            }
            "#,
        )
        .await;
    }

    #[tokio::test]
    async fn test_analyze_complex_control_flow() {
        let temp_file = NamedTempFile::with_suffix(".ts").expect("internal error");
        std::fs::write(
            temp_file.path(),
            r#"
            function complex(x: number) {
                if (x > 0) {
                    for (let i = 0; i < x; i++) {
                        if (i % 2 === 0) {
                            console.log(i);
                        }
                    }
                } else {
                    while (x < 0) {
                        x++;
                    }
                }
                return x;
            }
            "#,
        )
        .expect("internal error");

        let analyzer = UnifiedTypeScriptAnalyzer::new(temp_file.path().to_path_buf());
        let result = analyzer.analyze().await;

        assert!(result.is_ok());
        let analysis = result.unwrap();
        // Complexity should be higher due to control flow
        assert!(analysis.file_metrics.total_complexity.cyclomatic > 1);
    }

    #[tokio::test]
    async fn test_analyze_nonexistent_file() {
        let analyzer = UnifiedTypeScriptAnalyzer::new(PathBuf::from("/nonexistent/file.ts"));
        let result = analyzer.analyze().await;

        assert!(result.is_err());
        if let Err(AnalysisError::Io(_)) = result {
            // Expected error type
        } else {
            panic!("Expected Io error");
        }
    }

    #[tokio::test]
    async fn test_analyze_empty_file() {
        let temp_file = NamedTempFile::with_suffix(".ts").expect("internal error");
        std::fs::write(temp_file.path(), "").expect("internal error");

        let analyzer = UnifiedTypeScriptAnalyzer::new(temp_file.path().to_path_buf());
        let result = analyzer.analyze().await;

        assert!(result.is_ok());
        let analysis = result.unwrap();
        assert!(analysis.file_metrics.functions.is_empty());
    }

    #[tokio::test]
    async fn test_analyze_only_comments() {
        check_analyze("// This is a comment\n/* Another comment */").await;
    }

    #[tokio::test]
    async fn test_analyze_interface_only() {
        check_analyze("interface User { name: string; age: number; }").await;
    }

    #[tokio::test]
    async fn test_analyze_type_alias() {
        let temp_file = NamedTempFile::with_suffix(".ts").expect("internal error");
        std::fs::write(temp_file.path(), "type ID = string | number;").expect("internal error");

        let analyzer = UnifiedTypeScriptAnalyzer::new(temp_file.path().to_path_buf());
        let result = analyzer.analyze().await;

        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_parse_count_multiple_calls() {
        let temp_file = NamedTempFile::with_suffix(".ts").expect("internal error");
        std::fs::write(temp_file.path(), "const x = 1;").expect("internal error");

        let analyzer = UnifiedTypeScriptAnalyzer::new(temp_file.path().to_path_buf());

        // Call analyze multiple times
        let _ = analyzer.analyze().await;
        let _ = analyzer.analyze().await;
        let _ = analyzer.analyze().await;

        assert_eq!(analyzer.parse_count(), 3);
    }

    #[tokio::test]
    async fn test_unified_analysis_file_path_in_metrics() {
        let temp_file = NamedTempFile::with_suffix(".ts").expect("internal error");
        std::fs::write(temp_file.path(), "const x = 1;").expect("internal error");

        let analyzer = UnifiedTypeScriptAnalyzer::new(temp_file.path().to_path_buf());
        let result = analyzer.analyze().await.unwrap();

        assert!(result.file_metrics.path.contains(".ts"));
    }

    // === AnalysisError tests ===

    #[test]
    fn test_analysis_error_io_display() {
        let err = AnalysisError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "file not found",
        ));
        let display = format!("{}", err);
        assert!(display.contains("Failed to read file"));
    }

    #[test]
    fn test_analysis_error_parse_display() {
        let err = AnalysisError::Parse("syntax error at line 1".to_string());
        let display = format!("{}", err);
        assert!(display.contains("Failed to parse TypeScript"));
    }

    #[test]
    fn test_analysis_error_debug() {
        let err = AnalysisError::Parse("test".to_string());
        let debug = format!("{:?}", err);
        assert!(debug.contains("Parse"));
    }
}
