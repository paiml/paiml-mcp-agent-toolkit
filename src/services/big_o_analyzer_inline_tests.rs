// Inline unit tests for BigOAnalyzer
// This file is include!()'d into big_o_analyzer.rs scope.
// NO use imports or #! inner attributes allowed.

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_analyzer_creation() {
        let _analyzer = BigOAnalyzer::new();
        // Basic creation test - passes if compilation succeeds
    }

    #[test]
    fn test_complexity_analysis() {
        let analyzer = BigOAnalyzer::new();

        let rust_code = r#"
        fn bubble_sort(mut arr: Vec<i32>) -> Vec<i32> {
            for i in 0..arr.len() {
                for j in 0..arr.len() - 1 - i {
                    if arr[j] > arr[j + 1] {
                        arr.swap(j, j + 1);
                    }
                }
            }
            arr
        }
        "#;

        let result = analyzer.analyze_function_complexity("bubble_sort", rust_code, "rust");
        assert_eq!(result.time_complexity.class, BigOClass::Quadratic);
    }

    #[test]
    fn test_analyze_linear_function() {
        let analyzer = BigOAnalyzer::new();

        let linear_code = r#"
        fn sum(arr: &[i32]) -> i32 {
            let mut total = 0;
            for x in arr {
                total += x;
            }
            total
        }
        "#;

        let result = analyzer.analyze_function_complexity("sum", linear_code, "rust");
        assert_eq!(result.time_complexity.class, BigOClass::Linear);
    }

    #[test]
    fn test_analyze_constant_function() {
        let analyzer = BigOAnalyzer::new();

        let const_code = r#"
        fn get_first(arr: &[i32]) -> Option<i32> {
            arr.first().copied()
        }
        "#;

        let result = analyzer.analyze_function_complexity("get_first", const_code, "rust");
        assert_eq!(result.time_complexity.class, BigOClass::Constant);
    }

    #[test]
    fn test_big_o_class_display() {
        let constant = BigOClass::Constant;
        let linear = BigOClass::Linear;
        let quadratic = BigOClass::Quadratic;

        // Verify Display trait works
        assert_eq!(format!("{:?}", constant), "Constant");
        assert_eq!(format!("{:?}", linear), "Linear");
        assert_eq!(format!("{:?}", quadratic), "Quadratic");
    }

    /// The class that `analyze big-o` reports for a function `f`.
    fn class_of(language: &str, code: &str) -> BigOClass {
        let analyzer = BigOAnalyzer::new();
        let result = analyzer.analyze_function_complexity("f", code, language);
        result.time_complexity.class
    }

    #[test]
    fn loops_after_each_other_are_not_nested() {
        let python = "def f(a):\n    for x in a:\n        p(x)\n    for y in a:\n        p(y)\n";
        assert_eq!(class_of("python", python), BigOClass::Linear);
        let set = "def f(a):\n    for x in {1, 2}:\n        for y in a:\n            p(x, y)\n";
        assert_eq!(class_of("python", set), BigOClass::Quadratic);
        let c = "void f(int n) {\n  for (;n;)\n    g();\n  for (;n;) h();\n  for (;n;) { g(); }\n}\n";
        assert_eq!(class_of("c", c), BigOClass::Linear);
        let text = "def f(a):\n    \"\"\"\n    for each item\n    \"\"\"\n    return a\n";
        assert_eq!(class_of("python", text), BigOClass::Constant);
    }

    #[test]
    fn a_nested_loop_counts_after_another_block_has_ended() {
        let rust = "fn f(a: &[i32]) {\n    for x in a {\n        if *x < 0 {\n            p(x);\n        }\n        for y in a {\n            p(y);\n        }\n    }\n}\n";
        assert_eq!(class_of("rust", rust), BigOClass::Quadratic);
        assert_eq!(class_of("javascript", rust), BigOClass::Quadratic);
        let named = "fn f(a: &[i32]) {\n    'rows: for x in a {\n        for y in a.map(|z| { z }) {\n            for z in a {\n                break 'rows;\n            }\n        }\n    }\n}\n";
        assert_eq!(class_of("rust", named), BigOClass::Cubic);
        let next_line = "void f(int n)\n{\n  while (n)\n  {\n    char open = '}';\n    while (n)\n      g();\n  }\n}\n";
        assert_eq!(class_of("c", next_line), BigOClass::Quadratic);
    }

    #[test]
    fn the_declaration_of_a_function_is_not_a_call() {
        let plain = "int f(int a, int b) {\n  return a + b;\n}\n";
        assert_eq!(class_of("c", plain), BigOClass::Constant);
        let method = "public int f(int a)\n{\n    return a;\n}\n";
        assert_eq!(class_of("java", method), BigOClass::Constant);
        let recursive = "int f(int n) {\n  return n == 0 ? 0 : 1 + f(n - 1);\n}\n";
        assert_eq!(class_of("c", recursive), BigOClass::Unknown);
        let python = "def f(n):\n    p(f(n - 1))\n    return {n: 1}\n";
        assert_eq!(class_of("python", python), BigOClass::Unknown);
    }
}
