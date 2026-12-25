#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::super::complexity::*;
    use crate::models::unified_ast::{
        AstDag, AstKind, FunctionKind, Language, NodeKey, UnifiedAstNode,
    };
    use proptest::prelude::*;

    proptest! {
        fn analyzer_never_panics_on_arbitrary_text(
            input in ".*"
        ) {
            let analyzer = WasmComplexityAnalyzer::new();

            // Should not panic
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                analyzer.analyze_text(&input)
            }));

            prop_assert!(result.is_ok());
        }


        fn complexity_values_are_reasonable(
            text in prop::string::string_regex("(func[^\n]*\n){0,50}.*").unwrap()
        ) {
            let analyzer = WasmComplexityAnalyzer::new();
            let result = analyzer.analyze_text(&text);

            prop_assert!(result.is_ok());
            let complexity = result.unwrap();

            // All values should be reasonable
            prop_assert!(complexity.memory_pressure >= 0.0);
            prop_assert!(complexity.hot_path_score >= 0.0);
            prop_assert!(complexity.estimated_gas >= 0.0);
            prop_assert!(complexity.indirect_call_overhead >= 0.0);

            // Values should be bounded
            prop_assert!(complexity.cyclomatic <= 10000);
            prop_assert!(complexity.cognitive <= 10000);
            prop_assert!(complexity.memory_pressure <= 10000.0);
            prop_assert!(complexity.max_loop_depth <= 1000);
        }

        fn complexity_increases_with_functions(
            base_lines in 0usize..100,
            func_count in 0usize..50,
        ) {
            let analyzer = WasmComplexityAnalyzer::new();

            // Create content with base lines
            let mut content = "// Base content\n".repeat(base_lines);

            // Add functions
            for i in 0..func_count {
                content.push_str(&format!("func test{}() {{}}\n", i));
            }

            let result = analyzer.analyze_text(&content);
            prop_assert!(result.is_ok());
            let complexity = result.unwrap();

            // Complexity should increase with function count
            let expected_min = (func_count * 2) as u32;
            prop_assert!(complexity.cyclomatic >= expected_min);
        }




    }

    #[test]
    fn test_edge_cases() {
        let analyzer = WasmComplexityAnalyzer::new();

        // Empty content
        let result = analyzer.analyze_text("").unwrap();
        assert_eq!(result.cyclomatic, 0);
        assert_eq!(result.max_loop_depth, 1); // Default value

        // Only whitespace
        let result = analyzer.analyze_text("   \n\t  \n").unwrap();
        assert_eq!(result.cyclomatic, 0);

        // Single function
        let result = analyzer.analyze_text("func test() {}").unwrap();
        assert_eq!(result.cyclomatic, 2);

        // Multiple functions on same line
        let result = analyzer
            .analyze_text("func a() {} func b() {} func c() {}")
            .unwrap();
        assert_eq!(result.cyclomatic, 6);
    }
}
