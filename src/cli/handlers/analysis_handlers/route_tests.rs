//! Every analyze subcommand reaches its handler through `route_analyze_command`.

use super::*;
use crate::cli::enums::ComplexityOutputFormat;
use crate::cli::enums::DagType;
use crate::cli::enums::DeadCodeOutputFormat;
use crate::cli::enums::DefectPredictionOutputFormat;
use crate::cli::enums::TdgOutputFormat;
use crate::cli::enums::{DuplicateOutputFormat, DuplicateType};
use std::path::PathBuf;

#[tokio::test]
async fn test_handle_dead_code_delegates_to_router() {
    // Create a DeadCode command with minimal valid parameters
    let cmd = AnalyzeCommands::DeadCode {
        path: PathBuf::from("/nonexistent/path/for/test"),
        format: DeadCodeOutputFormat::Summary,
        top_files: None,
        include_unreachable: false,
        min_dead_lines: 10,
        include_tests: false,
        output: None,
        fail_on_violation: false,
        max_percentage: 15.0,
        timeout: 60,
        include: vec![],
        exclude: vec![],
        max_depth: 8,
        no_cache: false,
        write_baseline: false,
    };

    // The handler should delegate to route_analyze_command
    // Since the path doesn't exist, we expect an error
    let result = route_analyze_command(cmd).await;
    // The result may be an error (path doesn't exist) or Ok (empty analysis)
    // What matters is the delegation worked without panicking
    assert!(crate::error_of(result).contains("Path not found: /nonexistent/path/for/test"));
}

#[tokio::test]
async fn test_handle_dead_code_with_json_format() {
    let cmd = AnalyzeCommands::DeadCode {
        path: PathBuf::from("/nonexistent/test/path"),
        format: DeadCodeOutputFormat::Json,
        top_files: Some(5),
        include_unreachable: true,
        min_dead_lines: 5,
        include_tests: true,
        output: None,
        fail_on_violation: true,
        max_percentage: 10.0,
        timeout: 30,
        include: vec!["**/*.rs".to_string()],
        exclude: vec!["target/**".to_string()],
        max_depth: 4,
        no_cache: false,
        write_baseline: false,
    };

    let result = route_analyze_command(cmd).await;
    // Delegation should work regardless of outcome
    assert!(crate::error_of(result).contains("Path not found: /nonexistent/test/path"));
}

#[tokio::test]
async fn test_handle_satd_delegates_to_router() {
    use crate::cli::enums::SatdOutputFormat;

    let cmd = AnalyzeCommands::Satd {
        path: PathBuf::from("/nonexistent/path/for/satd/test"),
        format: SatdOutputFormat::Summary,
        severity: None,
        critical_only: false,
        include_tests: false,
        strict: false,
        evolution: false,
        days: 30,
        metrics: false,
        output: None,
        top_files: 10,
        fail_on_violation: false,
        timeout: 60,
        include: vec![],
        exclude: vec![],
        extended: false,
    };

    let result = route_analyze_command(cmd).await;
    // Delegation should work regardless of outcome
    assert!(crate::error_of(result).contains("Path not found: /nonexistent/path/for/satd/test"));
}

#[tokio::test]
async fn test_handle_satd_with_strict_critical_options() {
    use crate::cli::enums::{SatdOutputFormat, SatdSeverity};

    let cmd = AnalyzeCommands::Satd {
        path: PathBuf::from("/tmp/test-satd"),
        format: SatdOutputFormat::Summary,
        severity: Some(SatdSeverity::High),
        critical_only: true,
        include_tests: true,
        strict: true,
        evolution: true,
        days: 7,
        metrics: true,
        output: None,
        top_files: 5,
        fail_on_violation: true,
        timeout: 120,
        include: vec!["src/**".to_string()],
        exclude: vec!["tests/**".to_string()],
        extended: false,
    };

    let result = route_analyze_command(cmd).await;
    assert!(crate::error_of(result).contains("Path not found: /tmp/test-satd"));
}

#[tokio::test]
async fn test_handle_makefile_delegates_to_router() {
    use crate::cli::enums::MakefileOutputFormat;

    let cmd = AnalyzeCommands::Makefile {
        path: PathBuf::from("/nonexistent/Makefile"),
        rules: vec![],
        format: MakefileOutputFormat::Human,
        fix: false,
        gnu_version: "4.3".to_string(),
        top_files: 10,
    };

    let result = route_analyze_command(cmd).await;
    // Delegation should work regardless of outcome
    assert!(crate::error_of(result).contains("Makefile not found: /nonexistent/Makefile"));
}

#[tokio::test]
async fn test_handle_makefile_with_fix_and_rules() {
    use crate::cli::enums::MakefileOutputFormat;

    let cmd = AnalyzeCommands::Makefile {
        path: PathBuf::from("/tmp/Makefile"),
        rules: vec!["all".to_string(), "clean".to_string(), "test".to_string()],
        format: MakefileOutputFormat::Json,
        fix: true,
        gnu_version: "4.4".to_string(),
        top_files: 5,
    };

    let result = route_analyze_command(cmd).await;
    assert!(crate::error_of(result).contains("Makefile not found: /tmp/Makefile"));
}

#[tokio::test]
async fn test_handle_complexity_basic() {
    let cmd = AnalyzeCommands::Complexity {
        diff_scope: false,
        path: PathBuf::from("/nonexistent/path/for/complexity/test"),
        project_path: None,
        file: None,
        files: vec![],
        toolchain: None,
        format: ComplexityOutputFormat::Summary,
        output: None,
        max_cyclomatic: None,
        max_cognitive: None,
        include: vec![],
        watch: false,
        top_files: 10,
        fail_on_violation: false,
        timeout: 60,
        ml: false,
    };

    let result = route_analyze_command(cmd).await;
    // Delegation should work regardless of outcome
    assert!(
        crate::error_of(result).contains("Path not found: /nonexistent/path/for/complexity/test")
    );
}

#[tokio::test]
async fn test_handle_complexity_with_file_and_thresholds() {
    let cmd = AnalyzeCommands::Complexity {
        diff_scope: false,
        path: PathBuf::from("/tmp/test-complexity"),
        project_path: None,
        file: Some(PathBuf::from("/tmp/test-complexity/main.rs")),
        files: vec![],
        toolchain: Some("rust".to_string()),
        format: ComplexityOutputFormat::Json,
        output: Some(PathBuf::from("/tmp/complexity-output.json")),
        max_cyclomatic: Some(15),
        max_cognitive: Some(10),
        include: vec![],
        watch: false,
        top_files: 5,
        fail_on_violation: true,
        timeout: 120,
        ml: false,
    };

    let result = route_analyze_command(cmd).await;
    assert!(crate::error_of(result).contains("Path not found: /tmp/test-complexity"));
}

#[tokio::test]
async fn test_handle_complexity_with_files_list() {
    let cmd = AnalyzeCommands::Complexity {
        diff_scope: false,
        path: PathBuf::from("/nonexistent"),
        project_path: None,
        file: None,
        files: vec![
            PathBuf::from("/tmp/file1.rs"),
            PathBuf::from("/tmp/file2.rs"),
            PathBuf::from("/tmp/file3.rs"),
        ],
        toolchain: None,
        format: ComplexityOutputFormat::Summary,
        output: None,
        max_cyclomatic: None,
        max_cognitive: None,
        include: vec![],
        watch: false,
        top_files: 0,
        fail_on_violation: false,
        timeout: 30,
        ml: true,
    };

    let result = route_analyze_command(cmd).await;
    assert!(crate::error_of(result).contains("--ml is not implemented"));
}

#[tokio::test]
async fn test_handle_complexity_deprecated_project_path() {
    let cmd = AnalyzeCommands::Complexity {
        diff_scope: false,
        path: PathBuf::from("."),
        project_path: Some(PathBuf::from("/tmp/deprecated-path")),
        file: None,
        files: vec![],
        toolchain: None,
        format: ComplexityOutputFormat::Full,
        output: None,
        max_cyclomatic: Some(20),
        max_cognitive: Some(15),
        include: vec!["**/*.rs".to_string()],
        watch: false,
        top_files: 10,
        fail_on_violation: false,
        timeout: 60,
        ml: false,
    };

    let result = route_analyze_command(cmd).await;
    assert!(crate::error_of(result).contains("Path not found: /tmp/deprecated-path"));
}

#[tokio::test]
async fn test_handle_dag_call_graph() {
    let cmd = AnalyzeCommands::Dag {
        dag_type: DagType::CallGraph,
        path: PathBuf::from("/nonexistent/path/for/dag/test"),
        project_path: None,
        output: None,
        max_depth: None,
        target_nodes: None,
        filter_external: false,
        show_complexity: false,
        include_duplicates: false,
        include_dead_code: false,
        enhanced: false,
    };

    let result = route_analyze_command(cmd).await;
    // Delegation should work regardless of outcome
    assert!(crate::error_of(result).contains("Path not found: /nonexistent/path/for/dag/test"));
}

#[tokio::test]
async fn test_handle_dag_import_graph_with_options() {
    let cmd = AnalyzeCommands::Dag {
        dag_type: DagType::ImportGraph,
        path: PathBuf::from("/tmp/test-dag"),
        project_path: None,
        output: Some(PathBuf::from("/tmp/dag-output.mmd")),
        max_depth: Some(5),
        target_nodes: Some(100),
        filter_external: true,
        show_complexity: true,
        include_duplicates: true,
        include_dead_code: true,
        enhanced: true,
    };

    let result = route_analyze_command(cmd).await;
    assert!(crate::error_of(result).contains("Path not found: /tmp/test-dag"));
}

#[tokio::test]
async fn test_handle_dag_full_dependency() {
    let cmd = AnalyzeCommands::Dag {
        dag_type: DagType::FullDependency,
        path: PathBuf::from("/nonexistent"),
        project_path: None,
        output: None,
        max_depth: Some(3),
        target_nodes: None,
        filter_external: false,
        show_complexity: false,
        include_duplicates: false,
        include_dead_code: false,
        enhanced: false,
    };

    let result = route_analyze_command(cmd).await;
    assert!(crate::error_of(result).contains("Path not found: /nonexistent"));
}

#[tokio::test]
async fn test_handle_graph_metrics_basic() {
    use crate::cli::enums::{GraphMetricType, GraphMetricsOutputFormat};

    let cmd = AnalyzeCommands::GraphMetrics {
        path: PathBuf::from("/nonexistent/path/for/graph/test"),
        project_path: None,
        metrics: vec![GraphMetricType::All],
        pagerank_seeds: vec![],
        damping_factor: 0.85,
        max_iterations: 100,
        convergence_threshold: 0.001,
        export_graphml: false,
        format: GraphMetricsOutputFormat::Summary,
        include: None,
        exclude: None,
        output: None,
        perf: false,
        top_k: 10,
        min_centrality: 0.0,
    };

    let result = route_analyze_command(cmd).await;
    assert!(crate::error_of(result)
        .contains("no source files were found under /nonexistent/path/for/graph/test"));
}

#[tokio::test]
async fn test_handle_graph_metrics_with_pagerank() {
    use crate::cli::enums::{GraphMetricType, GraphMetricsOutputFormat};

    let cmd = AnalyzeCommands::GraphMetrics {
        path: PathBuf::from("/tmp/test-graph"),
        project_path: None,
        metrics: vec![GraphMetricType::PageRank, GraphMetricType::Betweenness],
        pagerank_seeds: vec!["main".to_string(), "process_data".to_string()],
        damping_factor: 0.9,
        max_iterations: 50,
        convergence_threshold: 0.0001,
        export_graphml: true,
        format: GraphMetricsOutputFormat::Json,
        include: Some("**/*.rs".to_string()),
        exclude: Some("**/target/**".to_string()),
        output: Some(PathBuf::from("/tmp/graph-output.json")),
        perf: true,
        top_k: 20,
        min_centrality: 0.1,
    };

    let result = route_analyze_command(cmd).await;
    assert!(crate::error_of(result).contains("no source files were found under"));
}

#[tokio::test]
async fn test_handle_symbol_table_basic() {
    use crate::cli::enums::SymbolTableOutputFormat;

    let cmd = AnalyzeCommands::SymbolTable {
        path: PathBuf::from("/nonexistent/path/for/symbol/test"),
        project_path: None,
        format: SymbolTableOutputFormat::Summary,
        filter: None,
        query: None,
        include: vec![],
        exclude: vec![],
        show_unreferenced: false,
        show_references: false,
        output: None,
        perf: false,
        top_files: 10,
    };

    let result = route_analyze_command(cmd).await;
    assert!(crate::error_of(result).contains("Path not found: /nonexistent/path/for/symbol/test"));
}

#[tokio::test]
async fn test_handle_symbol_table_with_query() {
    use crate::cli::enums::{SymbolTableOutputFormat, SymbolTypeFilter};

    let cmd = AnalyzeCommands::SymbolTable {
        path: PathBuf::from("/tmp/test-symbols"),
        project_path: None,
        format: SymbolTableOutputFormat::Json,
        filter: Some(SymbolTypeFilter::Functions),
        query: Some("handle_".to_string()),
        include: vec!["src/**".to_string()],
        exclude: vec!["tests/**".to_string()],
        show_unreferenced: true,
        show_references: true,
        output: Some(PathBuf::from("/tmp/symbols.json")),
        perf: true,
        top_files: 5,
    };

    let result = route_analyze_command(cmd).await;
    assert!(crate::error_of(result).contains("Path not found: /tmp/test-symbols"));
}

#[tokio::test]
async fn test_handle_duplicates_basic() {
    let cmd = AnalyzeCommands::Duplicates {
        path: PathBuf::from("/nonexistent/path/for/dup/test"),
        project_path: None,
        detection_type: DuplicateType::All,
        threshold: 0.85,
        min_lines: 5,
        max_tokens: None,
        format: DuplicateOutputFormat::Summary,
        perf: false,
        include: None,
        exclude: None,
        output: None,
        top_files: 10,
        write_baseline: false,
    };

    let result = route_analyze_command(cmd).await;
    // Delegation should work regardless of outcome
    assert!(crate::error_of(result).contains("Path not found: /nonexistent/path/for/dup/test"));
}

#[tokio::test]
async fn test_handle_duplicates_exact_with_filters() {
    let cmd = AnalyzeCommands::Duplicates {
        path: PathBuf::from("/tmp/test-dup"),
        project_path: None,
        detection_type: DuplicateType::Exact,
        threshold: 0.9,
        min_lines: 3,
        max_tokens: Some(256),
        format: DuplicateOutputFormat::Json,
        perf: true,
        include: Some("**/*.rs".to_string()),
        exclude: Some("**/target/**".to_string()),
        output: Some(PathBuf::from("/tmp/dup-output.json")),
        top_files: 5,
        write_baseline: false,
    };

    let result = route_analyze_command(cmd).await;
    assert!(crate::error_of(result).contains("Path not found: /tmp/test-dup"));
}

#[tokio::test]
async fn test_handle_duplicates_semantic() {
    let cmd = AnalyzeCommands::Duplicates {
        path: PathBuf::from("/nonexistent"),
        project_path: None,
        detection_type: DuplicateType::Semantic,
        threshold: 0.75,
        min_lines: 10,
        max_tokens: Some(64),
        format: DuplicateOutputFormat::Detailed,
        perf: false,
        include: None,
        exclude: None,
        output: None,
        top_files: 20,
        write_baseline: false,
    };

    let result = route_analyze_command(cmd).await;
    assert!(crate::error_of(result).contains("Path not found: /nonexistent"));
}

#[tokio::test]
async fn test_handle_name_similarity_basic() {
    use crate::cli::enums::{NameSimilarityOutputFormat, SearchScope};

    let cmd = AnalyzeCommands::NameSimilarity {
        path: PathBuf::from("/nonexistent/path/for/name/test"),
        project_path: None,
        query: "handle_request".to_string(),
        top_k: 10,
        phonetic: false,
        scope: SearchScope::All,
        threshold: 0.3,
        format: NameSimilarityOutputFormat::Summary,
        include: None,
        exclude: None,
        output: None,
        perf: false,
        fuzzy: false,
        case_sensitive: false,
    };

    let result = route_analyze_command(cmd).await;
    assert!(crate::error_of(result).contains("No such file or directory"));
}

#[tokio::test]
async fn test_handle_name_similarity_phonetic_fuzzy() {
    use crate::cli::enums::{NameSimilarityOutputFormat, SearchScope};

    let cmd = AnalyzeCommands::NameSimilarity {
        path: PathBuf::from("/tmp/test-similarity"),
        project_path: None,
        query: "processData".to_string(),
        top_k: 20,
        phonetic: true,
        scope: SearchScope::Functions,
        threshold: 0.5,
        format: NameSimilarityOutputFormat::Json,
        include: Some("src/**".to_string()),
        exclude: Some("tests/**".to_string()),
        output: Some(PathBuf::from("/tmp/similarity.json")),
        perf: true,
        fuzzy: true,
        case_sensitive: true,
    };

    let result = route_analyze_command(cmd).await;
    assert!(crate::error_of(result).contains("No such file or directory"));
}

#[tokio::test]
async fn test_handle_name_similarity_types_scope() {
    use crate::cli::enums::{NameSimilarityOutputFormat, SearchScope};

    let cmd = AnalyzeCommands::NameSimilarity {
        path: PathBuf::from("/nonexistent"),
        project_path: None,
        query: "Config".to_string(),
        top_k: 5,
        phonetic: false,
        scope: SearchScope::Types,
        threshold: 0.4,
        format: NameSimilarityOutputFormat::Markdown,
        include: None,
        exclude: None,
        output: None,
        perf: false,
        fuzzy: false,
        case_sensitive: false,
    };

    let result = route_analyze_command(cmd).await;
    assert!(crate::error_of(result).contains("No such file or directory"));
}

#[tokio::test]
async fn test_handle_defect_prediction_basic() {
    let cmd = AnalyzeCommands::DefectPrediction {
        path: PathBuf::from("/nonexistent/path/for/defect/test"),
        project_path: None,
        confidence_threshold: 0.5,
        min_lines: 10,
        include_low_confidence: false,
        format: DefectPredictionOutputFormat::Summary,
        high_risk_only: false,
        include_recommendations: false,
        include: None,
        exclude: None,
        output: None,
        perf: false,
        top_files: 10,
        jit: false,
    };

    let result = route_analyze_command(cmd).await;
    // Delegation should work regardless of outcome
    assert!(crate::error_of(result).contains("Path not found: /nonexistent/path/for/defect/test"));
}

#[tokio::test]
async fn test_handle_defect_prediction_high_risk_with_recommendations() {
    let cmd = AnalyzeCommands::DefectPrediction {
        path: PathBuf::from("/tmp/test-defect"),
        project_path: None,
        confidence_threshold: 0.7,
        min_lines: 5,
        include_low_confidence: false,
        format: DefectPredictionOutputFormat::Json,
        high_risk_only: true,
        include_recommendations: true,
        include: Some("**/*.rs".to_string()),
        exclude: Some("**/target/**".to_string()),
        output: Some(PathBuf::from("/tmp/defect-output.json")),
        perf: true,
        top_files: 5,
        jit: false,
    };

    let result = route_analyze_command(cmd).await;
    assert!(crate::error_of(result).contains("Path not found: /tmp/test-defect"));
}

#[tokio::test]
async fn test_handle_defect_prediction_include_low_confidence() {
    let cmd = AnalyzeCommands::DefectPrediction {
        path: PathBuf::from("/nonexistent"),
        project_path: None,
        confidence_threshold: 0.3,
        min_lines: 20,
        include_low_confidence: true,
        format: DefectPredictionOutputFormat::Detailed,
        high_risk_only: false,
        include_recommendations: true,
        include: None,
        exclude: None,
        output: None,
        perf: false,
        top_files: 20,
        jit: false,
    };

    let result = route_analyze_command(cmd).await;
    assert!(crate::error_of(result).contains("Path not found: /nonexistent"));
}

#[tokio::test]
async fn test_handle_defect_prediction_markdown() {
    let cmd = AnalyzeCommands::DefectPrediction {
        path: PathBuf::from("/tmp/test-defect-md"),
        project_path: None,
        confidence_threshold: 0.5,
        min_lines: 10,
        include_low_confidence: false,
        format: DefectPredictionOutputFormat::Detailed,
        high_risk_only: false,
        include_recommendations: false,
        include: None,
        exclude: Some("tests/**".to_string()),
        output: Some(PathBuf::from("/tmp/defect-report.md")),
        perf: false,
        top_files: 0,
        jit: false,
    };

    let result = route_analyze_command(cmd).await;
    assert!(crate::error_of(result).contains("Path not found: /tmp/test-defect-md"));
}

#[tokio::test]
async fn test_handle_tdg_basic() {
    let cmd = AnalyzeCommands::Tdg {
        path: PathBuf::from("/nonexistent/path/for/tdg/test"),
        threshold: 1.5,
        top_files: 10,
        format: TdgOutputFormat::Table,
        include_components: false,
        output: None,
        critical_only: false,
        verbose: false,
        ml: false,
    };

    let result = route_analyze_command(cmd).await;
    // Delegation should work regardless of outcome
    assert!(crate::error_of(result).contains("Path not found: /nonexistent/path/for/tdg/test"));
}

#[tokio::test]
async fn test_handle_tdg_critical_verbose() {
    let cmd = AnalyzeCommands::Tdg {
        path: PathBuf::from("/tmp/test-tdg"),
        threshold: 2.5,
        top_files: 5,
        format: TdgOutputFormat::Json,
        include_components: true,
        output: Some(PathBuf::from("/tmp/tdg-output.json")),
        critical_only: true,
        verbose: true,
        ml: false,
    };

    let result = route_analyze_command(cmd).await;
    assert!(crate::error_of(result).contains("Path not found: /tmp/test-tdg"));
}

#[tokio::test]
async fn test_handle_tdg_with_ml() {
    let cmd = AnalyzeCommands::Tdg {
        path: PathBuf::from("/nonexistent"),
        threshold: 1.0,
        top_files: 20,
        format: TdgOutputFormat::Markdown,
        include_components: false,
        output: None,
        critical_only: false,
        verbose: false,
        ml: true,
    };

    let result = route_analyze_command(cmd).await;
    assert!(crate::error_of(result).contains("--ml is not implemented"));
}

#[tokio::test]
async fn test_handle_tdg_with_components() {
    let cmd = AnalyzeCommands::Tdg {
        path: PathBuf::from("/tmp/test-tdg-components"),
        threshold: 0.5,
        top_files: 0,
        format: TdgOutputFormat::Table,
        include_components: true,
        output: Some(PathBuf::from("/tmp/tdg-components.txt")),
        critical_only: false,
        verbose: true,
        ml: false,
    };

    let result = route_analyze_command(cmd).await;
    assert!(crate::error_of(result).contains("Path not found: /tmp/test-tdg-components"));
}

#[tokio::test]
async fn test_handle_tdg_high_threshold() {
    let cmd = AnalyzeCommands::Tdg {
        path: PathBuf::from("/nonexistent"),
        threshold: 5.0,
        top_files: 3,
        format: TdgOutputFormat::Markdown,
        include_components: false,
        output: None,
        critical_only: true,
        verbose: false,
        ml: true,
    };

    let result = route_analyze_command(cmd).await;
    assert!(crate::error_of(result).contains("--ml is not implemented"));
}
