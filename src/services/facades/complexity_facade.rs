#![cfg_attr(coverage_nightly, coverage(off))]
//! Complexity Analysis Facade
//!
//! Provides a simplified interface for complexity analysis operations.

use crate::services::complexity::FileComplexityMetrics;
use crate::services::service_registry::ServiceRegistry;
use anyhow::Result;
use serde::Serialize;
use std::sync::Arc;

/// Request for complexity analysis
#[derive(Debug, Clone)]
pub struct ComplexityAnalysisRequest {
    pub path: std::path::PathBuf,
    pub language: Option<String>,
    pub include_tests: bool,
    pub max_complexity_threshold: Option<u32>,
    pub output_format: ComplexityOutputFormat,
}

/// Output format options for complexity analysis
#[derive(Debug, Clone)]
pub enum ComplexityOutputFormat {
    Json,
    Summary,
    Detailed,
}

/// Result of complexity analysis
#[derive(Debug, Clone, Serialize)]
pub struct ComplexityAnalysisResult {
    pub total_files: usize,
    pub violations: Vec<ComplexityViolation>,
    pub average_complexity: f64,
    pub max_complexity: u32,
    pub summary: String,
}

/// Individual complexity violation
#[derive(Debug, Clone, Serialize)]
pub struct ComplexityViolation {
    pub file_path: String,
    pub function_name: String,
    pub line_number: usize,
    pub complexity: u32,
    pub complexity_type: String,
}

/// Facade for complexity analysis operations
#[derive(Clone)]
pub struct ComplexityFacade {
    registry: Arc<ServiceRegistry>,
}

impl ComplexityFacade {
    /// Create a new complexity facade
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn new(registry: Arc<ServiceRegistry>) -> Self {
        Self { registry }
    }

    /// Perform complexity analysis on a project
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn analyze_project(
        &self,
        request: ComplexityAnalysisRequest,
    ) -> Result<ComplexityAnalysisResult> {
        // Wired to the same analyzer `pmat analyze complexity` uses.
        //
        // This returned a fixed `example_function` at line 42 with complexity
        // 15 for every project — two unrelated crates produced byte-identical
        // "analysis". `analyze comprehensive` reaches this facade through the
        // orchestrator, so that fabricated violation was what users and CI
        // gates actually saw.
        use crate::cli::analysis_utilities::analyze_project_files;
        use crate::services::complexity::{aggregate_results_with_thresholds, Violation};

        const MAX_CYCLOMATIC: u16 = 20;
        const MAX_COGNITIVE: u16 = 15;

        let file_metrics = analyze_project_files(
            &request.path,
            request.language.as_deref(),
            &[],
            MAX_CYCLOMATIC,
            MAX_COGNITIVE,
        )
        .await?;

        let total_files = file_metrics.len();
        let report = aggregate_results_with_thresholds(
            file_metrics,
            Some(MAX_CYCLOMATIC),
            Some(MAX_COGNITIVE),
        );

        let violations: Vec<ComplexityViolation> = report
            .violations
            .iter()
            .map(|v| {
                let (file, function, value, line, kind) = match v {
                    Violation::Error {
                        file,
                        function,
                        value,
                        line,
                        rule,
                        ..
                    }
                    | Violation::Warning {
                        file,
                        function,
                        value,
                        line,
                        rule,
                        ..
                    } => (file, function, *value, *line, rule),
                };
                ComplexityViolation {
                    file_path: file.clone(),
                    function_name: function.clone().unwrap_or_else(|| "<file>".to_string()),
                    line_number: line as usize,
                    complexity: value as u32,
                    complexity_type: kind.clone(),
                }
            })
            .collect();

        let max_complexity = max_cyclomatic(&report.files);
        let average_complexity = mean_cyclomatic(&report.files);

        Ok(ComplexityAnalysisResult {
            total_files,
            summary: format!(
                "Analyzed {} file(s) in {} with {} violation(s)",
                total_files,
                request.path.display(),
                violations.len()
            ),
            violations,
            average_complexity,
            max_complexity,
        })
    }
}

/// Mean cyclomatic complexity over every analysed function, including class
/// methods — the same population `summary.total_functions` counts.
///
/// `average_complexity` used to be assigned `summary.median_cyclomatic`, so a
/// crate of nine trivial functions plus one function of cyclomatic 81 published
/// an "average" of 1.0 where the mean is 9.0. A median published under the name
/// `average` is a mislabelled number, not an approximation of one.
fn mean_cyclomatic(files: &[FileComplexityMetrics]) -> f64 {
    let count = cyclomatics(files).count();
    if count == 0 {
        return 0.0;
    }
    cyclomatics(files).map(f64::from).sum::<f64>() / count as f64
}

/// The highest cyclomatic complexity over the same functions. It used to look only at the functions
/// above the limit, so a project without one had an average of 1.2 and a maximum of 0 (GH-2722).
fn max_cyclomatic(files: &[FileComplexityMetrics]) -> u32 {
    cyclomatics(files).max().unwrap_or(0)
}

/// The cyclomatic complexity of every function and method.
fn cyclomatics(files: &[FileComplexityMetrics]) -> impl Iterator<Item = u32> + '_ {
    files.iter().flat_map(|file| {
        let methods = file.classes.iter().flat_map(|class| &class.methods);
        let functions = file.functions.iter().chain(methods);
        functions.map(|function| u32::from(function.metrics.cyclomatic))
    })
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mean_cyclomatic_is_the_mean_not_the_median() {
        use crate::services::complexity::{
            ComplexityMetrics, FileComplexityMetrics, FunctionComplexity,
        };

        fn metrics(cyclomatic: u16) -> ComplexityMetrics {
            ComplexityMetrics {
                cyclomatic,
                cognitive: 0,
                nesting_max: 0,
                lines: 1,
                halstead: None,
            }
        }

        // The cx2 repro: nine trivial functions plus one of cyclomatic 81.
        // Median 1.0, mean 9.0 — `average_complexity` published the median.
        let mut functions: Vec<FunctionComplexity> = (0..9)
            .map(|i| FunctionComplexity {
                name: format!("triv{i}"),
                line_start: i,
                line_end: i,
                metrics: metrics(1),
            })
            .collect();
        functions.push(FunctionComplexity {
            name: "nasty".to_string(),
            line_start: 10,
            line_end: 90,
            metrics: metrics(81),
        });

        let file = FileComplexityMetrics {
            path: "src/lib.rs".to_string(),
            total_complexity: metrics(90),
            functions,
            classes: vec![],
        };

        assert_eq!(max_cyclomatic(std::slice::from_ref(&file)), 81);
        let simple = FileComplexityMetrics {
            functions: file.functions[..9].to_vec(),
            ..file.clone()
        };
        assert_eq!(max_cyclomatic(&[simple]), 1, "below every limit, but not 0");
        let mean = mean_cyclomatic(std::slice::from_ref(&file));
        assert!(
            (mean - 9.0).abs() < f64::EPSILON,
            "expected the mean 9.0, got {mean}"
        );
    }

    #[test]
    fn test_mean_cyclomatic_counts_class_methods_and_handles_empty() {
        use crate::services::complexity::{
            ClassComplexity, ComplexityMetrics, FileComplexityMetrics, FunctionComplexity,
        };

        let m = |c: u16| ComplexityMetrics {
            cyclomatic: c,
            cognitive: 0,
            nesting_max: 0,
            lines: 1,
            halstead: None,
        };

        assert_eq!(mean_cyclomatic(&[]), 0.0);

        let file = FileComplexityMetrics {
            path: "src/lib.rs".to_string(),
            total_complexity: m(9),
            functions: vec![FunctionComplexity {
                name: "free".to_string(),
                line_start: 1,
                line_end: 2,
                metrics: m(3),
            }],
            classes: vec![ClassComplexity {
                name: "C".to_string(),
                line_start: 3,
                line_end: 9,
                metrics: m(6),
                methods: vec![FunctionComplexity {
                    name: "method".to_string(),
                    line_start: 4,
                    line_end: 5,
                    metrics: m(7),
                }],
            }],
        };

        assert_eq!(mean_cyclomatic(std::slice::from_ref(&file)), 5.0);
    }
}
