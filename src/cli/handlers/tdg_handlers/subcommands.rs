#![cfg_attr(coverage_nightly, coverage(off))]
//! TDG subcommand routing and compare handler
//!
//! Routes TdgCommand variants to their respective handlers.

use super::formatting::format_comparison;
use super::TdgCommandConfig;
use crate::cli::commands::TdgCommand;
use crate::tdg::TdgAnalyzer;
use anyhow::Result;
use std::path::Path;

/// Handle TDG subcommands (cognitive complexity ≤8)
pub(super) async fn handle_tdg_subcommand(
    cmd: TdgCommand,
    analyzer: &TdgAnalyzer,
    config: &TdgCommandConfig,
) -> Result<()> {
    match cmd {
        TdgCommand::Compare { source1, source2 } => {
            handle_compare_command(analyzer, &source1, &source2, config).await
        }
        TdgCommand::History {
            commit,
            since,
            range,
            path,
            format,
        } => {
            super::history::handle_history_command(
                analyzer, commit, since, range, path, format, config,
            )
            .await
        }
        TdgCommand::Baseline { command } => {
            super::baseline::handle_baseline_command(command, analyzer, config).await
        }
        TdgCommand::CheckRegression {
            baseline,
            path,
            format,
            fail_on_regression,
            max_score_drop,
            allow_grade_drop,
        } => {
            super::quality_gates::handle_check_regression(
                analyzer,
                baseline.as_path(),
                path.as_path(),
                format.clone(),
                fail_on_regression,
                max_score_drop,
                allow_grade_drop,
            )
            .await
        }
        TdgCommand::CheckQuality {
            path,
            min_grade,
            format,
            fail_on_violation,
            new_files_only,
            baseline,
        } => {
            super::quality_gates::handle_check_quality(
                analyzer,
                path.as_path(),
                min_grade.as_deref(),
                format.clone(),
                fail_on_violation,
                new_files_only,
                baseline.as_ref(),
            )
            .await
        }
        TdgCommand::Diagnostics { .. }
        | TdgCommand::Storage { .. }
        | TdgCommand::Dashboard { .. }
        | TdgCommand::Config(_) => {
            super::super::tdg_diagnostic_handler::handle_tdg_diagnostics(&cmd, &config.path).await
        }
    }
}

/// Handle TDG compare subcommand (cognitive complexity ≤4)
async fn handle_compare_command(
    analyzer: &TdgAnalyzer,
    source1: &Path,
    source2: &Path,
    config: &TdgCommandConfig,
) -> Result<()> {
    let comparison = analyzer.compare(source1, source2).await?;
    let output_str = format_comparison(comparison, config.format.clone())?;

    if let Some(output_path) = &config.output {
        std::fs::write(output_path, output_str)?;
    } else {
        println!("{output_str}");
    }

    Ok(())
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tdg_subcommands_wave2_tests {
    use super::*;
    use crate::cli::TdgOutputFormat;
    use std::path::PathBuf;

    fn make_cfg(path: PathBuf, output: Option<PathBuf>) -> TdgCommandConfig {
        TdgCommandConfig {
            path,
            command: None,
            format: TdgOutputFormat::Json,
            config: None,
            quiet: true,
            include_components: false,
            min_grade: None,
            output,
            with_git_context: false,
            explain: false,
            threshold: 10,
            baseline: None,
            viz: false,
            viz_theme: "default".to_string(),
        }
    }

    #[tokio::test]
    async fn test_handle_tdg_subcommand_compare_stdout_and_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let f1 = dir.path().join("v1.rs");
        let f2 = dir.path().join("v2.rs");
        let out = dir.path().join("cmp.json");
        std::fs::write(&f1, "pub fn a() -> i32 { 1 }\n").expect("write v1");
        std::fs::write(&f2, "pub fn a(x: i32) -> i32 { x + 1 }\n").expect("write v2");

        let analyzer = TdgAnalyzer::new().expect("analyzer");

        // Compare writing to output file
        let cfg_file = make_cfg(dir.path().to_path_buf(), Some(out.clone()));
        handle_tdg_subcommand(
            TdgCommand::Compare {
                source1: f1.clone(),
                source2: f2.clone(),
            },
            &analyzer,
            &cfg_file,
        )
        .await
        .expect("compare to file succeeds");
        let written = std::fs::read_to_string(&out).expect("read cmp.json");
        assert!(!written.trim().is_empty());

        // Compare printing to stdout
        let cfg_stdout = make_cfg(dir.path().to_path_buf(), None);
        handle_tdg_subcommand(
            TdgCommand::Compare {
                source1: f1,
                source2: f2,
            },
            &analyzer,
            &cfg_stdout,
        )
        .await
        .expect("compare to stdout succeeds");

        // CheckQuality routing
        handle_tdg_subcommand(
            TdgCommand::CheckQuality {
                path: dir.path().to_path_buf(),
                min_grade: Some("C".to_string()),
                format: TdgOutputFormat::Json,
                fail_on_violation: false,
                new_files_only: false,
                baseline: None,
            },
            &analyzer,
            &cfg_stdout,
        )
        .await
        .expect("check quality routing succeeds");
    }
}
