// ============================================================
// StrategyRegistry Tests
// ============================================================

// ============================================================
// TypeScript Strategy Tests (feature-gated)
// ============================================================

#[cfg(feature = "typescript-ast")]
mod typescript_tests {}

// ============================================================
// JavaScript Strategy Tests (feature-gated)
// ============================================================

#[cfg(feature = "typescript-ast")]
mod javascript_tests {}

// ============================================================
// Python Strategy Tests (feature-gated)
// ============================================================

#[cfg(feature = "python-ast")]
mod python_tests {}

// ============================================================
// C Strategy Tests (feature-gated)
// ============================================================

#[cfg(feature = "c-ast")]
mod c_tests {

    // ============================================================
    // CAstStrategy Helper Function Tests
    // ============================================================
}

// ============================================================
// C++ Strategy Tests (feature-gated)
// ============================================================

#[cfg(feature = "c-ast")]
mod cpp_tests {

    // ============================================================
    // CppAstStrategy Helper Function Tests
    // ============================================================
}

// ============================================================
// Kotlin Strategy Tests (feature-gated)
// ============================================================

#[cfg(feature = "kotlin-ast")]
mod kotlin_tests {
    use super::*;

    #[test]
    fn test_kotlin_strategy_supports_kt() {
        let strategy = KotlinAstStrategy;
        assert!(strategy.supports_extension("kt"));
    }

    #[test]
    fn test_kotlin_strategy_supports_kts() {
        let strategy = KotlinAstStrategy;
        assert!(strategy.supports_extension("kts"));
    }

    #[test]
    fn test_kotlin_strategy_rejects_others() {
        let strategy = KotlinAstStrategy;
        assert!(!strategy.supports_extension("java"));
        assert!(!strategy.supports_extension("rs"));
        assert!(!strategy.supports_extension(""));
    }

    #[test]
    fn test_registry_has_kotlin_strategy() {
        let registry = StrategyRegistry::new();
        assert!(registry.get_strategy("kt").is_some());
        assert!(registry.get_strategy("kts").is_some());
    }

    // ============================================================
    // KotlinAstStrategy Helper Function Tests
    // ============================================================

    #[test]
    fn test_kotlin_extract_function_name_simple() {
        let source = "fun greet(name: String): String";
        let name = KotlinAstStrategy::extract_function_name(source);
        assert_eq!(name, Some("greet".to_string()));
    }

    #[test]
    fn test_kotlin_extract_function_name_no_params() {
        let source = "fun main()";
        let name = KotlinAstStrategy::extract_function_name(source);
        assert_eq!(name, Some("main".to_string()));
    }

    #[test]
    fn test_kotlin_extract_function_name_no_fun() {
        let source = "val x = 5";
        let name = KotlinAstStrategy::extract_function_name(source);
        assert_eq!(name, None);
    }

    #[test]
    fn test_kotlin_extract_function_name_no_paren() {
        let source = "fun incomplete";
        let name = KotlinAstStrategy::extract_function_name(source);
        assert_eq!(name, None);
    }

    #[test]
    fn test_kotlin_extract_class_name_regular() {
        let source = "class MyClass";
        let name = KotlinAstStrategy::extract_class_name(source);
        assert_eq!(name, Some("MyClass".to_string()));
    }

    #[test]
    fn test_kotlin_extract_class_name_with_constructor() {
        let source = "class Person(val name: String)";
        let name = KotlinAstStrategy::extract_class_name(source);
        assert_eq!(name, Some("Person".to_string()));
    }

    #[test]
    fn test_kotlin_extract_class_name_with_inheritance() {
        let source = "class Child: Parent";
        let name = KotlinAstStrategy::extract_class_name(source);
        assert_eq!(name, Some("Child".to_string()));
    }

    #[test]
    fn test_kotlin_extract_class_name_data_class() {
        let source = "data class User(val id: Int, val name: String)";
        let name = KotlinAstStrategy::extract_class_name(source);
        assert_eq!(name, Some("User".to_string()));
    }

    #[test]
    fn test_kotlin_extract_class_name_enum_class() {
        let source = "enum class Color { RED, GREEN, BLUE }";
        let name = KotlinAstStrategy::extract_class_name(source);
        assert_eq!(name, Some("Color".to_string()));
    }

    #[test]
    fn test_kotlin_extract_class_name_interface() {
        let source = "interface Drawable";
        let name = KotlinAstStrategy::extract_class_name(source);
        assert_eq!(name, Some("Drawable".to_string()));
    }

    #[test]
    fn test_kotlin_extract_class_name_object() {
        let source = "object Singleton";
        let name = KotlinAstStrategy::extract_class_name(source);
        assert_eq!(name, Some("Singleton".to_string()));
    }

    #[test]
    fn test_kotlin_extract_class_name_with_generic() {
        let source = "class Container<T>";
        let name = KotlinAstStrategy::extract_class_name(source);
        assert_eq!(name, Some("Container".to_string()));
    }

    #[test]
    fn test_kotlin_extract_class_name_no_keyword() {
        let source = "fun main() {}";
        let name = KotlinAstStrategy::extract_class_name(source);
        assert_eq!(name, None);
    }

    #[test]
    fn test_kotlin_byte_pos_to_line_first() {
        let content_lines = vec!["package com.example", "class Test"];
        let line = KotlinAstStrategy::byte_pos_to_line(0, &content_lines);
        assert_eq!(line, 1);
    }

    #[test]
    fn test_kotlin_byte_pos_to_line_second() {
        let content_lines = vec!["package com.example", "class Test"];
        // package com.example = 19 + 1 = 20
        let line = KotlinAstStrategy::byte_pos_to_line(20, &content_lines);
        assert_eq!(line, 2);
    }

    #[test]
    fn test_kotlin_byte_pos_to_line_beyond() {
        let content_lines = vec!["line1"];
        let line = KotlinAstStrategy::byte_pos_to_line(1000, &content_lines);
        assert_eq!(line, 1);
    }

    #[test]
    fn test_kotlin_byte_pos_to_line_empty() {
        let content_lines: Vec<&str> = vec![];
        let line = KotlinAstStrategy::byte_pos_to_line(0, &content_lines);
        assert_eq!(line, 0);
    }
}

// ============================================================
// Edge Case Tests
// ============================================================

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod property_tests {

    // Feature-gated property tests for Kotlin strategy helpers
    #[cfg(feature = "kotlin-ast")]
    proptest! {
        /// Property: Kotlin byte_pos_to_line returns valid line numbers
        #[test]
        fn kotlin_byte_pos_always_returns_valid_line(pos in 0usize..10000, num_lines in 1usize..100) {
            let lines: Vec<&str> = (0..num_lines).map(|_| "kotlin").collect();
            let result = KotlinAstStrategy::byte_pos_to_line(pos, &lines);
            prop_assert!(result >= 1 || lines.is_empty());
            prop_assert!(result <= num_lines || lines.is_empty());
        }

        /// Property: function name extraction requires "fun " keyword
        #[test]
        fn kotlin_function_name_requires_fun(source in "[a-z ()]+") {
            let result = KotlinAstStrategy::extract_function_name(&source);
            if !source.contains("fun ") {
                prop_assert!(result.is_none());
            }
        }
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod integration_tests {

    #[cfg(feature = "typescript-ast")]
    mod typescript_integration {}

    #[cfg(feature = "python-ast")]
    mod python_integration {}

    #[cfg(feature = "c-ast")]
    mod c_integration {}

    #[cfg(feature = "kotlin-ast")]
    mod kotlin_integration {
        use super::*;

        #[tokio::test]
        async fn test_kotlin_strategy_analyze_simple() {
            let temp_dir = TempDir::new().expect("Failed to create temp dir");
            let file_path = temp_dir.path().join("test.kt");

            std::fs::write(
                &file_path,
                r#"
package com.example

fun greet(name: String): String {
    return "Hello, $name!"
}

class Greeter(private val name: String) {
    fun greet(): String = "Hello, $name!"
}

data class User(val id: Int, val name: String)

enum class Status { ACTIVE, INACTIVE }
"#,
            )
            .expect("Failed to write test file");

            let strategy = KotlinAstStrategy;
            let classifier = FileClassifier::default();
            let result = strategy.analyze(&file_path, &classifier).await;

            assert!(result.is_ok());
            let context = result.unwrap();
            assert!(context.language == "kotlin" || context.language == "kt");
        }
    }
}
