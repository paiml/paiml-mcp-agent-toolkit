#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tdg_coverage_tests {
    use super::*;
    use serde_json::json;
    use tokio_util::sync::CancellationToken;

    fn test_extra() -> RequestHandlerExtra {
        RequestHandlerExtra::new("test-request".to_string(), CancellationToken::new())
    }

    // === TdgTool Tests ===

    // === TdgCompareTool Tests ===

    // === Re-export Tests ===

    // === Args Deserialization Tests ===

    #[test]
    fn test_complexity_args_deserialization() {
        let json_str = r#"{"paths": ["src/"], "top_files": 5, "threshold": 20}"#;
        let args: ComplexityArgs = serde_json::from_str(json_str).unwrap();
        assert_eq!(args.paths, vec!["src/"]);
        assert_eq!(args.top_files, Some(5));
        assert_eq!(args.threshold, Some(20));
    }

    #[test]
    fn test_complexity_args_minimal() {
        let json_str = r#"{"paths": ["src/"]}"#;
        let args: ComplexityArgs = serde_json::from_str(json_str).unwrap();
        assert_eq!(args.paths, vec!["src/"]);
        assert_eq!(args.top_files, None);
        assert_eq!(args.threshold, None);
    }

    #[test]
    fn test_satd_args_deserialization() {
        let json_str = r#"{"paths": ["src/"], "include_resolved": true}"#;
        let args: SatdArgs = serde_json::from_str(json_str).unwrap();
        assert_eq!(args.paths, vec!["src/"]);
        assert!(args.include_resolved);
    }

    #[test]
    fn test_satd_args_default_include_resolved() {
        let json_str = r#"{"paths": ["src/"]}"#;
        let args: SatdArgs = serde_json::from_str(json_str).unwrap();
        assert!(!args.include_resolved);
    }

    #[test]
    fn test_dead_code_args_deserialization() {
        let json_str = r#"{"paths": ["src/"], "include_tests": true}"#;
        let args: DeadCodeArgs = serde_json::from_str(json_str).unwrap();
        assert_eq!(args.paths, vec!["src/"]);
        assert!(args.include_tests);
    }

    // === Integration Test with Real Paths ===

    #[tokio::test]
    async fn test_complexity_tool_with_current_file() {
        let tool = ComplexityTool::new();
        let args = json!({
            "paths": [file!()],
            "threshold": 100
        });
        let result = tool.handle(args, test_extra()).await;
        // Should succeed with a real file
        assert!(result.is_ok());
        let value = result.unwrap();
        assert_eq!(value["status"], "completed");
    }

    #[tokio::test]
    async fn test_satd_tool_with_current_file() {
        let tool = SatdTool::new();
        let args = json!({
            "paths": [file!()]
        });
        let result = tool.handle(args, test_extra()).await;
        assert!(result.is_ok());
        let value = result.unwrap();
        assert_eq!(value["status"], "completed");
    }

    /// A small crate: for a file of this one, the compiler would read all of pmat.
    #[tokio::test]
    async fn test_dead_code_tool_with_a_real_crate() {
        let temp = tempfile::tempdir().expect("a folder");
        let manifest = "[package]\nname = \"p\"\nversion = \"0.1.0\"\n[workspace]\n";
        std::fs::create_dir(temp.path().join("src")).expect("create src");
        std::fs::write(temp.path().join("Cargo.toml"), manifest).expect("write the manifest");
        std::fs::write(temp.path().join("src/main.rs"), "fn main() {}\nfn gone() {}\n")
            .expect("write the program");
        let args = json!({ "paths": [temp.path()] });
        let result = DeadCodeTool::new().handle(args, test_extra()).await;
        let value = result.expect("the tool answers");
        assert_eq!(value["status"], "completed");
        assert!(value.to_string().contains("gone"), "{value}");
    }

    // === R17-1 Regression Tests: dispatch correctness ===
    //
    // Each test asserts that the tool's response message contains a marker
    // that is specific to the CORRECT underlying analysis — so that a
    // future mis-wiring (as in R15 #3) would fail fast. Previously,
    // analyze_dag aliased to LintHotspotTool → message mentioned "Lint
    // hotspot"; analyze_big_o → "Coupling analysis"; analyze_deep_context
    // → "Churn analysis". These tests falsify that regression.

    #[tokio::test]
    async fn test_analyze_dag_tool_dispatches_to_dag() {
        let tool = AnalyzeDagTool::new();
        let args = json!({ "paths": [env!("CARGO_MANIFEST_DIR")] });
        let result = tool.handle(args, test_extra()).await;
        // Either succeeds with DAG output, or errors — but must NOT
        // return lint-hotspot / coupling / churn content.
        if let Ok(value) = result {
            let msg = value["message"].as_str().unwrap_or("");
            assert!(
                msg.contains("DAG") || msg.contains("dag"),
                "analyze_dag should produce DAG output, got: {msg}"
            );
            assert!(
                !msg.contains("Lint hotspot"),
                "analyze_dag must NOT dispatch to lint-hotspot (R17-1 regression): {msg}"
            );
            assert!(
                !msg.contains("Coupling"),
                "analyze_dag must NOT dispatch to coupling (R17-1 regression): {msg}"
            );
            assert!(
                !msg.contains("Churn"),
                "analyze_dag must NOT dispatch to churn (R17-1 regression): {msg}"
            );
        }
    }

    #[tokio::test]
    async fn test_analyze_big_o_tool_dispatches_to_big_o() {
        let tool = AnalyzeBigOTool::new();
        let args = json!({ "paths": [env!("CARGO_MANIFEST_DIR")] });
        let result = tool.handle(args, test_extra()).await;
        if let Ok(value) = result {
            let msg = value["message"].as_str().unwrap_or("");
            assert!(
                msg.contains("Big-O") || msg.contains("big_o") || msg.contains("big-o"),
                "analyze_big_o should produce Big-O output, got: {msg}"
            );
            assert!(
                !msg.contains("Coupling"),
                "analyze_big_o must NOT dispatch to coupling (R17-1 regression): {msg}"
            );
            assert!(
                !msg.contains("Lint hotspot"),
                "analyze_big_o must NOT dispatch to lint-hotspot (R17-1 regression): {msg}"
            );
            assert!(
                !msg.contains("Churn"),
                "analyze_big_o must NOT dispatch to churn (R17-1 regression): {msg}"
            );
        }
    }

    #[tokio::test]
    async fn test_analyze_deep_context_tool_dispatches_to_deep_context() {
        let tool = AnalyzeDeepContextTool::new();
        let args = json!({ "paths": [env!("CARGO_MANIFEST_DIR")] });
        let result = tool.handle(args, test_extra()).await;
        if let Ok(value) = result {
            let msg = value["message"].as_str().unwrap_or("");
            assert!(
                msg.contains("Deep context") || msg.contains("deep_context") || msg.contains("deep context"),
                "analyze_deep_context should produce deep-context output, got: {msg}"
            );
            assert!(
                !msg.contains("Churn"),
                "analyze_deep_context must NOT dispatch to churn (R17-1 regression): {msg}"
            );
            assert!(
                !msg.contains("Coupling"),
                "analyze_deep_context must NOT dispatch to coupling (R17-1 regression): {msg}"
            );
            assert!(
                !msg.contains("Lint hotspot"),
                "analyze_deep_context must NOT dispatch to lint-hotspot (R17-1 regression): {msg}"
            );
        }
    }

}
