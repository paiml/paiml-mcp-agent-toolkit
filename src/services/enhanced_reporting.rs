#![allow(unused)]
//! Enhanced Reporting System - Phase 6 Day 14-15
//!
//! Provides a unified reporting framework that consolidates multiple analysis
//! outputs into comprehensive, multi-format reports with visualizations.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use tracing::info;

// Types: structs, enums, analysis result types, Default impl
include!("enhanced_reporting_types.rs");

// Core impl: new, generate_report, build_metadata, executive summary, health score
include!("enhanced_reporting_generation.rs");

// Section building: build_sections, build_*_section, generate_recommendations
include!("enhanced_reporting_sections.rs");

// Visualization creation + format_report + format_as_* methods
include!("enhanced_reporting_formatting.rs");

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_risk_level_serde_roundtrip() {
        for level in [
            RiskLevel::Low,
            RiskLevel::Medium,
            RiskLevel::High,
            RiskLevel::Critical,
        ] {
            let json = serde_json::to_string(&level).unwrap();
            let back: RiskLevel = serde_json::from_str(&json).unwrap();
            assert_eq!(
                std::mem::discriminant(&level),
                std::mem::discriminant(&back)
            );
        }
    }

    #[test]
    fn test_section_type_serde_roundtrip() {
        for st in [
            SectionType::Complexity,
            SectionType::DeadCode,
            SectionType::Duplication,
            SectionType::TechnicalDebt,
            SectionType::BigOAnalysis,
            SectionType::Security,
            SectionType::Performance,
            SectionType::Dependencies,
            SectionType::TestCoverage,
            SectionType::CodeSmells,
        ] {
            let json = serde_json::to_string(&st).unwrap();
            let _back: SectionType = serde_json::from_str(&json).unwrap();
        }
    }

    #[test]
    fn test_trend_serde_roundtrip() {
        for t in [Trend::Improving, Trend::Stable, Trend::Degrading] {
            let json = serde_json::to_string(&t).unwrap();
            let back: Trend = serde_json::from_str(&json).unwrap();
            assert_eq!(std::mem::discriminant(&t), std::mem::discriminant(&back));
        }
    }

    #[test]
    fn test_severity_serde_roundtrip() {
        for s in [
            Severity::Low,
            Severity::Medium,
            Severity::High,
            Severity::Critical,
        ] {
            let json = serde_json::to_string(&s).unwrap();
            let back: Severity = serde_json::from_str(&json).unwrap();
            assert_eq!(std::mem::discriminant(&s), std::mem::discriminant(&back));
        }
    }

    #[test]
    fn test_effort_level_serde_roundtrip() {
        for e in [
            EffortLevel::Trivial,
            EffortLevel::Easy,
            EffortLevel::Medium,
            EffortLevel::Hard,
            EffortLevel::VeryHard,
        ] {
            let json = serde_json::to_string(&e).unwrap();
            let back: EffortLevel = serde_json::from_str(&json).unwrap();
            assert_eq!(std::mem::discriminant(&e), std::mem::discriminant(&back));
        }
    }

    #[test]
    fn test_priority_serde_roundtrip() {
        for p in [
            Priority::Low,
            Priority::Medium,
            Priority::High,
            Priority::Critical,
        ] {
            let json = serde_json::to_string(&p).unwrap();
            let back: Priority = serde_json::from_str(&json).unwrap();
            assert_eq!(std::mem::discriminant(&p), std::mem::discriminant(&back));
        }
    }

    #[test]
    fn test_visualization_type_serde_roundtrip() {
        for vt in [
            VisualizationType::BarChart,
            VisualizationType::PieChart,
            VisualizationType::LineChart,
            VisualizationType::HeatMap,
            VisualizationType::TreeMap,
            VisualizationType::NetworkGraph,
            VisualizationType::Table,
        ] {
            let json = serde_json::to_string(&vt).unwrap();
            let _back: VisualizationType = serde_json::from_str(&json).unwrap();
        }
    }

    #[test]
    fn test_metric_value_serde() {
        let mv = MetricValue {
            value: 42.5,
            unit: "percent".to_string(),
            trend: Trend::Improving,
            threshold: Some(50.0),
        };
        let json = serde_json::to_string(&mv).unwrap();
        let back: MetricValue = serde_json::from_str(&json).unwrap();
        assert_eq!(back.value, 42.5);
        assert!(matches!(back.trend, Trend::Improving));
        assert_eq!(back.threshold, Some(50.0));
    }

    #[test]
    fn test_finding_serde() {
        let f = Finding {
            severity: Severity::High,
            category: "complexity".to_string(),
            description: "Function too complex".to_string(),
            location: Some(Location {
                file: "src/main.rs".to_string(),
                line: Some(42),
                column: Some(1),
            }),
            impact: "Hard to maintain".to_string(),
            effort: EffortLevel::Medium,
        };
        let json = serde_json::to_string(&f).unwrap();
        let back: Finding = serde_json::from_str(&json).unwrap();
        assert_eq!(back.category, "complexity");
        assert!(back.location.is_some());
    }

    #[test]
    fn test_recommendation_serde() {
        let r = Recommendation {
            priority: Priority::High,
            category: "testing".to_string(),
            title: "Increase coverage".to_string(),
            description: "Add unit tests".to_string(),
            effort: EffortLevel::Medium,
            expected_impact: "Better quality".to_string(),
            related_findings: vec!["finding-1".to_string()],
        };
        let json = serde_json::to_string(&r).unwrap();
        let back: Recommendation = serde_json::from_str(&json).unwrap();
        assert_eq!(back.title, "Increase coverage");
        assert_eq!(back.related_findings.len(), 1);
    }

    #[test]
    fn test_report_format_equality() {
        assert_eq!(ReportFormat::Json, ReportFormat::Json);
        assert_eq!(ReportFormat::Markdown, ReportFormat::Markdown);
        assert_eq!(ReportFormat::Html, ReportFormat::Html);
        assert_ne!(ReportFormat::Json, ReportFormat::Markdown);
    }

    #[test]
    fn test_report_config_construction() {
        let config = ReportConfig {
            project_path: PathBuf::from("/test"),
            output_format: ReportFormat::Json,
            include_visualizations: true,
            include_executive_summary: true,
            include_recommendations: true,
            confidence_threshold: 80,
            output_path: None,
        };
        assert_eq!(config.confidence_threshold, 80);
        assert!(config.include_visualizations);
    }

    #[test]
    fn test_enhanced_reporting_service_default() {
        let service = EnhancedReportingService::default();
        let _ = format!("{:?}", "service created");
        drop(service);
    }

    #[test]
    fn test_executive_summary_serde() {
        let summary = ExecutiveSummary {
            overall_health_score: 85.0,
            critical_issues: 0,
            high_priority_issues: 2,
            key_findings: vec!["Good coverage".to_string()],
            risk_assessment: RiskLevel::Low,
        };
        let json = serde_json::to_string(&summary).unwrap();
        let back: ExecutiveSummary = serde_json::from_str(&json).unwrap();
        assert_eq!(back.overall_health_score, 85.0);
        assert!(matches!(back.risk_assessment, RiskLevel::Low));
    }

    #[test]
    fn test_visualization_serde() {
        let viz = Visualization {
            title: "Test Chart".to_string(),
            viz_type: VisualizationType::BarChart,
            data: serde_json::json!({"values": [1, 2, 3]}),
            config: HashMap::new(),
        };
        let json = serde_json::to_string(&viz).unwrap();
        let back: Visualization = serde_json::from_str(&json).unwrap();
        assert_eq!(back.title, "Test Chart");
    }

    #[test]
    fn test_report_section_serde() {
        let section = ReportSection {
            title: "Complexity".to_string(),
            section_type: SectionType::Complexity,
            content: serde_json::json!({}),
            metrics: HashMap::new(),
            findings: vec![],
        };
        let json = serde_json::to_string(&section).unwrap();
        let back: ReportSection = serde_json::from_str(&json).unwrap();
        assert_eq!(back.title, "Complexity");
        assert!(back.findings.is_empty());
    }

    #[test]
    fn test_analysis_results_minimal() {
        let results = AnalysisResults {
            total_duration: std::time::Duration::from_secs(1),
            analyzed_files: 10,
            total_lines: 1000,
            complexity_analysis: None,
            dead_code_analysis: None,
            duplication_analysis: None,
            tdg_analysis: None,
            big_o_analysis: None,
        };
        assert_eq!(results.analyzed_files, 10);
        assert!(results.complexity_analysis.is_none());
    }

    #[test]
    fn test_complexity_analysis_fields() {
        let ca = ComplexityAnalysis {
            total_cyclomatic: 100,
            total_cognitive: 150,
            functions: 20,
            max_cyclomatic: 15,
            high_complexity_functions: 2,
            distribution: vec![10, 5, 3, 1, 1],
        };
        assert_eq!(ca.functions, 20);
        assert_eq!(ca.distribution.len(), 5);
    }

    #[test]
    fn test_location_serde() {
        let loc = Location {
            file: "src/lib.rs".to_string(),
            line: Some(42),
            column: Some(10),
        };
        let json = serde_json::to_string(&loc).unwrap();
        let back: Location = serde_json::from_str(&json).unwrap();
        assert_eq!(back.file, "src/lib.rs");
        assert_eq!(back.line, Some(42));
    }

    #[test]
    fn test_location_none_fields() {
        let loc = Location {
            file: "test.rs".to_string(),
            line: None,
            column: None,
        };
        let json = serde_json::to_string(&loc).unwrap();
        let back: Location = serde_json::from_str(&json).unwrap();
        assert!(back.line.is_none());
        assert!(back.column.is_none());
    }

    #[tokio::test]
    async fn test_enhanced_reporting_full_pipeline_all_formats() {
        let svc = EnhancedReportingService::new().expect("service");
        let cfg = ReportConfig {
            project_path: PathBuf::from("/tmp/demo-repo"),
            output_format: ReportFormat::Markdown,
            include_visualizations: true,
            include_executive_summary: true,
            include_recommendations: true,
            confidence_threshold: 80,
            output_path: None,
        };

        // 1. Rich analysis results hitting all sections, findings, recommendations, visualizations
        let rich = AnalysisResults {
            total_duration: std::time::Duration::from_secs(2),
            analyzed_files: 12,
            total_lines: 1000,
            complexity_analysis: Some(ComplexityAnalysis {
                total_cyclomatic: 400,
                total_cognitive: 500,
                functions: 10,
                max_cyclomatic: 35,
                high_complexity_functions: 4,
                distribution: vec![2, 2, 2, 2, 2],
            }),
            dead_code_analysis: Some(DeadCodeAnalysis {
                dead_lines: 200,
                dead_functions: 15,
                dead_code_percentage: 20.0,
            }),
            duplication_analysis: Some(DuplicationAnalysis {
                duplicated_lines: 200,
                duplicate_blocks: 25,
                duplication_percentage: 20.0,
            }),
            tdg_analysis: Some(TdgAnalysis {
                average_tdg: 8.0,
                max_tdg: 10.0,
                high_tdg_files: 3,
            }),
            big_o_analysis: Some(BigOAnalysis {
                analyzed_functions: 10,
                high_complexity_count: 2,
                complexity_distribution: HashMap::new(),
            }),
        };
        let mut report = svc
            .generate_report(cfg.clone(), rich)
            .await
            .expect("rich report");
        assert_eq!(report.sections.len(), 5);
        assert_eq!(report.visualizations.len(), 3);
        assert_eq!(report.recommendations.len(), 2);
        assert!(report.executive_summary.overall_health_score >= 30.0);

        // Cover all Priority arms in format_as_markdown + threshold=None arm
        report.recommendations.push(Recommendation {
            priority: Priority::Critical,
            category: "Sec".into(),
            title: "Crit".into(),
            description: "d".into(),
            expected_impact: "i".into(),
            effort: EffortLevel::Hard,
            related_findings: vec![],
        });
        report.recommendations.push(Recommendation {
            priority: Priority::Low,
            category: "Style".into(),
            title: "Low".into(),
            description: "d".into(),
            expected_impact: "i".into(),
            effort: EffortLevel::Trivial,
            related_findings: vec![],
        });
        report.sections[0].metrics.insert(
            "no_thresh".into(),
            MetricValue {
                value: 1.0,
                unit: "u".into(),
                trend: Trend::Stable,
                threshold: None,
            },
        );
        report.sections.push(ReportSection {
            title: "Empty Metrics".into(),
            section_type: SectionType::CodeSmells,
            content: serde_json::json!({}),
            metrics: HashMap::new(),
            findings: vec![],
        });

        for fmt in [
            ReportFormat::Json,
            ReportFormat::Markdown,
            ReportFormat::Html,
            ReportFormat::Pdf,
            ReportFormat::Dashboard,
        ] {
            let rendered = svc.format_report(&report, fmt).await.expect("format");
            assert!(!rendered.is_empty());
        }
    }

    #[tokio::test]
    async fn test_enhanced_reporting_risk_and_empty_branches() {
        let svc = EnhancedReportingService::new().expect("service");
        let cfg = ReportConfig {
            project_path: PathBuf::from("/tmp/demo-repo"),
            output_format: ReportFormat::Markdown,
            include_visualizations: true,
            include_executive_summary: true,
            include_recommendations: true,
            confidence_threshold: 80,
            output_path: None,
        };

        // 2. Empty / zero-denominator / low-complexity / no-viz branches + all RiskLevel thresholds
        let empty = AnalysisResults {
            total_duration: std::time::Duration::from_secs(0),
            analyzed_files: 0,
            total_lines: 0,
            complexity_analysis: Some(ComplexityAnalysis {
                total_cyclomatic: 0,
                total_cognitive: 0,
                functions: 0,
                max_cyclomatic: 5,
                high_complexity_functions: 0,
                distribution: vec![],
            }),
            dead_code_analysis: None,
            duplication_analysis: None,
            tdg_analysis: Some(TdgAnalysis {
                average_tdg: 1.0,
                max_tdg: 1.5,
                high_tdg_files: 0,
            }),
            big_o_analysis: None,
        };
        let cfg_noviz = ReportConfig {
            include_visualizations: false,
            ..cfg
        };
        let r_empty = svc
            .generate_report(cfg_noviz, empty)
            .await
            .expect("empty report");
        assert!(r_empty.visualizations.is_empty());
        assert!((r_empty.executive_summary.overall_health_score - 100.0).abs() < 1e-6);
        assert!(matches!(
            r_empty.executive_summary.risk_assessment,
            RiskLevel::Low
        ));

        // RiskLevel::Medium (60..80), High (40..60), Critical (<40)
        let med = AnalysisResults {
            total_duration: std::time::Duration::from_secs(1),
            analyzed_files: 1,
            total_lines: 100,
            complexity_analysis: Some(ComplexityAnalysis {
                total_cyclomatic: 300,
                total_cognitive: 0,
                functions: 10,
                max_cyclomatic: 10,
                high_complexity_functions: 0,
                distribution: vec![],
            }),
            dead_code_analysis: Some(DeadCodeAnalysis {
                dead_lines: 10,
                dead_functions: 1,
                dead_code_percentage: 10.0,
            }),
            duplication_analysis: None,
            tdg_analysis: None,
            big_o_analysis: None,
        };
        assert!(matches!(svc.assess_overall_risk(&med), RiskLevel::Medium));

        let high_risk = AnalysisResults {
            duplication_analysis: Some(DuplicationAnalysis {
                duplicated_lines: 15,
                duplicate_blocks: 1,
                duplication_percentage: 15.0,
            }),
            tdg_analysis: Some(TdgAnalysis {
                average_tdg: 5.0,
                max_tdg: 5.0,
                high_tdg_files: 1,
            }),
            ..med
        };
        assert!(matches!(
            svc.assess_overall_risk(&high_risk),
            RiskLevel::High
        ));

        let crit_risk = AnalysisResults {
            dead_code_analysis: Some(DeadCodeAnalysis {
                dead_lines: 50,
                dead_functions: 1,
                dead_code_percentage: 50.0,
            }),
            tdg_analysis: Some(TdgAnalysis {
                average_tdg: 9.0,
                max_tdg: 9.0,
                high_tdg_files: 1,
            }),
            ..high_risk
        };
        assert!(matches!(
            svc.assess_overall_risk(&crit_risk),
            RiskLevel::Critical
        ));
        let _ = svc
            .generate_report(
                ReportConfig {
                    project_path: PathBuf::from("/tmp/crit"),
                    output_format: ReportFormat::Markdown,
                    include_visualizations: false,
                    include_executive_summary: true,
                    include_recommendations: true,
                    confidence_threshold: 80,
                    output_path: None,
                },
                crit_risk,
            )
            .await
            .expect("crit report");

        // Format an empty report with no sections/recommendations/findings
        let bare = AnalysisResults {
            total_duration: std::time::Duration::from_secs(0),
            analyzed_files: 0,
            total_lines: 0,
            complexity_analysis: None,
            dead_code_analysis: None,
            duplication_analysis: None,
            tdg_analysis: None,
            big_o_analysis: None,
        };
        let r_bare = svc
            .generate_report(
                ReportConfig {
                    project_path: PathBuf::from("/tmp/bare"),
                    output_format: ReportFormat::Markdown,
                    include_visualizations: true,
                    include_executive_summary: true,
                    include_recommendations: true,
                    confidence_threshold: 80,
                    output_path: None,
                },
                bare,
            )
            .await
            .expect("bare");
        assert!(!svc
            .format_report(&r_bare, ReportFormat::Markdown)
            .await
            .expect("md")
            .is_empty());
    }
}
