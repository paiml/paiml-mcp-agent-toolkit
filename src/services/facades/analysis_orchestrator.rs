#![allow(unused)]
#![cfg_attr(coverage_nightly, coverage(off))]
//! Analysis Orchestrator
//!
//! Coordinates multiple analysis operations and provides unified results.

use super::{ComplexityFacade, DeadCodeFacade, SatdFacade};
use crate::services::service_registry::ServiceRegistry;
use anyhow::Result;
use serde::Serialize;
use std::path::Path;
use std::sync::Arc;

/// Comprehensive analysis request
#[derive(Debug, Clone)]
pub struct ComprehensiveAnalysisRequest {
    pub path: std::path::PathBuf,
    pub include_complexity: bool,
    pub include_dead_code: bool,
    pub include_satd: bool,
    pub include_tests: bool,
    pub language: Option<String>,
    pub parallel: bool,
}

/// Unified analysis results
#[derive(Debug, Serialize)]
pub struct ComprehensiveAnalysisResult {
    pub complexity: Option<super::complexity_facade::ComplexityAnalysisResult>,
    pub dead_code: Option<super::dead_code_facade::DeadCodeAnalysisResult>,
    pub satd: Option<super::satd_facade::SatdAnalysisResult>,
    pub summary: AnalysisSummary,
    pub duration_ms: u64,
}

/// High-level summary of all analyses
#[derive(Debug, Serialize)]
pub struct AnalysisSummary {
    pub total_files: usize,
    pub total_issues: usize,
    pub critical_issues: usize,
    /// `None` when `total_files == 0`: a quality score is issues per file, and
    /// over zero files that ratio has no denominator.
    ///
    /// This used to be a bare `f64` set to `100.0` whenever `total_issues == 0`
    /// — a condition an EMPTY DIRECTORY satisfies — so `analyze comprehensive`
    /// answered a tree it had read nothing from with
    /// "Quality Score: 100.0% / Total Files: 0 / Total Issues: 0" and the
    /// recommendation "Code quality looks good! Continue following best
    /// practices." The type now makes the fabricated number unrepresentable;
    /// renderers print "not measured" and the reason instead.
    pub quality_score: Option<f64>,
    pub recommendations: Vec<String>,
}

/// What the report prints where the quality score would go when there was no
/// denominator to divide by.
pub const QUALITY_SCORE_UNMEASURED: &str = "not measured (no file was analysed)";

/// Why a report has no quality score.
pub(crate) fn why_no_quality_score(summary: &AnalysisSummary) -> &'static str {
    match summary.total_files {
        0 => QUALITY_SCORE_UNMEASURED,
        _ => "not measured (an analysis failed, see the recommendations)",
    }
}

/// The quality score over `total_issues` issues found across `total_files`
/// analysed files, or `None` when nothing was analysed.
///
/// Split out of `build_result` so the zero-denominator rule has a name, a
/// doctest and a unit test of its own rather than living inside a 70-line
/// function.
///
/// ```
/// use pmat::services::facades::analysis_orchestrator::quality_score;
/// assert_eq!(quality_score(0, 0), None, "an empty tree has no score");
/// assert_eq!(quality_score(10, 0), Some(100.0));
/// assert_eq!(quality_score(10, 5), Some(95.0));
/// ```
#[must_use]
pub fn quality_score(total_files: usize, total_issues: usize) -> Option<f64> {
    if total_files == 0 {
        return None;
    }
    if total_issues == 0 {
        return Some(100.0);
    }
    let issue_density = total_issues as f64 / total_files as f64;
    Some((100.0 - (issue_density * 10.0)).max(0.0))
}

/// Enum to handle different analysis result types
enum AnalysisTaskResult {
    Complexity(super::complexity_facade::ComplexityAnalysisResult),
    DeadCode(super::dead_code_facade::DeadCodeAnalysisResult),
    Satd(super::satd_facade::SatdAnalysisResult),
}

/// Orchestrator for coordinating multiple analysis operations
pub struct AnalysisOrchestrator {
    registry: Arc<ServiceRegistry>,
    complexity_facade: ComplexityFacade,
    dead_code_facade: DeadCodeFacade,
    satd_facade: SatdFacade,
}

impl AnalysisOrchestrator {
    /// Create a new analysis orchestrator
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn new(registry: Arc<ServiceRegistry>) -> Self {
        let complexity_facade = ComplexityFacade::new(Arc::clone(&registry));
        let dead_code_facade = DeadCodeFacade::new(Arc::clone(&registry));
        let satd_facade = SatdFacade::new(Arc::clone(&registry));

        Self {
            registry,
            complexity_facade,
            dead_code_facade,
            satd_facade,
        }
    }

    /// Perform comprehensive analysis
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn analyze(
        &self,
        request: ComprehensiveAnalysisRequest,
    ) -> Result<ComprehensiveAnalysisResult> {
        let start_time = std::time::Instant::now();

        if request.parallel {
            self.analyze_parallel(request).await
        } else {
            self.analyze_sequential(request).await
        }
        .map(|mut result| {
            result.duration_ms = start_time.elapsed().as_millis() as u64;
            result
        })
    }

    /// Perform analysis operations in parallel
    async fn analyze_parallel(
        &self,
        request: ComprehensiveAnalysisRequest,
    ) -> Result<ComprehensiveAnalysisResult> {
        use tokio::task::JoinHandle;
        let mut tasks: Vec<(&str, JoinHandle<Result<AnalysisTaskResult>>)> = Vec::new();

        // Spawn complexity analysis task
        if request.include_complexity {
            let facade = self.complexity_facade.clone();
            let req = super::complexity_facade::ComplexityAnalysisRequest {
                path: request.path.clone(),
                language: request.language.clone(),
                include_tests: request.include_tests,
                max_complexity_threshold: Some(20),
                output_format: super::complexity_facade::ComplexityOutputFormat::Detailed,
            };

            let task = tokio::spawn(async move {
                let result = facade.analyze_project(req).await;
                result.map(AnalysisTaskResult::Complexity)
            });
            tasks.push(("Complexity", task));
        }

        // Spawn dead code analysis task
        if request.include_dead_code {
            let facade = self.dead_code_facade.clone();
            let req = super::dead_code_facade::DeadCodeAnalysisRequest {
                path: request.path.clone(),
                include_tests: request.include_tests,
                include_unreachable: true,
                min_dead_lines: 1,
            };

            let task = tokio::spawn(async move {
                let result = facade.analyze_project(req).await;
                result.map(AnalysisTaskResult::DeadCode)
            });
            tasks.push(("Dead code", task));
        }

        // Spawn SATD analysis task
        if request.include_satd {
            let facade = self.satd_facade.clone();
            let req = super::satd_facade::SatdAnalysisRequest {
                path: request.path.clone(),
                strict_mode: false,
                include_tests: request.include_tests,
                extended: false,
            };

            let task = tokio::spawn(async move {
                let result = facade.analyze_project(req).await;
                result.map(AnalysisTaskResult::Satd)
            });
            tasks.push(("SATD", task));
        }

        // Collect results
        let mut complexity_result = None;
        let mut dead_code_result = None;
        let mut satd_result = None;

        let mut failed = Vec::new();
        for (name, task) in tasks {
            // A task that panicked is a failed analysis, too.
            match task.await.unwrap_or_else(|panicked| Err(panicked.into())) {
                Ok(AnalysisTaskResult::Complexity(r)) => complexity_result = Some(r),
                Ok(AnalysisTaskResult::DeadCode(r)) => dead_code_result = Some(r),
                Ok(AnalysisTaskResult::Satd(r)) => satd_result = Some(r),
                Err(e) => failed.push(format!("{name} analysis failed: {e}")),
            }
        }

        self.build_result(complexity_result, dead_code_result, satd_result, &failed)
    }

    /// Perform analysis operations sequentially
    async fn analyze_sequential(
        &self,
        request: ComprehensiveAnalysisRequest,
    ) -> Result<ComprehensiveAnalysisResult> {
        let mut complexity_result = None;
        let mut dead_code_result = None;
        let mut satd_result = None;
        let mut failed = Vec::new();

        // Complexity analysis
        if request.include_complexity {
            let req = super::complexity_facade::ComplexityAnalysisRequest {
                path: request.path.clone(),
                language: request.language.clone(),
                include_tests: request.include_tests,
                max_complexity_threshold: Some(20),
                output_format: super::complexity_facade::ComplexityOutputFormat::Detailed,
            };

            match self.complexity_facade.analyze_project(req).await {
                Ok(result) => complexity_result = Some(result),
                Err(e) => failed.push(format!("Complexity analysis failed: {e}")),
            }
        }

        // Dead code analysis
        if request.include_dead_code {
            let req = super::dead_code_facade::DeadCodeAnalysisRequest {
                path: request.path.clone(),
                include_tests: request.include_tests,
                include_unreachable: true,
                min_dead_lines: 1,
            };

            match self.dead_code_facade.analyze_project(req).await {
                Ok(result) => dead_code_result = Some(result),
                Err(e) => failed.push(format!("Dead code analysis failed: {e}")),
            }
        }

        // SATD analysis
        if request.include_satd {
            let req = super::satd_facade::SatdAnalysisRequest {
                path: request.path.clone(),
                strict_mode: false,
                include_tests: request.include_tests,
                extended: false,
            };

            match self.satd_facade.analyze_project(req).await {
                Ok(result) => satd_result = Some(result),
                Err(e) => failed.push(format!("SATD analysis failed: {e}")),
            }
        }

        self.build_result(complexity_result, dead_code_result, satd_result, &failed)
    }

    /// Build comprehensive result from individual analysis results
    fn build_result(
        &self,
        complexity: Option<super::complexity_facade::ComplexityAnalysisResult>,
        dead_code: Option<super::dead_code_facade::DeadCodeAnalysisResult>,
        satd: Option<super::satd_facade::SatdAnalysisResult>,
        failed: &[String],
    ) -> Result<ComprehensiveAnalysisResult> {
        // Calculate summary statistics
        let total_files = [
            complexity.as_ref().map_or(0, |r| r.total_files),
            dead_code.as_ref().map_or(0, |r| r.total_files),
            satd.as_ref().map_or(0, |r| r.total_files),
        ]
        .iter()
        .max()
        .copied()
        .unwrap_or(0);

        let total_issues = complexity.as_ref().map_or(0, |r| r.violations.len())
            + dead_code.as_ref().map_or(0, |r| r.dead_items.len())
            + satd.as_ref().map_or(0, |r| r.violations.len());

        let critical_issues = complexity.as_ref().map_or(0, |r| {
            r.violations.iter().filter(|v| v.complexity > 25).count()
        }) + satd.as_ref().map_or(0, |r| r.violations.len()); // All SATD considered critical

        // Calculate quality score (0-100), or `None` over zero files. The old
        // `total_files.max(1)` here was the tell: it invented a denominator so
        // the arithmetic would not divide by zero, which is exactly the case
        // that has no answer.
        // A score without the issues of a failed analysis is too good (GH-2722).
        let quality_score = match failed {
            [] => quality_score(total_files, total_issues),
            _ => None,
        };

        // Generate recommendations
        let mut recommendations: Vec<String> = failed
            .iter()
            .map(|failure| format!("{failure}. There is no quality score without it."))
            .collect();

        if let Some(complexity_result) = &complexity {
            if (complexity_result.violations.iter()).any(|v| v.complexity > 25) {
                recommendations.push("Consider refactoring high-complexity functions".to_string());
            }
        }

        if let Some(dead_code_result) = &dead_code {
            if !dead_code_result.dead_items.is_empty() {
                recommendations
                    .push("Remove identified dead code to improve maintainability".to_string());
            }
        }

        if let Some(satd_result) = &satd {
            if !satd_result.violations.is_empty() {
                recommendations
                    .push("Address technical debt items (TODO/FIXME comments)".to_string());
            }
        }

        if recommendations.is_empty() {
            // "Code quality looks good!" is a verdict on code that was read.
            // Over zero files the congratulation was the loudest part of the
            // empty-directory report; say what happened instead.
            recommendations.push(if total_files == 0 {
                "No file was analysed, so nothing here is a verdict on this tree.".to_string()
            } else {
                "Code quality looks good! Continue following best practices.".to_string()
            });
        }

        Ok(ComprehensiveAnalysisResult {
            complexity,
            dead_code,
            satd,
            summary: AnalysisSummary {
                total_files,
                total_issues,
                critical_issues,
                quality_score,
                recommendations,
            },
            duration_ms: 0, // Will be set by caller
        })
    }

    /// Quick analysis with sensible defaults
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub async fn quick_analysis<P: AsRef<Path>>(
        &self,
        path: P,
    ) -> Result<ComprehensiveAnalysisResult> {
        let request = ComprehensiveAnalysisRequest {
            path: path.as_ref().to_path_buf(),
            include_complexity: true,
            include_dead_code: true,
            include_satd: true,
            include_tests: false,
            language: None, // Auto-detect
            parallel: true,
        };

        self.analyze(request).await
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::service_registry::ServiceRegistry;

    #[tokio::test]
    async fn test_orchestrator_creation() {
        let registry = Arc::new(ServiceRegistry::new());
        let orchestrator = AnalysisOrchestrator::new(registry);

        // Test that orchestrator can be created
        let request = ComprehensiveAnalysisRequest {
            path: std::path::PathBuf::from("."),
            include_complexity: false,
            include_dead_code: false,
            include_satd: false,
            include_tests: false,
            language: None,
            parallel: false,
        };

        // Should complete without analysis since all flags are false
        let result = orchestrator.analyze(request).await;
        assert!(result.is_ok());
    }

    /// GH-2722: a failed analysis was a line on stderr, and the score came from the rest.
    #[test]
    fn a_failed_analysis_is_in_the_report_and_there_is_no_score() {
        let orchestrator = AnalysisOrchestrator::new(Arc::new(ServiceRegistry::new()));
        let complexity = || super::super::complexity_facade::ComplexityAnalysisResult {
            total_files: 3,
            violations: vec![],
            average_complexity: 1.0,
            max_complexity: 1,
            summary: String::new(),
        };
        let report = |failed: &[String]| {
            let report = orchestrator.build_result(Some(complexity()), None, None, failed);
            report.expect("a report").summary
        };
        assert_eq!(report(&[]).quality_score, Some(100.0));

        let failed = report(&["SATD analysis failed: no access".to_string()]);
        assert_eq!(failed.quality_score, None);
        assert_eq!(
            failed.recommendations,
            ["SATD analysis failed: no access. There is no quality score without it."]
        );
        assert!(why_no_quality_score(&failed).contains("an analysis failed"));
    }
}
