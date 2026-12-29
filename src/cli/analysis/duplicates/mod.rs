//! `pmat analyze duplicates`: which functions of a project say the same twice.
//!
//! [`duplicate_functions`](crate::services::duplicate_functions) decides. This
//! module picks the files, counts the lines and hands the report to [`output`].

pub(crate) mod baseline;
mod output;

use crate::cli::{DuplicateOutputFormat, DuplicateType};
use crate::services::duplicate_functions::project::{self, Paths};
pub use crate::services::duplicate_functions::project::{
    CloneType, DuplicateBlock, DuplicateLocation, DuplicateReport, FileStats,
};
use crate::services::duplicate_functions::{Options, Scope};
use anyhow::Result;
use std::path::PathBuf;

/// The options of the command.
#[derive(Debug, Clone)]
pub struct DuplicateAnalysisConfig {
    pub project_path: PathBuf,
    pub detection_type: DuplicateType,
    pub threshold: f64,
    pub min_lines: usize,
    pub max_tokens: Option<usize>,
    pub format: DuplicateOutputFormat,
    pub perf: bool,
    pub include: Option<String>,
    pub exclude: Option<String>,
    pub output: Option<PathBuf>,
    pub top_files: usize,
}

/// Runs `pmat analyze duplicates`.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn handle_analyze_duplicates(config: DuplicateAnalysisConfig) -> Result<()> {
    use crate::cli::colors as c;
    crate::cli::ensure_analysis_path_exists(&config.project_path)?;
    warn_about_options(&config);
    crate::status_eprintln!("{}", c::dim("Comparing functions..."));
    let started = std::time::Instant::now();
    let report = measure(&config);
    let project = &config.project_path;
    crate::cli::ensure_source_files_were_analyzed(
        "duplication",
        project,
        report.file_statistics.len(),
    )?;
    if config.perf {
        eprintln!("\n{}", c::subheader("Performance Metrics"));
        eprintln!("  Analysis time: {} ms", started.elapsed().as_millis());
        eprintln!("  Files processed: {}", report.file_statistics.len());
        eprintln!("  Duplicates found: {}", report.duplicate_blocks.len());
    }
    let content = output::render(&report, &config.format, config.top_files)?;
    crate::status_eprintln!("{}", c::pass("Analysis Complete"));
    match &config.output {
        Some(path) => {
            tokio::fs::write(path, &content).await?;
            crate::status_eprintln!("Report written to: {}", path.display());
        }
        None => println!("{content}"),
    }
    Ok(())
}

/// Says which option does nothing in this run.
fn warn_about_options(config: &DuplicateAnalysisConfig) {
    const DEFAULT_THRESHOLD: f64 = 0.85;
    let kind = &config.detection_type;
    if *kind == DuplicateType::Semantic {
        eprintln!(
            "warning: --detection-type semantic is not implemented, so nothing was compared and 0% \
             is not a measurement. Use all, exact, renamed, fuzzy or gapped."
        );
    } else if scope(kind) != Some(Scope::Similar)
        && (config.threshold - DEFAULT_THRESHOLD).abs() > 1e-6
    {
        eprintln!(
            "warning: --threshold {} was ignored: --detection-type {kind} lists copies only. The \
             threshold is for similar functions, which gapped, fuzzy and all list.",
            config.threshold
        );
    }
}

fn scope(kind: &DuplicateType) -> Option<Scope> {
    match kind {
        DuplicateType::Exact => Some(Scope::Exact),
        DuplicateType::Renamed => Some(Scope::Renamed),
        DuplicateType::Gapped | DuplicateType::Fuzzy | DuplicateType::All => Some(Scope::Similar),
        DuplicateType::Semantic => None,
    }
}

fn measure(config: &DuplicateAnalysisConfig) -> DuplicateReport {
    let options = scope(&config.detection_type).map(|scope| Options {
        scope,
        threshold: config.threshold,
        min_lines: config.min_lines,
        max_tokens: config.max_tokens,
        ..Options::default()
    });
    let paths = Paths {
        include: config.include.as_deref(),
        exclude: config.exclude.as_deref(),
    };
    project::measure(&config.project_path, &paths, options.as_ref())
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests;
