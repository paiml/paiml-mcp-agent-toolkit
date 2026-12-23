#![cfg_attr(coverage_nightly, coverage(off))]
//! TDG explain mode: function-level complexity breakdown
//!
//! Issue #78: Detailed explanation mode with per-function analysis
//! and actionable recommendations.

use super::display::format_explain_output;
use super::formatting::write_tdg_output;
use super::quality_gates::{run_tdg_analysis, validate_minimum_grade, TdgAnalysis};
use super::TdgCommandConfig;
use crate::tdg::explain::ExplainedTDGScore;
use crate::tdg::TdgAnalyzer;
use anyhow::Result;

/// Handle TDG explain mode with function-level complexity breakdown (Issue #78)
pub(super) async fn handle_explain_mode(
    analyzer: &TdgAnalyzer,
    config: &TdgCommandConfig,
) -> Result<()> {
    let analysis = run_tdg_analysis(analyzer, config).await?;
    let mut explained = ExplainedTDGScore::new(analysis.score.clone());
    add_functions(&mut explained, &analysis, config.threshold)?;

    let output_str = format_explain_output(&explained, config)?;
    write_tdg_output(&output_str, config)?;
    validate_minimum_grade(&explained.score, config)
}

/// The Rust files among the scored ones. Without one there is no function to explain: for a
/// Python file the report said "No functions above complexity threshold".
#[cfg(feature = "rust-ast")]
fn scored_rust_files(analysis: &TdgAnalysis) -> Result<Vec<&std::path::Path>> {
    let scored: Vec<&std::path::Path> = match &analysis.project {
        Some(project) => project
            .files
            .iter()
            .filter_map(|file| file.file_path.as_deref())
            .collect(),
        None => vec![&analysis.root],
    };
    let is_rust = |path: &&std::path::Path| path.extension().is_some_and(|e| e == "rs");
    let rust: Vec<_> = scored.iter().copied().filter(is_rust).collect();
    if rust.is_empty() {
        return Err(crate::cli_exit::analysis_error(anyhow::anyhow!(
            "--explain reads the functions of Rust files, and there is none in {}",
            analysis.root.display()
        )));
    }
    if rust.len() < scored.len() {
        eprintln!(
            "Functions were read in {} Rust file(s) only, not in {} other file(s).",
            rust.len(),
            scored.len() - rust.len()
        );
    }
    Ok(rust)
}

/// Add the functions of the Rust files that were scored, and the recommendations for them.
#[cfg(feature = "rust-ast")]
fn add_functions(
    explained: &mut ExplainedTDGScore,
    analysis: &TdgAnalysis,
    threshold: u32,
) -> Result<()> {
    use crate::tdg::function_analyzer::FunctionAnalyzer;
    use crate::tdg::recommendation_engine::generate_recommendations;

    let mut analyzer = FunctionAnalyzer::new()?;
    for path in scored_rust_files(analysis)? {
        for mut function in analyzer.analyze_file(path)? {
            if analysis.project.is_some() {
                let file = path.strip_prefix(&analysis.root).unwrap_or(path);
                function.name = format!("{}::{}", file.display(), function.name);
            }
            explained.add_function(function);
        }
    }
    explained.filter_functions_by_threshold(threshold);
    explained.sort_functions_by_impact();
    for recommendation in generate_recommendations(explained) {
        explained.add_recommendation(recommendation);
    }
    explained.sort_recommendations();
    Ok(())
}

#[cfg(not(feature = "rust-ast"))]
fn add_functions(_: &mut ExplainedTDGScore, _: &TdgAnalysis, _: u32) -> Result<()> {
    Err(crate::cli_exit::analysis_error(anyhow::anyhow!(
        "--explain needs the Rust parser, which this build does not have (feature `rust-ast`)"
    )))
}

#[cfg(all(test, feature = "rust-ast"))]
mod tests {
    use super::super::{handle_tdg_command, TdgOutputFormat};
    use super::*;
    use crate::cli_exit::{code_for, ExitCode};
    use std::path::Path;

    async fn explain(
        path: &Path,
        change: impl FnOnce(&mut TdgCommandConfig),
    ) -> (Result<()>, serde_json::Value) {
        let output = tempfile::NamedTempFile::new().expect("output");
        let mut config = TdgCommandConfig {
            path: path.to_path_buf(),
            command: None,
            format: TdgOutputFormat::Json,
            config: None,
            quiet: false,
            include_components: false,
            min_grade: None,
            output: Some(output.path().to_path_buf()),
            with_git_context: false,
            explain: true,
            threshold: 10,
            baseline: None,
            viz: false,
            viz_theme: "default".to_string(),
        };
        change(&mut config);
        let result = handle_tdg_command(config).await;
        let text = std::fs::read_to_string(output.path()).expect("report");
        (result, serde_json::from_str(&text).unwrap_or_default())
    }

    /// `src/lib.rs` with one function of cyclomatic complexity 61, and a Python file.
    fn project() -> tempfile::TempDir {
        let project = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(project.path().join("src")).expect("src");
        let branches = "    if n > 1 {\n        return 1;\n    }\n".repeat(60);
        let rust = format!("pub fn big(n: i32) -> i32 {{\n{branches}    0\n}}\n");
        std::fs::write(project.path().join("src/lib.rs"), rust).expect("rust");
        std::fs::write(project.path().join("a.py"), "def f():\n    return 1\n").expect("python");
        project
    }

    #[tokio::test]
    async fn a_directory_shows_the_functions_of_its_rust_files() {
        let project = project();
        let (result, report) = explain(project.path(), |_| {}).await;
        result.expect("report");
        assert_eq!(report["functions"].as_array().map(Vec::len), Some(1));
        assert_eq!(report["functions"][0]["name"], "src/lib.rs::big");
        assert_eq!(report["recommendations"].as_array().map(Vec::len), Some(1));

        let (result, report) = explain(&project.path().join("src/lib.rs"), |_| {}).await;
        result.expect("report");
        assert_eq!(report["functions"][0]["name"], "big");
    }

    #[tokio::test]
    async fn functions_that_cannot_be_read_are_an_error() {
        let project = project();
        let (result, _) = explain(&project.path().join("a.py"), |_| {}).await;
        let error = result.expect_err("no Rust");
        assert_eq!(code_for(&error), ExitCode::AnalysisError);
    }

    #[tokio::test]
    async fn min_grade_and_baseline_are_not_ignored() {
        let project = project();
        let lib = project.path().join("src/lib.rs");
        let grade = |config: &mut TdgCommandConfig| config.min_grade = Some("A".to_string());
        let (result, report) = explain(&lib, grade).await;
        result.expect_err("a B+");
        assert_eq!(report["functions"][0]["name"], "big");

        let baseline = |config: &mut TdgCommandConfig| config.baseline = Some("main".to_string());
        let error = explain(&lib, baseline).await.0.expect_err("refused");
        assert_eq!(code_for(&error), ExitCode::MisuseError);
    }
}
