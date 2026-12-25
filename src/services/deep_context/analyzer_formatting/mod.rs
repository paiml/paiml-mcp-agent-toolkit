// DeepContextAnalyzer formatting methods - extracted for file health (CB-040)
// Split into semantic submodules for maintainability
//
// The DeepContextAnalyzer struct is defined in the parent module (deep_context/mod.rs)
// and these submodules add formatting impl blocks to it.

#[cfg(test)]
mod analysis_sections_tests;
mod markdown;
mod sarif;

use super::{
    AnalysisResults, AnnotatedFileTree, DeepContext, DeepContextAnalyzer,
    PrioritizedRecommendation, QualityScorecard,
};

impl DeepContextAnalyzer {
    /// Format as comprehensive markdown output using simple formatting
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn format_as_comprehensive_markdown(
        &self,
        context: &DeepContext,
    ) -> anyhow::Result<String> {
        let mut output = String::with_capacity(1024);
        output.push_str("# Deep Context Analysis Report\n\n");

        self.append_project_overview(&mut output, &context.project_overview)?;
        self.append_build_info(&mut output, &context.build_info)?;
        self.append_quality_scorecard(&mut output, &context.quality_scorecard)?;
        self.append_project_structure(&mut output, &context.file_tree)?;
        self.append_analysis_results(&mut output, &context.analyses)?;
        self.append_recommendations(&mut output, &context.recommendations)?;

        Ok(output)
    }
}
