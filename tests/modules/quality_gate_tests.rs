use pmat::quality::complexity::ComplexityAnalyzer;
use proptest::prelude::*;

#[cfg(test)]
mod quality_gate_tests {
    use super::*;

    proptest! {
        #[test]
        fn proptest_complexity_calculation_correctness(
            num_conditions in 1..20usize,
            num_loops in 0..5usize,
        ) {
            // Property: Complexity increases monotonically with conditions and loops
            let code1 = generate_code_with_complexity(num_conditions, num_loops);
            let code2 = generate_code_with_complexity(num_conditions + 1, num_loops);
            let code3 = generate_code_with_complexity(num_conditions, num_loops + 1);

            let analyzer = ComplexityAnalyzer::new();
            let complexity1 = analyzer.analyze_string(&code1).unwrap();
            let complexity2 = analyzer.analyze_string(&code2).unwrap();
            let complexity3 = analyzer.analyze_string(&code3).unwrap();

            // More conditions means higher complexity
            prop_assert!(complexity2.cyclomatic >= complexity1.cyclomatic);
            // More loops means higher complexity
            prop_assert!(complexity3.cyclomatic >= complexity1.cyclomatic);

            // Complexity should be at least num_conditions + num_loops + 1
            prop_assert!(complexity1.cyclomatic >= (num_conditions + num_loops + 1) as u32);
        }
    }

    // Helper functions
    fn generate_code_with_complexity(num_conditions: usize, num_loops: usize) -> String {
        let mut code = String::from("fn test_func(x: i32) -> i32 {\n");
        code.push_str("    let mut result = 0;\n");

        // Add nested loops
        for i in 0..num_loops {
            code.push_str(&format!("    for i{} in 0..10 {{\n", i));
        }

        // Add conditions
        for i in 0..num_conditions {
            code.push_str(&format!("    if x > {} {{\n", i));
            code.push_str(&format!("        result += {};\n", i));
            code.push_str("    }\n");
        }

        // Close loops
        for _ in 0..num_loops {
            code.push_str("    }\n");
        }

        code.push_str("    result\n}\n");
        code
    }
}
