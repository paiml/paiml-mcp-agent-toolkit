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
    async fn test_analyze_rust_file() {
        let temp_dir = std::env::temp_dir();
        let temp_path = temp_dir.join("test_visitor.rs");

        // Create a Rust file with various items
        std::fs::write(
            &temp_path,
            r#"
/// Public function.
pub fn public_function() {}

async fn async_function() {}

struct MyStruct {
    field1: i32,
    field2: String,
}

enum MyEnum {
    VariantA,
    VariantB(i32),
    VariantC { name: String },
}

trait MyTrait {
    fn do_something(&self);
}

impl MyStruct {
    fn new() -> Self {
        Self { field1: 0, field2: String::new() }
    }
}

impl MyTrait for MyStruct {
    fn do_something(&self) {}
}

mod submodule {}

use std::collections::HashMap;
"#,
        )
        .unwrap();

        let result = analyze_rust_file(&temp_path).await;
        assert!(result.is_ok(), "Failed to analyze Rust file: {:?}", result);

        let context = result.unwrap();
        assert_eq!(context.language, "rust");
        assert!(!context.items.is_empty());

        // Cleanup
        let _ = std::fs::remove_file(&temp_path);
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

        let result = analyze_rust_file(&temp_path).await;
        assert!(result.is_err());

        let _ = std::fs::remove_file(&temp_path);
    }

    #[tokio::test]
    async fn test_analyze_rust_file_not_found() {
        let result = analyze_rust_file(Path::new("/nonexistent/file.rs")).await;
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

        let result = analyze_rust_file(&temp_path).await;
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

        let result = analyze_rust_file(&temp_path).await;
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

        let result = analyze_rust_file(&temp_path).await;
        assert!(result.is_ok());

        let _ = std::fs::remove_file(&temp_path);
    }
}

#[cfg(test)]
mod formatting_coverage_tests {
    use super::*;
    use crate::models::churn::{ChurnSummary, CodeChurnAnalysis};
    use crate::models::dag::DependencyGraph;
    use crate::models::dead_code::{DeadCodeRankingResult, DeadCodeSummary};
    use crate::services::complexity::{ComplexityReport, ComplexitySummary};
    use crate::services::deep_context::{
        AnalysisResults, AnnotatedFileTree, AnnotatedNode, ContextMetadata, DeepContext,
        DefectAnnotations, DefectSummary, EnhancedFileContext, NodeAnnotations, NodeType,
        QualityScorecard,
    };
    use crate::services::satd_detector::{SATDAnalysisResult, SATDSummary};
    use std::path::PathBuf;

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

    #[test]
    fn test_format_deep_context_as_markdown_empty_and_populated() {
        let base_tree = AnnotatedFileTree {
            root: AnnotatedNode {
                name: "root".into(),
                path: PathBuf::from("."),
                node_type: NodeType::Directory,
                children: vec![],
                annotations: NodeAnnotations::default(),
            },
            total_files: 1,
            total_size_bytes: 512,
        };
        let meta = ContextMetadata {
            generated_at: chrono::Utc::now(),
            tool_version: "3.74.0".into(),
            project_root: PathBuf::from("."),
            cache_stats: Default::default(),
            analysis_duration: std::time::Duration::from_millis(10),
        };

        // Empty analyses + test_coverage = None + empty churn hotspots
        let minimal = DeepContext {
            metadata: meta.clone(),
            file_tree: base_tree.clone(),
            analyses: AnalysisResults {
                churn_analysis: Some(CodeChurnAnalysis {
                    generated_at: chrono::Utc::now(),
                    period_days: 7,
                    repository_root: PathBuf::from("."),
                    files: vec![],
                    summary: ChurnSummary {
                        total_commits: 0,
                        total_files_changed: 0,
                        hotspot_files: vec![],
                        stable_files: vec![],
                        author_contributions: std::collections::BTreeMap::new(),
                        mean_churn_score: 0.0,
                        variance_churn_score: 0.0,
                        stddev_churn_score: 0.0,
                    },
                }),
                ..AnalysisResults::default()
            },
            quality_scorecard: QualityScorecard {
                overall_health: None,
                complexity_score: None,
                maintainability_index: None,
                modularity_score: None,
                test_coverage: None,
                technical_debt_hours: None,
            },
            template_provenance: None,
            defect_summary: DefectSummary::default(),
            hotspots: vec![],
            recommendations: vec![],
            qa_verification: None,
            build_info: None,
            project_overview: None,
        };
        let md_min = format_deep_context_as_markdown(&minimal);
        assert!(md_min.contains("# Deep Project Context"));
        assert!(!md_min.contains("**Test Coverage**"));

        let no_churn = DeepContext {
            analyses: AnalysisResults::default(),
            ..minimal
        };
        assert!(!format_deep_context_as_markdown(&no_churn).contains("### Code Churn Analysis"));

        // Fully populated analyses
        let full = DeepContext {
            metadata: meta,
            file_tree: base_tree,
            analyses: AnalysisResults {
                ast_contexts: vec![EnhancedFileContext {
                    base: FileContext {
                        path: "src/lib.rs".into(),
                        language: "rust".into(),
                        items: sample_items(),
                        complexity_metrics: None,
                    },
                    complexity_metrics: None,
                    churn_metrics: None,
                    defects: DefectAnnotations {
                        dead_code: None,
                        technical_debt: vec![],
                        complexity_violations: vec![],
                        tdg_score: None,
                    },
                    symbol_id: "s1".into(),
                }],
                complexity_report: Some(ComplexityReport {
                    summary: ComplexitySummary {
                        total_files: 1,
                        total_functions: 2,
                        median_cyclomatic: 2.0,
                        median_cognitive: 1.0,
                        max_cyclomatic: 4,
                        max_cognitive: 2,
                        p90_cyclomatic: 4,
                        p90_cognitive: 2,
                        technical_debt_hours: 1.5,
                    },
                    violations: vec![],
                    hotspots: vec![],
                    files: vec![],
                }),
                churn_analysis: Some(CodeChurnAnalysis {
                    generated_at: chrono::Utc::now(),
                    period_days: 30,
                    repository_root: PathBuf::from("."),
                    files: vec![],
                    summary: ChurnSummary {
                        total_commits: 5,
                        total_files_changed: 1,
                        hotspot_files: vec![PathBuf::from("src/lib.rs")],
                        stable_files: vec![],
                        author_contributions: std::collections::BTreeMap::new(),
                        mean_churn_score: 0.5,
                        variance_churn_score: 0.0,
                        stddev_churn_score: 0.0,
                    },
                }),
                dependency_graph: Some(DependencyGraph::new()),
                dead_code_results: Some(DeadCodeRankingResult {
                    ranked_files: vec![],
                    summary: DeadCodeSummary {
                        total_files_analyzed: 1,
                        files_with_dead_code: 0,
                        total_dead_lines: 0,
                        dead_percentage: 0.0,
                        dead_functions: 0,
                        dead_classes: 0,
                        dead_modules: 0,
                        unreachable_blocks: 0,
                    },
                    analysis_timestamp: chrono::Utc::now(),
                    config: Default::default(),
                }),
                satd_results: Some(SATDAnalysisResult {
                    items: vec![],
                    summary: SATDSummary {
                        total_items: 0,
                        by_severity: std::collections::HashMap::new(),
                        by_category: std::collections::HashMap::new(),
                        files_with_satd: 0,
                        avg_age_days: 0.0,
                    },
                    total_files_analyzed: 1,
                    files_with_debt: 0,
                    analysis_timestamp: chrono::Utc::now(),
                    census: Default::default(),
                }),
                ..AnalysisResults::default()
            },
            quality_scorecard: QualityScorecard {
                overall_health: Some(95.0),
                complexity_score: Some(90.0),
                maintainability_index: Some(92.0),
                modularity_score: Some(88.0),
                test_coverage: Some(96.5),
                technical_debt_hours: Some(2.0),
            },
            template_provenance: None,
            defect_summary: DefectSummary::default(),
            hotspots: vec![],
            recommendations: vec![],
            qa_verification: None,
            build_info: None,
            project_overview: None,
        };
        let md_full = format_deep_context_as_markdown(&full);
        assert!(md_full.contains("**Test Coverage**: 96.5%"));
        assert!(md_full.contains("### Complexity Metrics"));
        assert!(md_full.contains("### Code Churn Analysis"));
        assert!(md_full.contains("### Dependency Graph Statistics"));
        assert!(md_full.contains("### Dead Code Analysis"));
        assert!(md_full.contains("### Self-Admitted Debt Analysis"));
        assert!(md_full.contains("## AST Analysis"));
    }
}
