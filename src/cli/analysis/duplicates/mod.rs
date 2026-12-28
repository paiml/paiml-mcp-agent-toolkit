//! `pmat analyze duplicates`: which functions of a project say the same twice.
//!
//! [`duplicate_functions`](crate::services::duplicate_functions) decides. This
//! module picks the files, counts the lines and hands the report to [`output`].

mod output;

use crate::cli::{DuplicateOutputFormat, DuplicateType};
use crate::services::duplicate_functions::{find, Group, Kind, Options, Report, Scope};
use crate::services::file_discovery::ProjectFileDiscovery;
use anyhow::Result;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Languages that pmat knows and that have no parser here. Their files count as
/// "not measured" instead of being left out in silence.
const WITHOUT_PARSER: &[&str] = &["java", "kt", "kts", "cs", "rb", "php", "swift", "scala"];
const WITH_PARSER: &[&str] = &[
    "rs", "py", "pyi", "ts", "mts", "cts", "tsx", "js", "jsx", "mjs", "cjs", "c", "h", "cpp", "cc",
    "cxx", "hpp", "hh", "hxx", "lua", "go",
];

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

/// How the functions of a block are related.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CloneType {
    /// The same text without comments and layout.
    Exact,
    /// The same up to its own name, the names of variables, and values.
    Renamed,
    /// Similar at `--threshold`. A hint, not a duplicate.
    NearMiss,
}

impl CloneType {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::Renamed => "renamed",
            Self::NearMiss => "near-miss",
        }
    }
}

/// Functions that belong together.
#[derive(Debug, Clone, Serialize)]
pub struct DuplicateBlock {
    /// Names the content: it survives a move and other names of variables.
    pub hash: String,
    pub locations: Vec<DuplicateLocation>,
    /// Of the longest function.
    pub lines: usize,
    pub tokens: usize,
    /// 1.0 for a duplicate, otherwise the lowest similarity to the first one.
    pub similarity: f64,
    pub clone_type: CloneType,
    /// Whether this is test code. It is compared with test code only.
    pub in_tests: bool,
}

/// Where one function stands.
#[derive(Debug, Clone, Serialize)]
pub struct DuplicateLocation {
    pub file: String,
    pub name: String,
    pub start_line: usize,
    pub end_line: usize,
    /// Its first line.
    pub content_preview: String,
}

/// What the run saw.
#[derive(Debug, Default)]
pub struct DuplicateReport {
    pub duplicate_lines: usize,
    pub total_lines: usize,
    pub duplication_percentage: f64,
    /// Exact and renamed copies. Only these count.
    pub duplicate_blocks: Vec<DuplicateBlock>,
    /// Similar functions, as a hint.
    pub similar_blocks: Vec<DuplicateBlock>,
    pub file_statistics: BTreeMap<String, FileStats>,
    /// Files without a complete verdict, by the reason.
    pub not_measured: BTreeMap<&'static str, Vec<String>>,
}

/// The lines of one file.
#[derive(Debug, Default, Serialize)]
pub struct FileStats {
    pub duplicate_lines: usize,
    pub total_lines: usize,
    pub duplication_percentage: f64,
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
    let sources = sources(config);
    let found = scope(&config.detection_type).map(|scope| {
        let options = Options {
            scope,
            threshold: config.threshold,
            min_lines: config.min_lines,
            max_tokens: config.max_tokens,
        };
        find(&sources, &options)
    });
    let found = found.unwrap_or_default();
    let mut report = DuplicateReport::default();
    for (file, why) in &found.not_measured {
        let files = report.not_measured.entry(why).or_default();
        files.push(file.clone());
    }
    for (file, source) in &sources {
        if WITH_PARSER.contains(&ending(Path::new(file))) {
            let total_lines = source.lines().count();
            let stats = FileStats {
                total_lines,
                ..Default::default()
            };
            report.total_lines += total_lines;
            report.file_statistics.insert(file.clone(), stats);
        }
    }
    let texts: BTreeMap<&str, &str> = sources.iter().map(|(f, s)| (&**f, &**s)).collect();
    for group in &found.groups {
        let block = block(&found, group, &texts);
        let is_hint = group.kind == Kind::Similar;
        [&mut report.duplicate_blocks, &mut report.similar_blocks][usize::from(is_hint)]
            .push(block);
    }
    count_lines(&mut report);
    report
}

/// The source files of the project that the filters let through.
fn sources(config: &DuplicateAnalysisConfig) -> Vec<(String, String)> {
    let discovery = ProjectFileDiscovery::new(config.project_path.clone());
    let files = discovery.discover_files().unwrap_or_default();
    let wanted = files.into_iter().filter(|path| {
        let ending = ending(path);
        let is_source = WITH_PARSER.contains(&ending) || WITHOUT_PARSER.contains(&ending);
        is_source && is_selected(path, config.include.as_deref(), config.exclude.as_deref())
    });
    wanted
        .filter_map(|path| {
            // An old C file may hold Latin-1 in a comment. That is no reason to leave it out.
            let source = std::fs::read(&path).ok()?;
            let source = String::from_utf8_lossy(&source).into_owned();
            Some((path.to_string_lossy().into_owned(), source))
        })
        .collect()
}

fn ending(path: &Path) -> &str {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
}

fn is_selected(path: &Path, include: Option<&str>, exclude: Option<&str>) -> bool {
    let path = path.to_string_lossy();
    !exclude.is_some_and(|pattern| matches(&path, pattern))
        && include.is_none_or(|pattern| matches(&path, pattern))
}

/// A pattern with `*`, `?`, `[` or `{` is a glob over the whole path, where `*`
/// also crosses a `/`. Any other pattern is a part of the path.
fn matches(path: &str, pattern: &str) -> bool {
    let glob = pattern
        .contains(['*', '?', '[', '{'])
        .then(|| globset::Glob::new(pattern).ok())
        .flatten();
    glob.map_or_else(
        || path.contains(pattern),
        |glob| glob.compile_matcher().is_match(path),
    )
}

fn block(found: &Report, group: &Group, texts: &BTreeMap<&str, &str>) -> DuplicateBlock {
    let functions: Vec<_> = group.members.iter().map(|&i| &found.functions[i]).collect();
    let locations = functions.iter().map(|f| {
        let line = texts.get(&*f.file).and_then(|s| s.lines().nth(f.line - 1));
        DuplicateLocation {
            file: f.file.clone(),
            name: f.name.clone(),
            start_line: f.line,
            end_line: f.end_line,
            content_preview: line.unwrap_or_default().trim().to_string(),
        }
    });
    DuplicateBlock {
        hash: format!("{:016x}", group.fingerprint),
        locations: locations.collect(),
        lines: functions.iter().map(|f| f.lines()).max().unwrap_or(0),
        tokens: functions.iter().map(|f| f.tokens).max().unwrap_or(0),
        similarity: group.similarity,
        in_tests: functions.iter().all(|f| f.test),
        clone_type: match group.kind {
            Kind::Exact => CloneType::Exact,
            Kind::Renamed => CloneType::Renamed,
            Kind::Similar => CloneType::NearMiss,
        },
    }
}

/// A line counts once, however many blocks hold it, and similar functions do not count.
fn count_lines(report: &mut DuplicateReport) {
    let mut lines: BTreeMap<&str, BTreeSet<usize>> = BTreeMap::new();
    for place in report.duplicate_blocks.iter().flat_map(|b| &b.locations) {
        let of_file = lines.entry(&place.file).or_default();
        of_file.extend(place.start_line..=place.end_line);
    }
    for (file, lines) in lines {
        if let Some(stats) = report.file_statistics.get_mut(file) {
            stats.duplicate_lines = lines.len();
            stats.duplication_percentage = share(lines.len(), stats.total_lines);
            report.duplicate_lines += lines.len();
        }
    }
    report.duplication_percentage = share(report.duplicate_lines, report.total_lines);
}

fn share(part: usize, whole: usize) -> f64 {
    if whole == 0 {
        0.0
    } else {
        100.0 * part as f64 / whole as f64
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests;
