//! The copied functions of a whole project: which files, which lines, which share.

use super::{find, Group, Kind, Options, Report};
use crate::services::file_discovery::ProjectFileDiscovery;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Languages that pmat knows and that have no parser here. Their files count as
/// "not measured" instead of being left out in silence.
const WITHOUT_PARSER: &[&str] = &["java", "kt", "kts", "cs", "rb", "php", "swift", "scala"];
const WITH_PARSER: &[&str] = &[
    "rs", "py", "pyi", "ts", "mts", "cts", "tsx", "js", "jsx", "mjs", "cjs", "c", "h", "cpp", "cc",
    "cxx", "hpp", "hh", "hxx", "lua", "go", "lean",
];

/// How the functions of a block are related.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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
#[derive(Debug, Clone, Serialize, Deserialize)]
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
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateLocation {
    pub file: String,
    pub name: String,
    pub start_line: usize,
    pub end_line: usize,
    /// Its first line.
    pub content_preview: String,
}

/// What the run saw.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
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
    pub not_measured: BTreeMap<String, Vec<String>>,
}

/// The lines of one file.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FileStats {
    pub duplicate_lines: usize,
    pub total_lines: usize,
    pub duplication_percentage: f64,
}

/// Which files to read: a glob over the whole path, or a part of it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Paths<'a> {
    pub include: Option<&'a str>,
    pub exclude: Option<&'a str>,
}

impl Paths<'_> {
    fn lets_through(&self, path: &Path) -> bool {
        let path = path.to_string_lossy();
        !self.exclude.is_some_and(|pattern| matches(&path, pattern))
            && self.include.is_none_or(|pattern| matches(&path, pattern))
    }
}

/// The copied functions of the source files below `root` that `paths` lets through.
/// Without `options` nothing is compared, and only the lines are counted.
#[must_use]
pub fn measure(root: &Path, paths: &Paths<'_>, options: Option<&Options>) -> DuplicateReport {
    let discovery = ProjectFileDiscovery::new(root.to_path_buf());
    let mut files = discovery.discover_files().unwrap_or_default();
    files.retain(|path| paths.lets_through(path));
    compare(&read(&files), options)
}

/// The same for sources that are already read: path and text.
#[must_use]
pub fn compare(sources: &[(String, String)], options: Option<&Options>) -> DuplicateReport {
    let found = options.map_or_else(Report::default, |options| find(sources, options));
    let mut report = DuplicateReport::default();
    for (file, why) in &found.not_measured {
        let files = report.not_measured.entry((*why).to_string()).or_default();
        files.push(file.clone());
    }
    for (file, source) in sources {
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

/// The source files among `files`, with their text.
#[must_use]
pub fn read(files: &[PathBuf]) -> Vec<(String, String)> {
    let known = |path: &&PathBuf| {
        let ending = ending(path);
        WITH_PARSER.contains(&ending) || WITHOUT_PARSER.contains(&ending)
    };
    let text = |path: &PathBuf| {
        // An old C file may hold Latin-1 in a comment. That is no reason to leave it out.
        let source = std::fs::read(path).ok()?;
        let source = String::from_utf8_lossy(&source).into_owned();
        Some((path.to_string_lossy().into_owned(), source))
    };
    files.iter().filter(known).filter_map(text).collect()
}

fn ending(path: &Path) -> &str {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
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

/// The part in percent.
pub(crate) fn share(part: usize, whole: usize) -> f64 {
    if whole == 0 {
        0.0
    } else {
        100.0 * part as f64 / whole as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filter_is_a_glob_or_a_part_of_the_path() {
        let path = Path::new("/home/u/project/src/utils/path_validator.rs");
        let only = |pattern| Paths {
            include: Some(pattern),
            exclude: None,
        };
        let without = |pattern| Paths {
            include: None,
            exclude: Some(pattern),
        };
        for pattern in [
            "**/*.rs",
            "*.rs",
            "**",
            "**/utils/*.rs",
            "path_validator",
            ".rs",
        ] {
            assert!(only(pattern).lets_through(path), "{pattern}");
            assert!(!without(pattern).lets_through(path), "{pattern}");
        }
        for pattern in ["**/*.py", "tests", "[broken"] {
            assert!(!only(pattern).lets_through(path), "{pattern}");
            assert!(without(pattern).lets_through(path), "{pattern}");
        }
    }
}
