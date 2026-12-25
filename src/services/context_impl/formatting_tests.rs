#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod visitor_tests {
    use super::*;

    fn use_paths(code: &str) -> Vec<String> {
        let syntax = syn::parse_str::<syn::File>(code).expect("parse");
        let mut visitor = RustVisitor::new(code.to_string());
        visitor.visit_file(&syntax);
        visitor
            .items
            .iter()
            .filter_map(|item| match item {
                AstItem::Use { path, .. } => Some(path.clone()),
                _ => None,
            })
            .collect()
    }

    /// Regression test for #653: the visitor recorded only the first segment of a
    /// use tree ("crate", "std", "super"), which erased every intra-crate import
    /// target and made DAG import edges impossible to resolve.
    #[test]
    fn test_use_statement_records_full_path() {
        assert_eq!(
            use_paths("use crate::services::dag_builder::DagBuilder;"),
            vec!["crate::services::dag_builder::DagBuilder".to_string()]
        );
        assert_eq!(
            use_paths("use std::io;"),
            vec!["std::io".to_string()],
            "path must be the whole path, not just its first segment"
        );
        assert_eq!(use_paths("use io;"), vec!["io".to_string()]);
        assert_eq!(
            use_paths("use std::io as stdio;"),
            vec!["std::io".to_string()]
        );
        assert_eq!(
            use_paths("use std::prelude::*;"),
            vec!["std::prelude::*".to_string()]
        );
    }

    /// A braced group keeps the shared module prefix — the key DAG import
    /// resolution matches on.
    #[test]
    fn test_use_group_keeps_module_prefix() {
        assert_eq!(
            use_paths("use helper::{helper_one, helper_two};"),
            vec!["helper".to_string()]
        );
    }

    #[tokio::test]
    async fn test_analyze_rust_file_with_cache() {
        let temp_dir = std::env::temp_dir();
        let temp_path = temp_dir.join("test_visitor_cache.rs");

        std::fs::write(&temp_path, "pub fn test_fn() {}").unwrap();

        // Test without cache (None)
        let result = analyze_rust_file_with_cache(&temp_path, None).await;
        assert!(result.is_ok());

        let _ = std::fs::remove_file(&temp_path);
    }

    #[tokio::test]
    async fn test_analyze_rust_file_parse_error() {
        let temp_dir = std::env::temp_dir();
        let temp_path = temp_dir.join("test_parse_error.rs");

        // Invalid Rust syntax
        std::fs::write(&temp_path, "fn missing_body").unwrap();

        let result = analyze_rust_file_with_cache(&temp_path, None).await;
        assert!(result.is_err());

        let _ = std::fs::remove_file(&temp_path);
    }

    #[tokio::test]
    async fn test_analyze_rust_file_not_found() {
        let result = analyze_rust_file_with_cache(Path::new("/nonexistent/file.rs"), None).await;
        assert!(result.is_err());
    }

    #[test]
    fn test_rust_visitor_visibility() {
        // Create a RustVisitor and test visibility parsing
        let source = r#"
/// Public fn.
pub fn public_fn() {}
pub(crate) fn crate_fn() {}
fn private_fn() {}
"#
        .to_string();

        let visitor = RustVisitor::new(source.clone());

        // Test get_visibility
        let pub_vis = syn::Visibility::Public(syn::Token![pub](proc_macro2::Span::call_site()));
        assert_eq!(visitor.get_visibility(&pub_vis), "pub");

        let inherited = syn::Visibility::Inherited;
        assert_eq!(visitor.get_visibility(&inherited), "private");
    }

    #[test]
    fn test_rust_visitor_get_derives() {
        // get_derives always returns empty for now
        let derives = RustVisitor::get_derives(&[]);
        assert!(derives.is_empty());
    }

    #[tokio::test]
    async fn test_analyze_project_for_dead_code() {
        // Test with current directory
        let result = analyze_project_for_dead_code(Path::new("."), "rust").await;
        // May or may not succeed depending on cwd, but shouldn't panic
        let _ = result;
    }

    #[tokio::test]
    async fn test_rust_visitor_use_tree_variants() {
        let temp_dir = std::env::temp_dir();
        let temp_path = temp_dir.join("test_use_tree.rs");

        std::fs::write(
            &temp_path,
            r#"
use std::collections::HashMap;
use std::*;
use std::{vec, collections};
use std::io::Read as IoRead;
"#,
        )
        .unwrap();

        let result = analyze_rust_file_with_cache(&temp_path, None).await;
        assert!(result.is_ok());

        let _ = std::fs::remove_file(&temp_path);
    }

    #[tokio::test]
    async fn test_rust_visitor_struct_variants() {
        let temp_dir = std::env::temp_dir();
        let temp_path = temp_dir.join("test_struct_variants.rs");

        std::fs::write(
            &temp_path,
            r#"
// Named fields
struct NamedStruct {
    field1: i32,
    field2: String,
}

// Tuple struct
struct TupleStruct(i32, String);

// Unit struct
struct UnitStruct;
"#,
        )
        .unwrap();

        let result = analyze_rust_file_with_cache(&temp_path, None).await;
        assert!(result.is_ok());

        let context = result.unwrap();
        // Should have 3 structs
        let struct_count = context
            .items
            .iter()
            .filter(|item| matches!(item, AstItem::Struct { .. }))
            .count();
        assert_eq!(struct_count, 3);

        let _ = std::fs::remove_file(&temp_path);
    }

    #[tokio::test]
    async fn test_rust_visitor_impl_non_path_type() {
        let temp_dir = std::env::temp_dir();
        let temp_path = temp_dir.join("test_impl_types.rs");

        std::fs::write(
            &temp_path,
            r#"
struct MyStruct;

impl MyStruct {
    fn method(&self) {}
}
"#,
        )
        .unwrap();

        let result = analyze_rust_file_with_cache(&temp_path, None).await;
        assert!(result.is_ok());

        let _ = std::fs::remove_file(&temp_path);
    }
}

#[cfg(test)]
mod formatting_coverage_tests {
    use super::*;

    fn sample_items() -> Vec<AstItem> {
        vec![
            AstItem::Module {
                name: "sub".into(),
                visibility: "pub".into(),
                line: 1,
            },
            AstItem::Struct {
                name: "Plain".into(),
                visibility: "pub".into(),
                fields_count: 1,
                derives: vec![],
                line: 2,
            },
            AstItem::Struct {
                name: "Derived".into(),
                visibility: "pub".into(),
                fields_count: 2,
                derives: vec!["Debug".into(), "Clone".into()],
                line: 3,
            },
            AstItem::Enum {
                name: "Kind".into(),
                visibility: "pub".into(),
                variants_count: 2,
                line: 4,
            },
            AstItem::Trait {
                name: "Run".into(),
                visibility: "pub".into(),
                line: 5,
            },
            AstItem::Function {
                name: "sync_fn".into(),
                visibility: "pub".into(),
                is_async: false,
                line: 6,
            },
            AstItem::Function {
                name: "async_fn".into(),
                visibility: "pub".into(),
                is_async: true,
                line: 7,
            },
            AstItem::Impl {
                type_name: "Plain".into(),
                trait_name: None,
                line: 8,
            },
            AstItem::Impl {
                type_name: "Plain".into(),
                trait_name: Some("Run".into()),
                line: 9,
            },
            AstItem::Use {
                path: "std::io".into(),
                line: 10,
            },
        ]
    }

    #[test]
    fn test_format_context_as_markdown_full_and_mismatched_arms() {
        let empty = ProjectContext {
            project_type: "rust".into(),
            files: vec![],
            summary: ProjectSummary {
                total_files: 0,
                total_functions: 0,
                total_structs: 0,
                total_enums: 0,
                total_traits: 0,
                total_impls: 0,
                dependencies: vec![],
            },
            graph: None,
        };
        let md_empty = format_context_as_markdown(&empty);
        assert!(md_empty.contains("# Project Context: rust Project"));
        assert!(!md_empty.contains("## Dependencies"));

        let full = ProjectContext {
            project_type: "rust".into(),
            files: vec![
                FileContext {
                    path: "src/empty.rs".into(),
                    language: "rust".into(),
                    items: vec![],
                    complexity_metrics: None,
                },
                FileContext {
                    path: "src/lib.rs".into(),
                    language: "rust".into(),
                    items: sample_items(),
                    complexity_metrics: None,
                },
            ],
            summary: ProjectSummary {
                total_files: 1,
                total_functions: 2,
                total_structs: 2,
                total_enums: 1,
                total_traits: 1,
                total_impls: 2,
                dependencies: vec!["serde".into(), "tokio".into()],
            },
            graph: None,
        };
        let md_full = format_context_as_markdown(&full);
        assert!(md_full.contains("## Dependencies"));
        assert!(md_full.contains("async fn async_fn"));
        assert!(md_full.contains("impl Run for Plain"));
        assert!(md_full.contains("[derives: Debug, Clone]"));

        // Exercise mismatched-variant else arms directly
        let other = AstItem::Use {
            path: "std::fmt".into(),
            line: 1,
        };
        assert!(format_module_item(&other).is_empty());
        assert!(format_struct_item(&other).is_empty());
        assert!(format_enum_item(&other).is_empty());
        assert!(format_trait_item(&other).is_empty());
        assert!(format_function_item(&other).is_empty());
        assert!(format_impl_item(&other).is_empty());
    }
}
