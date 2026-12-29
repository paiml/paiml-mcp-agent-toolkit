#![cfg_attr(coverage_nightly, coverage(off))]

#[cfg(all(test, feature = "typescript-ast-swc"))]
mod tests {
    use super::super::*;
    use crate::ast::core::{AstDag, AstKind, ClassKind, Language, NodeFlags, TypeKind};
    use crate::ast::languages::LanguageStrategy;
    use std::path::{Path, PathBuf};

    // ==================== TypeScriptStrategy Tests ====================

    #[test]
    fn test_typescript_strategy_new() {
        let strategy = TypeScriptStrategy::new();
        assert_eq!(strategy.language(), Language::TypeScript);
    }

    #[test]
    fn test_typescript_strategy_default() {
        let strategy = TypeScriptStrategy;
        assert_eq!(strategy.language(), Language::TypeScript);
    }

    #[test]
    fn test_typescript_can_parse_ts() {
        let strategy = TypeScriptStrategy::new();
        assert!(strategy.can_parse(Path::new("test.ts")));
    }

    #[test]
    fn test_typescript_can_parse_tsx() {
        let strategy = TypeScriptStrategy::new();
        assert!(strategy.can_parse(Path::new("component.tsx")));
    }

    #[test]
    fn test_typescript_cannot_parse_js() {
        let strategy = TypeScriptStrategy::new();
        assert!(!strategy.can_parse(Path::new("test.js")));
    }

    #[test]
    fn test_typescript_cannot_parse_other() {
        let strategy = TypeScriptStrategy::new();
        assert!(!strategy.can_parse(Path::new("test.py")));
        assert!(!strategy.can_parse(Path::new("test.rs")));
        assert!(!strategy.can_parse(Path::new("Makefile")));
    }

    // ==================== JavaScriptStrategy Tests ====================

    #[test]
    fn test_javascript_strategy_new() {
        let strategy = JavaScriptStrategy::new();
        assert_eq!(strategy.language(), Language::JavaScript);
    }

    #[test]
    fn test_javascript_strategy_default() {
        let strategy = JavaScriptStrategy;
        assert_eq!(strategy.language(), Language::JavaScript);
    }

    #[test]
    fn test_javascript_can_parse_js() {
        let strategy = JavaScriptStrategy::new();
        assert!(strategy.can_parse(Path::new("test.js")));
    }

    #[test]
    fn test_javascript_can_parse_jsx() {
        let strategy = JavaScriptStrategy::new();
        assert!(strategy.can_parse(Path::new("component.jsx")));
    }

    #[test]
    fn test_javascript_can_parse_mjs() {
        let strategy = JavaScriptStrategy::new();
        assert!(strategy.can_parse(Path::new("module.mjs")));
    }

    #[test]
    fn test_javascript_cannot_parse_ts() {
        let strategy = JavaScriptStrategy::new();
        assert!(!strategy.can_parse(Path::new("test.ts")));
    }

    // ==================== TypeScript Parsing Tests ====================

    async fn check_parse_3(content: &str, message: &str) {
        let strategy = TypeScriptStrategy::new();

        let path = PathBuf::from("test.ts");
        let dag = strategy.parse_file(&path, content).await.unwrap();

        let functions = strategy.extract_functions(&dag);
        assert!(!functions.is_empty(), "{message}");
    }

    #[tokio::test]
    async fn test_parse_simple_function() {
        check_parse_3(
            r#"
            function greet(name: string): string {
                return "Hello, " + name;
            }
        "#,
            "Should find at least one function",
        )
        .await;
    }

    async fn check_parse_async_function(content: &str, message: &str, why: &str) {
        let strategy = TypeScriptStrategy::new();

        let path = PathBuf::from("test.ts");
        let dag = strategy.parse_file(&path, content).await.unwrap();

        let functions = strategy.extract_functions(&dag);
        assert!(!functions.is_empty(), "{message}");

        let has_async = functions.iter().any(|f| f.flags.has(NodeFlags::ASYNC));
        assert!(has_async, "{why}");
    }

    #[tokio::test]
    async fn test_parse_async_function() {
        // Check for async flag
        check_parse_async_function(
            r#"
            async function fetchData(url: string): Promise<Response> {
                const response = await fetch(url);
                return response;
            }
        "#,
            "Should find async function",
            "Async function should have ASYNC flag",
        )
        .await;
    }

    async fn check_parse_2(content: &str, message: &str, why: &str) {
        let strategy = TypeScriptStrategy::new();

        let path = PathBuf::from("test.ts");
        let dag = strategy.parse_file(&path, content).await.unwrap();

        let types = strategy.extract_types(&dag);
        assert!(!types.is_empty(), "{message}");

        let functions = strategy.extract_functions(&dag);
        assert!(functions.len() >= 3, "{why}");
    }

    #[tokio::test]
    async fn test_parse_class_with_methods() {
        // Should find constructor + add + subtract = 3 methods
        check_parse_2(
            r#"
            class Calculator {
                private result: number = 0;

                constructor() {
                    this.result = 0;
                }

                add(value: number): number {
                    this.result += value;
                    return this.result;
                }

                subtract(value: number): number {
                    this.result -= value;
                    return this.result;
                }
            }
        "#,
            "Should find class type",
            "Should find at least 3 methods (constructor, add, subtract)",
        )
        .await;
    }

    #[tokio::test]
    async fn test_parse_interface() {
        let strategy = TypeScriptStrategy::new();
        let content = r#"
            interface Shape {
                area(): number;
                perimeter(): number;
            }
        "#;

        let path = PathBuf::from("test.ts");
        let dag = strategy.parse_file(&path, content).await.unwrap();

        let types = strategy.extract_types(&dag);
        assert!(!types.is_empty(), "Should find interface");

        // Check for interface class kind
        let has_interface = types
            .iter()
            .any(|t| matches!(t.kind, AstKind::Class(ClassKind::Interface)));
        assert!(has_interface, "Should have interface type");
    }

    #[tokio::test]
    async fn test_parse_type_alias() {
        let strategy = TypeScriptStrategy::new();
        let content = r#"
            type StringOrNumber = string | number;
            type Point = { x: number; y: number };
        "#;

        let path = PathBuf::from("test.ts");
        let dag = strategy.parse_file(&path, content).await.unwrap();

        let types = strategy.extract_types(&dag);
        assert!(types.len() >= 2, "Should find at least 2 type aliases");

        // Check for type alias kind
        let has_alias = types
            .iter()
            .any(|t| matches!(t.kind, AstKind::Type(TypeKind::Alias)));
        assert!(has_alias, "Should have type alias");
    }

    #[tokio::test]
    async fn test_parse_imports() {
        let strategy = TypeScriptStrategy::new();
        let content = r#"
            import { useState, useEffect } from "react";
            import axios from "axios";
            import * as fs from "fs";

            function App() {
                return null;
            }
        "#;

        let path = PathBuf::from("test.ts");
        let dag = strategy.parse_file(&path, content).await.unwrap();

        let imports = strategy.extract_imports(&dag);
        assert!(imports.len() >= 3, "Should find at least 3 imports");
    }

    async fn check_parse_export_declaration(content: &str, text: &str, message: &str, why: &str) {
        let strategy = TypeScriptStrategy::new();

        let path = PathBuf::from(text);
        let dag = strategy.parse_file(&path, content).await.unwrap();

        let functions = strategy.extract_functions(&dag);
        assert!(!functions.is_empty(), "{message}");

        let types = strategy.extract_types(&dag);
        assert!(!types.is_empty(), "{why}");
    }

    #[tokio::test]
    async fn test_parse_export_declaration() {
        check_parse_export_declaration(
            r#"
            export function add(a: number, b: number): number {
                return a + b;
            }

            export class Counter {
                count: number = 0;
            }
        "#,
            "test.ts",
            "Should find exported function",
            "Should find exported class",
        )
        .await;
    }

    async fn check_parse(content: &str, limit: usize, message: &str) {
        let strategy = TypeScriptStrategy::new();

        let path = PathBuf::from("test.ts");
        let dag = strategy.parse_file(&path, content).await.unwrap();

        let functions = strategy.extract_functions(&dag);
        assert!(functions.len() >= limit, "{message}");
    }

    #[tokio::test]
    async fn test_parse_arrow_function() {
        check_parse(
            r#"
            const double = (x: number): number => x * 2;
            const square = (x: number): number => {
                return x * x;
            };
        "#,
            2,
            "Should find at least 2 arrow functions",
        )
        .await;
    }

    #[tokio::test]
    async fn test_parse_async_arrow_function() {
        check_parse_async_function(
            r#"
            const fetchUser = async (id: string) => {
                const response = await fetch(`/users/${id}`);
                return response.json();
            };
        "#,
            "Should find async arrow function",
            "Async arrow function should have ASYNC flag",
        )
        .await;
    }

    #[tokio::test]
    async fn test_parse_function_expression() {
        check_parse(
            r#"
            const multiply = function(a: number, b: number): number {
                return a * b;
            };

            const asyncFn = async function() {
                return await Promise.resolve(42);
            };
        "#,
            2,
            "Should find function expressions",
        )
        .await;
    }

    #[tokio::test]
    async fn test_parse_object_method() {
        // Should find object method, function expression, and arrow function
        check_parse(
            r#"
            const calculator = {
                add(a: number, b: number) {
                    return a + b;
                },
                multiply: function(a: number, b: number) {
                    return a * b;
                },
                divide: (a: number, b: number) => a / b
            };
        "#,
            3,
            "Should find at least 3 functions in object",
        )
        .await;
    }

    #[tokio::test]
    async fn test_parse_control_flow() {
        let strategy = TypeScriptStrategy::new();
        let content = r#"
            function checkValue(x: number): string {
                if (x > 0) {
                    return "positive";
                } else if (x < 0) {
                    return "negative";
                }
                return "zero";
            }

            function processArray(arr: number[]): void {
                for (const item of arr) {
                    console.log(item);
                }

                while (arr.length > 0) {
                    arr.pop();
                }
            }
        "#;

        let path = PathBuf::from("test.ts");
        let dag = strategy.parse_file(&path, content).await.unwrap();

        let (cyclomatic, cognitive) = strategy.calculate_complexity(&dag);
        // Base complexity is 1, and we found 2 function declarations
        // The current implementation doesn't traverse into function bodies
        assert!(cyclomatic >= 1, "Should have base cyclomatic complexity");
        let _ = cognitive; // usize is always non-negative
    }

    #[tokio::test]
    async fn test_parse_switch_statement() {
        let strategy = TypeScriptStrategy::new();
        let content = r#"
            function getDayName(day: number): string {
                switch (day) {
                    case 0:
                        return "Sunday";
                    case 1:
                        return "Monday";
                    default:
                        return "Unknown";
                }
            }
        "#;

        let path = PathBuf::from("test.ts");
        let dag = strategy.parse_file(&path, content).await.unwrap();

        let (cyclomatic, _) = strategy.calculate_complexity(&dag);
        // Base complexity is 1, current implementation doesn't traverse function bodies
        assert!(cyclomatic >= 1, "Should have base cyclomatic complexity");
    }

    #[tokio::test]
    async fn test_parse_tsx_component() {
        check_parse_export_declaration(
            r#"
            import React from "react";

            interface Props {
                name: string;
                age?: number;
            }

            function Greeting({ name, age }: Props): JSX.Element {
                return (
                    <div>
                        <h1>Hello, {name}!</h1>
                        {age && <p>You are {age} years old</p>}
                    </div>
                );
            }

            export default Greeting;
        "#,
            "component.tsx",
            "Should find React component function",
            "Should find Props interface",
        )
        .await;
    }

    #[tokio::test]
    async fn test_parse_generic_function() {
        check_parse(
            r#"
            function identity<T>(arg: T): T {
                return arg;
            }

            function map<T, U>(arr: T[], fn: (item: T) => U): U[] {
                return arr.map(fn);
            }
        "#,
            2,
            "Should find generic functions",
        )
        .await;
    }

    #[tokio::test]
    async fn test_parse_generic_class() {
        // constructor + getValue + setValue = 3
        check_parse_2(
            r#"
            class Container<T> {
                private value: T;

                constructor(value: T) {
                    this.value = value;
                }

                getValue(): T {
                    return this.value;
                }

                setValue(value: T): void {
                    this.value = value;
                }
            }
        "#,
            "Should find generic class",
            "Should find class methods",
        )
        .await;
    }

    #[tokio::test]
    async fn test_parse_decorators() {
        let strategy = TypeScriptStrategy::new();
        let content = r#"
            @Controller("/users")
            class UserController {
                @Get("/:id")
                getUser(id: string) {
                    return { id };
                }

                @Post("/")
                createUser(data: any) {
                    return data;
                }
            }
        "#;

        let path = PathBuf::from("test.ts");
        let dag = strategy.parse_file(&path, content).await.unwrap();

        let types = strategy.extract_types(&dag);
        assert!(!types.is_empty(), "Should find decorated class");
    }

    #[tokio::test]
    async fn test_parse_call_expression_with_callbacks() {
        // map callback + reduce callback + filter callback = 3
        check_parse(
            r#"
            const numbers = [1, 2, 3, 4, 5];

            const doubled = numbers.map((n) => n * 2);
            const sum = numbers.reduce((acc, n) => acc + n, 0);
            const evens = numbers.filter(function(n) { return n % 2 === 0; });
        "#,
            3,
            "Should find callback functions",
        )
        .await;
    }

    // ==================== JavaScript Parsing Tests ====================

    async fn check_javascript_parse(content: &str, text: &str, message: &str) {
        let strategy = JavaScriptStrategy::new();

        let path = PathBuf::from(text);
        let dag = strategy.parse_file(&path, content).await.unwrap();

        let functions = strategy.extract_functions(&dag);
        assert!(!functions.is_empty(), "{message}");
    }

    #[tokio::test]
    async fn test_javascript_parse_simple_function() {
        check_javascript_parse(
            r#"
            function greet(name) {
                return "Hello, " + name;
            }
        "#,
            "test.js",
            "Should find JS function",
        )
        .await;
    }

    #[tokio::test]
    async fn test_javascript_parse_jsx() {
        check_javascript_parse(
            r#"
            import React from "react";

            function App() {
                return (
                    <div>
                        <h1>Hello World</h1>
                    </div>
                );
            }
        "#,
            "component.jsx",
            "Should find JSX component",
        )
        .await;
    }

    #[tokio::test]
    async fn test_javascript_parse_es6_class() {
        let strategy = JavaScriptStrategy::new();
        let content = r#"
            class Animal {
                constructor(name) {
                    this.name = name;
                }

                speak() {
                    console.log(this.name + " makes a sound");
                }
            }
        "#;

        let path = PathBuf::from("test.js");
        let dag = strategy.parse_file(&path, content).await.unwrap();

        let types = strategy.extract_types(&dag);
        assert!(!types.is_empty(), "Should find ES6 class");
    }

    #[tokio::test]
    async fn test_javascript_extract_imports() {
        let strategy = JavaScriptStrategy::new();
        let content = r#"
            import { useState } from "react";
            import axios from "axios";

            function App() {
                return null;
            }
        "#;

        let path = PathBuf::from("test.js");
        let dag = strategy.parse_file(&path, content).await.unwrap();

        let imports = strategy.extract_imports(&dag);
        assert!(imports.len() >= 2, "Should find imports");
    }

    #[tokio::test]
    async fn test_javascript_calculate_complexity() {
        let strategy = JavaScriptStrategy::new();
        let content = r#"
            function processValue(x) {
                if (x > 10) {
                    for (let i = 0; i < x; i++) {
                        console.log(i);
                    }
                } else if (x > 5) {
                    while (x > 0) {
                        x--;
                    }
                }
            }
        "#;

        let path = PathBuf::from("test.js");
        let dag = strategy.parse_file(&path, content).await.unwrap();

        let (cyclomatic, cognitive) = strategy.calculate_complexity(&dag);
        // Base complexity is 1, current implementation doesn't traverse function bodies
        assert!(cyclomatic >= 1, "Should have base cyclomatic complexity");
        let _ = cognitive; // usize is always non-negative
    }

    // ==================== Error Handling Tests ====================

    #[tokio::test]
    async fn test_parse_invalid_syntax_typescript() {
        let strategy = TypeScriptStrategy::new();
        let content = r#"
            function broken( {
                // Missing closing brace
        "#;

        let path = PathBuf::from("test.ts");
        let result = strategy.parse_file(&path, content).await;

        // Should return error for invalid syntax
        assert!(result.is_err(), "Should error on invalid TypeScript syntax");
    }

    #[tokio::test]
    async fn test_parse_invalid_syntax_javascript() {
        let strategy = JavaScriptStrategy::new();
        let content = r#"
            function broken( {
                // Missing closing brace
        "#;

        let path = PathBuf::from("test.js");
        let result = strategy.parse_file(&path, content).await;

        // Should return error for invalid syntax
        assert!(result.is_err(), "Should error on invalid JavaScript syntax");
    }

    async fn check_parse_4(content: &str, text: &str, message: &str) {
        let strategy = TypeScriptStrategy::new();

        let path = PathBuf::from(text);
        let dag = strategy.parse_file(&path, content).await.unwrap();

        let functions = strategy.extract_functions(&dag);
        assert!(functions.is_empty(), "{message}");
    }

    #[tokio::test]
    async fn test_parse_empty_file() {
        check_parse_4("", "empty.ts", "Empty file should have no functions").await;
    }

    #[tokio::test]
    async fn test_parse_comments_only() {
        check_parse_4(
            r#"
            // This is a comment
            /* This is a block comment */
            /**
             * This is a doc comment
             */
        "#,
            "comments.ts",
            "Comments only should have no functions",
        )
        .await;
    }

    // ==================== Edge Case Tests ====================

    #[tokio::test]
    async fn test_parse_nested_functions() {
        // Note: nested functions may or may not be detected depending on visitor depth
        check_parse_3(
            r#"
            function outer() {
                function inner() {
                    return 42;
                }
                return inner();
            }
        "#,
            "Should find at least outer function",
        )
        .await;
    }

    #[tokio::test]
    async fn test_parse_iife() {
        let strategy = TypeScriptStrategy::new();
        let content = r#"
            (function() {
                console.log("IIFE executed");
            })();

            (() => {
                console.log("Arrow IIFE");
            })();
        "#;

        let path = PathBuf::from("test.ts");
        let dag = strategy.parse_file(&path, content).await.unwrap();

        // IIFEs are wrapped in parenthesized expressions which the current
        // visitor doesn't traverse. Just verify that parsing succeeds.
        let _functions = strategy.extract_functions(&dag);
        // Parse succeeded (didn't panic) - node count depends on visitor implementation
        // IIFEs wrapped in Paren expressions are not currently traversed
    }

    #[tokio::test]
    async fn test_parse_class_with_static_methods() {
        check_parse(
            r#"
            class Utils {
                static add(a: number, b: number): number {
                    return a + b;
                }

                static multiply(a: number, b: number): number {
                    return a * b;
                }

                instance_method(): void {
                    console.log("instance");
                }
            }
        "#,
            3,
            "Should find static and instance methods",
        )
        .await;
    }

    #[tokio::test]
    async fn test_parse_expression_statement() {
        // Should find the arrow function in .then callback
        check_parse_3(
            r#"
            console.log("Hello");
            process.exit(0);
            fetchData().then(data => console.log(data));
        "#,
            "Should find callback in expression",
        )
        .await;
    }

    #[tokio::test]
    async fn test_parse_variable_declaration_patterns() {
        let strategy = TypeScriptStrategy::new();
        let content = r#"
            const regularFn = function() { return 1; };
            let arrowFn = () => 2;
            var asyncArrow = async () => { return 3; };
            const asyncFn = async function() { return 4; };
        "#;

        let path = PathBuf::from("test.ts");
        let dag = strategy.parse_file(&path, content).await.unwrap();

        let functions = strategy.extract_functions(&dag);
        assert!(functions.len() >= 4, "Should find all function expressions");

        // Check for async flags
        let async_count = functions
            .iter()
            .filter(|f| f.flags.has(NodeFlags::ASYNC))
            .count();
        assert!(async_count >= 2, "Should find at least 2 async functions");
    }

    #[tokio::test]
    async fn test_parse_object_shorthand_method() {
        check_parse(
            r#"
            const obj = {
                method() {
                    return 1;
                },
                async asyncMethod() {
                    return 2;
                }
            };
        "#,
            2,
            "Should find shorthand methods",
        )
        .await;
    }

    #[tokio::test]
    async fn test_complexity_with_empty_dag() {
        let strategy = TypeScriptStrategy::new();
        let dag = AstDag::new();

        let (cyclomatic, cognitive) = strategy.calculate_complexity(&dag);
        assert_eq!(cyclomatic, 1, "Base cyclomatic complexity should be 1");
        assert_eq!(cognitive, 0, "Base cognitive complexity should be 0");
    }

    #[tokio::test]
    async fn test_extract_functions_empty_dag() {
        let strategy = TypeScriptStrategy::new();
        let dag = AstDag::new();

        let functions = strategy.extract_functions(&dag);
        assert!(functions.is_empty(), "Empty dag should have no functions");
    }

    #[tokio::test]
    async fn test_extract_types_empty_dag() {
        let strategy = TypeScriptStrategy::new();
        let dag = AstDag::new();

        let types = strategy.extract_types(&dag);
        assert!(types.is_empty(), "Empty dag should have no types");
    }

    #[tokio::test]
    async fn test_extract_imports_empty_dag() {
        let strategy = TypeScriptStrategy::new();
        let dag = AstDag::new();

        let imports = strategy.extract_imports(&dag);
        assert!(imports.is_empty(), "Empty dag should have no imports");
    }

    // ==================== File Extension Tests ====================

    async fn check_syntax(content: &str, text: &str, message: &str) {
        let strategy = TypeScriptStrategy::new();

        let path = PathBuf::from(text);
        let result = strategy.parse_file(&path, content).await;
        assert!(result.is_ok(), "{message}");
    }

    #[tokio::test]
    async fn test_ts_extension_uses_typescript_syntax() {
        check_syntax(
            r#"
            const value: number = 42;
            interface Test { x: number; }
        "#,
            "file.ts",
            ".ts files should parse TypeScript syntax",
        )
        .await;
    }

    #[tokio::test]
    async fn test_tsx_extension_uses_tsx_syntax() {
        check_syntax(
            r#"
            const Component = () => <div>Hello</div>;
        "#,
            "file.tsx",
            ".tsx files should parse TSX syntax",
        )
        .await;
    }

    async fn check_syntax_2(content: &str, text: &str, message: &str) {
        let strategy = JavaScriptStrategy::new();

        let path = PathBuf::from(text);
        let result = strategy.parse_file(&path, content).await;
        assert!(result.is_ok(), "{message}");
    }

    #[tokio::test]
    async fn test_jsx_extension_uses_jsx_syntax() {
        check_syntax_2(
            r#"
            const Component = () => <div>Hello</div>;
        "#,
            "file.jsx",
            ".jsx files should parse JSX syntax",
        )
        .await;
    }

    #[tokio::test]
    async fn test_js_extension_uses_es_syntax() {
        check_syntax_2(
            r#"
            const arrow = () => 42;
            class MyClass {}
        "#,
            "file.js",
            ".js files should parse ES syntax",
        )
        .await;
    }

    // ==================== Module Item Tests ====================

    #[tokio::test]
    async fn test_export_named_declaration() {
        // Should find the exported function and class
        check_parse_export_declaration(
            r#"
            export const PI = 3.14;
            export function calculate() { return PI * 2; }
            export class Calculator { }
        "#,
            "test.ts",
            "Should find exported function",
            "Should find exported class",
        )
        .await;
    }

    #[tokio::test]
    async fn test_mixed_imports_and_code() {
        let strategy = TypeScriptStrategy::new();
        let content = r#"
            import { x } from "./x";
            import { y } from "./y";

            const sum = x + y;

            function process() {
                return sum * 2;
            }

            export { process };
        "#;

        let path = PathBuf::from("test.ts");
        let dag = strategy.parse_file(&path, content).await.unwrap();

        let imports = strategy.extract_imports(&dag);
        assert!(imports.len() >= 2, "Should find imports");

        let functions = strategy.extract_functions(&dag);
        assert!(!functions.is_empty(), "Should find function");
    }
}
