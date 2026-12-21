// Comprehensive markdown formatting methods for DeepContextAnalyzer

use super::{
    AnalysisResults, AnnotatedFileTree, DeepContextAnalyzer, PrioritizedRecommendation,
    QualityScorecard,
};

impl DeepContextAnalyzer {
    pub(super) fn append_project_overview(
        &self,
        output: &mut String,
        overview: &Option<crate::models::project_meta::ProjectOverview>,
    ) -> anyhow::Result<()> {
        if let Some(ref overview) = overview {
            output.push_str("## Project Overview\n\n");
            if !overview.compressed_description.is_empty() {
                output.push_str(&overview.compressed_description);
                output.push_str("\n\n");
            }
            if !overview.key_features.is_empty() {
                output.push_str("**Key Features:**\n");
                for feature in &overview.key_features {
                    output.push_str(&format!("- {feature}\n"));
                }
                output.push('\n');
            }
            if let Some(ref arch) = overview.architecture_summary {
                output.push_str("**Architecture:**\n");
                output.push_str(arch);
                output.push_str("\n\n");
            }
        }
        Ok(())
    }

    pub(super) fn append_build_info(
        &self,
        output: &mut String,
        build_info: &Option<crate::models::project_meta::BuildInfo>,
    ) -> anyhow::Result<()> {
        if let Some(ref build_info) = build_info {
            output.push_str("## Build System\n\n");
            output.push_str(&format!(
                "**Detected Toolchain:** {}\n",
                build_info.toolchain
            ));
            if !build_info.targets.is_empty() {
                output.push_str(&format!(
                    "**Primary Targets:** {}\n",
                    build_info.targets.join(", ")
                ));
            }
            if !build_info.dependencies.is_empty() {
                output.push_str(&format!(
                    "**Key Dependencies:** {}\n",
                    build_info.dependencies.join(", ")
                ));
            }
            if let Some(ref cmd) = build_info.primary_command {
                output.push_str(&format!("**Build Command:** `{cmd}`\n"));
            }
            output.push('\n');
        }
        Ok(())
    }

    pub(super) fn append_quality_scorecard(
        &self,
        output: &mut String,
        scorecard: &QualityScorecard,
    ) -> anyhow::Result<()> {
        output.push_str("## Quality Scorecard\n\n");
        output.push_str(&format!(
            "- Overall Health: {}\n",
            QualityScorecard::render(scorecard.overall_health, "%")
        ));
        output.push_str(&format!(
            "- Maintainability Index: {}\n",
            QualityScorecard::render(scorecard.maintainability_index, "%")
        ));
        output.push_str(&format!(
            "- Refactoring Time: {}\n",
            QualityScorecard::render(scorecard.technical_debt_hours, " hours")
        ));
        output.push_str(&format!(
            "- Complexity Score: {}\n",
            QualityScorecard::render(scorecard.complexity_score, "%")
        ));
        output.push('\n');
        Ok(())
    }

    pub(super) fn append_project_structure(
        &self,
        output: &mut String,
        file_tree: &AnnotatedFileTree,
    ) -> anyhow::Result<()> {
        output.push_str("## Project Structure\n\n");
        output.push_str("```\n");
        output.push_str(&format!(
            "Total Files: {}\nTotal Size: {} bytes\n",
            file_tree.total_files, file_tree.total_size_bytes
        ));
        output.push_str("\n```\n\n");
        Ok(())
    }

    pub(super) fn append_analysis_results(
        &self,
        output: &mut String,
        analyses: &AnalysisResults,
    ) -> anyhow::Result<()> {
        output.push_str("## Analysis Results\n\n");

        if !analyses.ast_contexts.is_empty() {
            output.push_str(&format!(
                "### AST Analysis\n- Files analyzed: {}\n\n",
                analyses.ast_contexts.len()
            ));
        }

        if let Some(ref complexity) = analyses.complexity_report {
            output.push_str(&format!("### Complexity Analysis\n- Total files: {}\n- Total functions: {}\n- Median cyclomatic complexity: {:.1}\n\n",
                complexity.summary.total_files, complexity.summary.total_functions, complexity.summary.median_cyclomatic));
        }

        if let Some(ref churn) = analyses.churn_analysis {
            output.push_str(&format!(
                "### Code Churn\n- Files analyzed: {}\n- Total commits: {}\n\n",
                churn.files.len(),
                churn.summary.total_commits
            ));
        }
        Ok(())
    }

    pub(super) fn append_recommendations(
        &self,
        output: &mut String,
        recommendations: &[PrioritizedRecommendation],
    ) -> anyhow::Result<()> {
        if !recommendations.is_empty() {
            output.push_str("## Recommendations\n\n");
            for (i, rec) in recommendations.iter().enumerate() {
                output.push_str(&format!(
                    "{}. **{}** (Priority: {:?})\n   {}\n   Effort: {:?}\n\n",
                    i + 1,
                    rec.title,
                    rec.priority,
                    rec.description,
                    rec.estimated_effort
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::churn::{ChurnSummary, CodeChurnAnalysis, FileChurnMetrics};
    use crate::models::project_meta::{BuildInfo, ProjectOverview};
    use crate::services::complexity::{ComplexityReport, ComplexitySummary};
    use crate::services::deep_context::{
        AnnotatedNode, DeepContextConfig, EnhancedFileContext, Impact, NodeAnnotations, NodeType,
        Priority,
    };
    use std::path::PathBuf;

    #[test]
    fn test_markdown_formatters_empty_and_populated() {
        let analyzer = DeepContextAnalyzer::new(DeepContextConfig::default());
        let mut out = String::new();

        // Empty/None branches
        analyzer
            .append_project_overview(&mut out, &None)
            .expect("ok");
        analyzer
            .append_project_overview(
                &mut out,
                &Some(ProjectOverview {
                    compressed_description: String::new(),
                    key_features: vec![],
                    architecture_summary: None,
                    api_summary: None,
                }),
            )
            .expect("ok");
        analyzer.append_build_info(&mut out, &None).expect("ok");
        analyzer
            .append_build_info(
                &mut out,
                &Some(BuildInfo {
                    toolchain: "rust".into(),
                    targets: vec![],
                    dependencies: vec![],
                    primary_command: None,
                }),
            )
            .expect("ok");
        analyzer
            .append_analysis_results(&mut out, &AnalysisResults::default())
            .expect("ok");
        analyzer.append_recommendations(&mut out, &[]).expect("ok");
    }

    #[test]
    fn test_markdown_formatters_populated() {
        let analyzer = DeepContextAnalyzer::new(DeepContextConfig::default());
        let mut out = String::new();

        // Populated branches
        let overview = ProjectOverview {
            compressed_description: "A toolkit".into(),
            key_features: vec!["Fast".into(), "Safe".into()],
            architecture_summary: Some("Layered".into()),
            api_summary: None,
        };
        analyzer
            .append_project_overview(&mut out, &Some(overview))
            .expect("ok");

        let build = BuildInfo {
            toolchain: "cargo".into(),
            targets: vec!["pmat".into()],
            dependencies: vec!["tokio".into()],
            primary_command: Some("cargo build".into()),
        };
        analyzer
            .append_build_info(&mut out, &Some(build))
            .expect("ok");

        let scorecard = QualityScorecard {
            overall_health: Some(92.5),
            complexity_score: Some(88.0),
            maintainability_index: Some(91.0),
            modularity_score: Some(85.0),
            test_coverage: Some(90.0),
            technical_debt_hours: Some(4.5),
        };
        analyzer
            .append_quality_scorecard(&mut out, &scorecard)
            .expect("ok");

        let tree = AnnotatedFileTree {
            root: AnnotatedNode {
                name: "root".into(),
                path: PathBuf::from("."),
                node_type: NodeType::Directory,
                children: vec![],
                annotations: NodeAnnotations::default(),
            },
            total_files: 10,
            total_size_bytes: 2048,
        };
        analyzer
            .append_project_structure(&mut out, &tree)
            .expect("ok");

        let analyses = AnalysisResults {
            ast_contexts: vec![EnhancedFileContext {
                base: crate::services::context::FileContext {
                    path: "src/lib.rs".into(),
                    language: "rust".into(),
                    items: vec![],
                    complexity_metrics: None,
                },
                complexity_metrics: None,
                churn_metrics: None,
                defects: crate::services::deep_context::DefectAnnotations {
                    dead_code: None,
                    technical_debt: vec![],
                    complexity_violations: vec![],
                    tdg_score: None,
                },
                symbol_id: "sym1".into(),
            }],
            complexity_report: Some(ComplexityReport {
                summary: ComplexitySummary {
                    total_files: 1,
                    total_functions: 3,
                    median_cyclomatic: 2.0,
                    median_cognitive: 1.0,
                    max_cyclomatic: 4,
                    max_cognitive: 3,
                    p90_cyclomatic: 4,
                    p90_cognitive: 3,
                    technical_debt_hours: 0.0,
                },
                violations: vec![],
                hotspots: vec![],
                files: vec![],
            }),
            churn_analysis: Some(CodeChurnAnalysis {
                generated_at: chrono::Utc::now(),
                period_days: 30,
                repository_root: PathBuf::from("."),
                files: vec![FileChurnMetrics {
                    path: PathBuf::from("src/lib.rs"),
                    relative_path: "src/lib.rs".into(),
                    commit_count: 2,
                    unique_authors: vec!["a".into()],
                    additions: 10,
                    deletions: 2,
                    churn_score: 0.2,
                    last_modified: chrono::Utc::now(),
                    first_seen: chrono::Utc::now(),
                }],
                summary: ChurnSummary {
                    total_commits: 2,
                    total_files_changed: 1,
                    hotspot_files: vec![],
                    stable_files: vec![],
                    author_contributions: std::collections::BTreeMap::new(),
                    mean_churn_score: 0.2,
                    variance_churn_score: 0.0,
                    stddev_churn_score: 0.0,
                },
            }),
            ..AnalysisResults::default()
        };
        analyzer
            .append_analysis_results(&mut out, &analyses)
            .expect("ok");

        let recs = vec![PrioritizedRecommendation {
            title: "Simplify parser".into(),
            description: "Split into smaller helpers".into(),
            priority: Priority::High,
            estimated_effort: std::time::Duration::from_secs(3600),
            impact: Impact::High,
            prerequisites: vec![],
        }];
        analyzer
            .append_recommendations(&mut out, &recs)
            .expect("ok");

        assert!(out.contains("## Project Overview"));
        assert!(out.contains("## Build System"));
        assert!(out.contains("## Quality Scorecard"));
        assert!(out.contains("## Project Structure"));
        assert!(out.contains("## Analysis Results"));
        assert!(out.contains("## Recommendations"));
    }
}
