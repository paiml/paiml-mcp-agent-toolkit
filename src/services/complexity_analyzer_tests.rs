//! TDD Tests for Accurate Complexity Analysis
//!
//! Sprint 63: Fixes complexity false positives using industry-standard algorithms
//! Following Toyota Way TDD principles with comprehensive coverage

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod accurate_complexity_tests {
    use crate::services::accurate_complexity_analyzer::AccurateComplexityAnalyzer;
    use std::fs;
    use tempfile::TempDir;

    /// Test cyclomatic complexity calculation matches industry standard
    #[tokio::test]
    async fn test_cyclomatic_complexity_calculation() {
        let temp_dir = TempDir::new().unwrap();
        let test_file = temp_dir.path().join("test.rs");

        // Function with if, else, match, loop = complexity 5
        fs::write(
            &test_file,
            r#"
            fn complex_function(x: i32) -> i32 {
                if x > 0 {                      // +1
                    if x > 10 {                 // +1
                        20
                    } else {                    
                        10
                    }
                } else if x < -10 {            // +1
                    match x {                   // +1 for match
                        -20 => 1,
                        -30 => 2,
                        _ => 3,
                    }
                } else {
                    for i in 0..5 {             // +1
                        println!("{}", i);
                    }
                    0
                }
            }
        "#,
        )
        .unwrap();

        let analyzer = AccurateComplexityAnalyzer::new();
        let result = analyzer.analyze_file(&test_file).await.unwrap();

        assert_eq!(result.functions.len(), 1);
        assert_eq!(
            result.functions[0].cyclomatic_complexity, 6,
            "Expected cyclomatic complexity of 6 (1 base + 5 decision points: if, nested if, else if, match, for loop)"
        );
    }

    /// Test cognitive complexity with nesting weights
    #[tokio::test]
    async fn test_cognitive_complexity_calculation() {
        let temp_dir = TempDir::new().unwrap();
        let test_file = temp_dir.path().join("test.rs");

        // Nested structures increase cognitive complexity
        fs::write(
            &test_file,
            r#"
            fn nested_function(x: i32) -> i32 {
                if x > 0 {                      // +1 (nesting 0)
                    for i in 0..x {             // +2 (nesting 1)
                        if i % 2 == 0 {         // +3 (nesting 2)
                            if i > 5 {          // +4 (nesting 3)
                                return i;
                            }
                        }
                    }
                }
                0
            }
        "#,
        )
        .unwrap();

        let analyzer = AccurateComplexityAnalyzer::new();
        let result = analyzer.analyze_file(&test_file).await.unwrap();

        assert_eq!(result.functions.len(), 1);
        assert!(
            result.functions[0].cognitive_complexity >= 4,
            "Cognitive complexity should be ≥4 for nested function with 4 control structures, got: {}",
            result.functions[0].cognitive_complexity
        );
    }

    /// Test that simple functions have low complexity
    #[tokio::test]
    async fn test_simple_function_low_complexity() {
        let temp_dir = TempDir::new().unwrap();
        let test_file = temp_dir.path().join("test.rs");

        fs::write(
            &test_file,
            r#"
            fn simple_add(a: i32, b: i32) -> i32 {
                a + b
            }
            
            fn simple_multiply(x: i32) -> i32 {
                x * 2
            }
        "#,
        )
        .unwrap();

        let analyzer = AccurateComplexityAnalyzer::new();
        let result = analyzer.analyze_file(&test_file).await.unwrap();

        assert_eq!(result.functions.len(), 2);
        for func in &result.functions {
            assert_eq!(
                func.cyclomatic_complexity, 1,
                "Simple functions should have complexity of 1"
            );
            assert_eq!(
                func.cognitive_complexity, 0,
                "Simple functions should have cognitive complexity of 0"
            );
        }
    }

    async fn check_complexity(content: &str, message: &str) {
        let temp_dir = TempDir::new().unwrap();
        let test_file = temp_dir.path().join("test.rs");

        fs::write(&test_file, content).unwrap();

        let analyzer = AccurateComplexityAnalyzer::new();
        let result = analyzer.analyze_file(&test_file).await.unwrap();

        assert_eq!(result.functions[0].cyclomatic_complexity, 4, "{message}");
    }

    /// Test match expressions: pure lookup table stays +1, non-lookup counts non-_ arms + guards (GH-2849)
    #[tokio::test]
    async fn test_match_complexity() {
        let temp_dir = TempDir::new().expect("tempdir");
        let test_file = temp_dir.path().join("test.rs");
        fs::write(
            &test_file,
            r#"
            fn lookup_table(n: i32) -> i32 {
                match n {
                    1 => 10,
                    2 => 20,
                    3 => 30,
                    4 => 40,
                    _ => 0,
                }
            }

            fn match_with_guards(x: Option<i32>) -> i32 {
                match x {
                    Some(n) if n > 0 => n * 2,
                    Some(n) if n < 0 => -n,
                    Some(0) => 0,
                    None => -1,
                }
            }

            fn match_with_branch(n: i32, flag: bool) -> i32 {
                match n {
                    1 => if flag { 10 } else { 11 },
                    2 => 20,
                    3 => 30,
                    _ => 0,
                }
            }
        "#,
        )
        .expect("write test.rs");

        let analyzer = AccurateComplexityAnalyzer::new();
        let result = analyzer
            .analyze_file(&test_file)
            .await
            .expect("analyze test.rs");
        assert_eq!(result.functions.len(), 3);
        assert_eq!(
            result.functions[0].cyclomatic_complexity, 2,
            "Pure lookup match should be base(1) + lookup(1) = 2"
        );
        assert_eq!(
            result.functions[1].cyclomatic_complexity, 7,
            "Guarded match should be base(1) + 4 non-_ arms + 2 guards = 7"
        );
        assert_eq!(
            result.functions[2].cyclomatic_complexity, 5,
            "Match with nested if should be base(1) + 3 non-_ arms + 1 if = 5"
        );
    }

    /// Test boolean operators (&&, ||) add to complexity
    #[tokio::test]
    async fn test_boolean_operator_complexity() {
        check_complexity(
            r#"
            fn boolean_logic(a: bool, b: bool, c: bool) -> bool {
                if a && b || c {    // +3 (if + && + ||)
                    true
                } else {
                    false
                }
            }
        "#,
            "Boolean operators should add to complexity: base(1) + if(1) + &&(1) + ||(1) = 4",
        )
        .await;
    }

    /// Test the `?` operator does NOT add to cyclomatic complexity (GH-573).
    /// `?` is error propagation, not a McCabe decision point; standard
    /// cyclomatic and the per-file gate analyzer don't count it.
    #[tokio::test]
    async fn test_question_mark_operator() {
        let temp_dir = TempDir::new().unwrap();
        let test_file = temp_dir.path().join("test.rs");

        fs::write(
            &test_file,
            r#"
            fn try_function() -> Result<i32, String> {
                let x = some_operation()?;
                let y = another_op()?;
                Ok(x + y)
            }

            fn some_operation() -> Result<i32, String> {
                Ok(42)
            }

            fn another_op() -> Result<i32, String> {
                Ok(10)
            }
        "#,
        )
        .unwrap();

        let analyzer = AccurateComplexityAnalyzer::new();
        let result = analyzer.analyze_file(&test_file).await.unwrap();

        let try_fn = result
            .functions
            .iter()
            .find(|f| f.name.contains("try_function"))
            .unwrap();
        assert_eq!(
            try_fn.cyclomatic_complexity, 1,
            "? operator must not add to cyclomatic complexity (base 1, no branches)"
        );
    }

    /// Test while and loop constructs
    #[tokio::test]
    async fn test_loop_complexity() {
        check_complexity(
            r#"
            fn loop_function(mut x: i32) -> i32 {
                while x > 0 {           // +1
                    x -= 1;
                }
                
                loop {                  // +1
                    if x < -10 {        // +1
                        break;
                    }
                    x -= 1;
                }
                
                x
            }
        "#,
            "while and loop should each add 1 to complexity",
        )
        .await;
    }

    /// Test recursion detection for cognitive complexity
    #[tokio::test]
    async fn test_recursion_cognitive_complexity() {
        let temp_dir = TempDir::new().unwrap();
        let test_file = temp_dir.path().join("test.rs");

        fs::write(
            &test_file,
            r#"
            fn factorial(n: u32) -> u32 {
                if n <= 1 {
                    1
                } else {
                    n * factorial(n - 1)  // Recursive call adds cognitive weight
                }
            }
        "#,
        )
        .unwrap();

        let analyzer = AccurateComplexityAnalyzer::new();
        let result = analyzer.analyze_file(&test_file).await.unwrap();

        assert!(
            result.functions[0].cognitive_complexity >= 2,
            "Recursive functions should have cognitive complexity ≥2 (if + recursion), got: {}",
            result.functions[0].cognitive_complexity
        );
    }
}
