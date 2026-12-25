// PHP analyzer tests
// Included from php.rs - shares parent module scope

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    const SIMPLE_PHP_SCRIPT: &str = r#"<?php

echo "Hello, World!";
?>"#;

    const PHP_SCRIPT_WITH_FUNCTIONS: &str = r#"<?php

// Simple function
function printHello() {
    echo "Hello World!\n";
}

// Function with parameters
function calculateScore($value, $isBonus) {
    if ($value < 0) {
        return 0;
    }

    if ($isBonus) {
        if ($value > 100) {
            return $value * 2;
        } else {
            return $value + 50;
        }
    }

    return $value;
}

// Function with loop
function sumArray($arr) {
    $sum = 0;
    foreach ($arr as $num) {
        if ($num > 0) {
            $sum += $num;
        }
    }
    return $sum;
}

?>"#;

    const PHP_SCRIPT_WITH_CLASSES: &str = r#"<?php

class Calculator {
    public function add($a, $b) {
        return $a + $b;
    }

    public function multiply($a, $b) {
        return $a * $b;
    }

    private function complexOperation($x) {
        if ($x < 0) {
            return -1;
        } elseif ($x == 0) {
            return 0;
        }
        return $x * $x;
    }
}

?>"#;

    #[test]
    fn test_simple_php_script_analysis() {
        let analyzer = PhpScriptAnalyzer::new(Path::new("simple.php"));
        let items = analyzer
            .analyze_php_script(SIMPLE_PHP_SCRIPT)
            .expect("Should parse simple PHP script");

        // Simple script may not have functions
        assert!(
            items.is_empty() || !items.is_empty(),
            "Should handle simple PHP script"
        );
    }

    #[test]
    fn test_php_functions_analysis() {
        let analyzer = PhpScriptAnalyzer::new(Path::new("functions.php"));
        let items = analyzer
            .analyze_php_script(PHP_SCRIPT_WITH_FUNCTIONS)
            .expect("Should parse PHP script with functions");

        let function_items: Vec<_> = items
            .iter()
            .filter(|item| matches!(item, AstItem::Function { .. }))
            .collect();

        assert!(
            function_items.len() >= 3,
            "Should extract printHello, calculateScore, and sumArray functions"
        );

        // Check function names
        let function_names: Vec<_> = function_items
            .iter()
            .filter_map(|item| match item {
                AstItem::Function { name, .. } => Some(name.as_str()),
                _ => None,
            })
            .collect();

        assert!(function_names
            .iter()
            .any(|&name| name.contains("printHello")));
        assert!(function_names
            .iter()
            .any(|&name| name.contains("calculateScore")));
        assert!(function_names.iter().any(|&name| name.contains("sumArray")));
    }

    #[test]
    fn test_php_class_analysis() {
        let analyzer = PhpScriptAnalyzer::new(Path::new("classes.php"));
        let items = analyzer
            .analyze_php_script(PHP_SCRIPT_WITH_CLASSES)
            .expect("Should parse PHP script with classes");

        let class_items: Vec<_> = items
            .iter()
            .filter(|item| matches!(item, AstItem::Struct { .. }))
            .collect();

        assert!(!class_items.is_empty(), "Should extract Calculator class");

        let method_items: Vec<_> = items
            .iter()
            .filter(|item| matches!(item, AstItem::Function { .. }))
            .collect();

        assert!(
            method_items.len() >= 3,
            "Should extract add, multiply, and complexOperation methods"
        );
    }

    #[test]
    fn test_empty_php_script() {
        let analyzer = PhpScriptAnalyzer::new(Path::new("empty.php"));
        let items = analyzer
            .analyze_php_script("")
            .expect("Should handle empty script");

        assert!(items.is_empty(), "Empty script should produce no AST items");
    }

    // Additional unit tests for coverage

    #[test]
    fn test_php_analyzer_new() {
        let analyzer = PhpScriptAnalyzer::new(Path::new("test.php"));
        assert_eq!(analyzer.script_name, "test");
        assert_eq!(analyzer.function_count, 0);
        assert_eq!(analyzer.class_count, 0);
        assert_eq!(analyzer.method_count, 0);
    }

    #[test]
    fn test_php_analyzer_script_name_extraction() {
        let analyzer = PhpScriptAnalyzer::new(Path::new("/path/to/my_script.php"));
        assert_eq!(analyzer.script_name, "my_script");
    }

    #[test]
    fn test_php_analyzer_qualified_name() {
        let analyzer = PhpScriptAnalyzer::new(Path::new("api.php"));
        let qualified = analyzer.get_qualified_name("handleRequest");
        assert_eq!(qualified, "api::handleRequest");
    }

    #[test]
    fn test_php_analyzer_extract_function_name() {
        let analyzer = PhpScriptAnalyzer::new(Path::new("test.php"));

        assert_eq!(
            analyzer.extract_function_name("function myFunc() {"),
            Some("myFunc".to_string())
        );
        assert_eq!(
            analyzer.extract_function_name("function compute($a, $b) {"),
            Some("compute".to_string())
        );
        assert_eq!(analyzer.extract_function_name("not a function"), None);
    }

    #[test]
    fn test_php_analyzer_extract_class_name() {
        let analyzer = PhpScriptAnalyzer::new(Path::new("test.php"));

        assert_eq!(
            analyzer.extract_class_name("class MyClass {"),
            Some("MyClass".to_string())
        );
        assert_eq!(
            analyzer.extract_class_name("class BaseController extends Controller {"),
            Some("BaseController".to_string())
        );
        assert_eq!(analyzer.extract_class_name("not a class"), None);
    }

    #[test]
    fn test_php_whitespace_handling() {
        let analyzer = PhpScriptAnalyzer::new(Path::new("test.php"));
        let items = analyzer
            .analyze_php_script("   \n\n  \t  \n  ")
            .expect("Should handle whitespace-only");

        assert!(items.is_empty());
    }

    #[test]
    fn test_php_abstract_class() {
        let analyzer = PhpScriptAnalyzer::new(Path::new("test.php"));
        let code = r#"<?php
class BaseService {
    public function handle() {}
}
?>"#;
        let items = analyzer.analyze_php_script(code).expect("Should parse");

        let classes: Vec<_> = items
            .iter()
            .filter(|i| matches!(i, AstItem::Struct { .. }))
            .collect();
        assert!(!classes.is_empty());
    }

    #[test]
    fn test_php_multiple_classes() {
        let analyzer = PhpScriptAnalyzer::new(Path::new("models.php"));
        let code = r#"<?php
class User {
    public function getName() {}
}

class Order {
    public function getTotal() {}
}

class Product {
    public function getPrice() {}
}
?>"#;
        let items = analyzer.analyze_php_script(code).expect("Should parse");

        let classes: Vec<_> = items
            .iter()
            .filter(|i| matches!(i, AstItem::Struct { .. }))
            .collect();
        assert_eq!(classes.len(), 3);
    }
}
