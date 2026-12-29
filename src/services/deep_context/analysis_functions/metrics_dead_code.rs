// --- Dead code analysis ---

#[allow(clippy::cast_possible_truncation)]
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn analyze_dead_code(
    path: &std::path::Path,
) -> anyhow::Result<crate::models::dead_code::DeadCodeRankingResult> {
    use crate::models::dead_code::{
        DeadCodeAnalysisConfig, DeadCodeRankingResult, DeadCodeSummary,
    };
    use crate::services::file_discovery::ProjectFileDiscovery;

    // Phase 1: Discover files for analysis without async AST parsing
    let discovery_service = ProjectFileDiscovery::new(path.to_path_buf());
    let all_files = discovery_service.discover_files()?;

    // Filter for source code files, excluding test files
    let files: Vec<_> = all_files
        .into_iter()
        .filter(|file| {
            if let Some(ext) = file.extension().and_then(|e| e.to_str()) {
                matches!(ext, "rs" | "ts" | "js" | "py")
                    && !crate::services::deep_context::is_test_file(file)
            } else {
                false
            }
        })
        .collect();

    // Phase 2: Perform lightweight static analysis for dead code detection
    // Use parallel processing for file I/O and analysis
    let mut file_metrics: Vec<crate::models::dead_code::FileDeadCodeMetrics> = files
        .par_iter()
        .filter_map(|file_path| {
            std::fs::read_to_string(file_path)
                .ok()
                .map(|content| analyze_file_for_dead_code(file_path, &content))
        })
        .collect();

    // Aggregate metrics
    let total_dead_functions: usize = file_metrics.par_iter().map(|m| m.dead_functions).sum();
    let total_dead_classes: usize = file_metrics.par_iter().map(|m| m.dead_classes).sum();
    let total_dead_lines: usize = file_metrics.par_iter().map(|m| m.dead_lines).sum();

    // Phase 3: Calculate summary statistics
    let files_with_dead_code = file_metrics
        .par_iter()
        .filter(|f| f.dead_score > 0.0)
        .count();
    let total_lines_estimate: usize = file_metrics.par_iter().map(|f| f.total_lines).sum();
    let dead_percentage = if total_lines_estimate > 0 {
        (total_dead_lines as f32 / total_lines_estimate as f32) * 100.0
    } else {
        0.0
    };

    // Phase 4: Sort files by dead code score
    file_metrics.sort_unstable_by(|a, b| {
        b.dead_score
            .partial_cmp(&a.dead_score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    Ok(DeadCodeRankingResult {
        summary: DeadCodeSummary {
            total_files_analyzed: files.len(),
            files_with_dead_code,
            total_dead_lines,
            dead_percentage,
            dead_functions: total_dead_functions,
            dead_classes: total_dead_classes,
            dead_modules: 0,
            unreachable_blocks: 0,
        },
        ranked_files: file_metrics,
        analysis_timestamp: jiff::Timestamp::now(),
        config: DeadCodeAnalysisConfig {
            include_unreachable: true,
            include_tests: false,
            min_dead_lines: 5,
        },
    })
}

#[allow(clippy::cast_possible_truncation)]
fn analyze_file_for_dead_code(
    file_path: &std::path::Path,
    content: &str,
) -> crate::models::dead_code::FileDeadCodeMetrics {
    use crate::models::dead_code::{ConfidenceLevel, FileDeadCodeMetrics};

    let lines: Vec<&str> = content.lines().collect();
    let total_lines = lines.len();
    let file_ext = file_path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("");

    let dead_items = match file_ext {
        "rs" => dead_definitions(&lines, &RUST),
        "ts" | "js" => dead_definitions(&lines, &TYPESCRIPT),
        "py" => dead_python_items(&lines),
        _ => Vec::new(),
    };
    let count = |kind| dead_items.iter().filter(|item| item.item_type == kind).count();
    let dead_functions = count(DeadCodeType::Function);
    let dead_classes = count(DeadCodeType::Class);

    let dead_lines = dead_items.len() * 5; // Conservative estimate
    let dead_percentage = if total_lines > 0 {
        (dead_lines as f32 / total_lines as f32) * 100.0
    } else {
        0.0
    };

    let confidence = if dead_items.is_empty() {
        ConfidenceLevel::High // High confidence in no dead code
    } else if dead_percentage > 20.0 {
        ConfidenceLevel::Medium
    } else {
        ConfidenceLevel::Low
    };

    let mut metrics = FileDeadCodeMetrics {
        path: file_path.to_string_lossy().to_string(),
        dead_lines,
        total_lines,
        dead_percentage,
        dead_functions,
        dead_classes,
        dead_modules: 0,
        unreachable_blocks: 0,
        dead_score: 0.0,
        confidence,
        items: dead_items,
    };

    metrics.calculate_score();
    metrics
}

/// What a language writes before a function and before a type, how a report names one that no
/// other file can use, and the word that makes it public.
struct Definitions {
    function: (&'static str, &'static str),
    class: (&'static str, &'static str),
    public: &'static str,
}

const RUST: Definitions = Definitions {
    function: ("fn ", "Private function"),
    class: ("struct ", "Private struct"),
    public: "pub ",
};

const TYPESCRIPT: Definitions = Definitions {
    function: ("function ", "Non-exported function"),
    class: ("class ", "Non-exported class"),
    public: "export",
};

fn dead_definitions(lines: &[&str], words: &Definitions) -> Vec<DeadCodeItem> {
    let private = |line: &str, start: &str| line.starts_with(start) && !line.contains(words.public);
    let (function, what) = words.function;
    let functions = dead_items(lines, DeadCodeType::Function, what, |line| {
        uncalled_function(lines, line, function).filter(|_| private(line, function))
    });
    let (class, what) = words.class;
    let classes = dead_items(lines, DeadCodeType::Class, what, |line| {
        unused_type(lines, line, class).filter(|_| private(line, class))
    });
    functions.chain(classes).collect()
}

fn dead_python_items(lines: &[&str]) -> Vec<DeadCodeItem> {
    let functions = dead_items(lines, DeadCodeType::Function, "Private function", |line| {
        uncalled_function(lines, line, "def ").filter(|_| line.starts_with("def _"))
    });
    let classes = dead_items(lines, DeadCodeType::Class, "Private class", |line| {
        extract_python_class_name_if_unused(lines, line).filter(|_| line.starts_with("class _"))
    });
    functions.chain(classes).collect()
}

/// An item for each line on which `dead_name` finds a dead definition.
#[allow(clippy::cast_possible_truncation)]
fn dead_items<'a>(
    lines: &'a [&'a str],
    item_type: DeadCodeType,
    what: &'a str,
    dead_name: impl Fn(&str) -> Option<String> + 'a,
) -> impl Iterator<Item = DeadCodeItem> + 'a {
    let lacks = match item_type {
        DeadCodeType::Function => "callers",
        _ => "usage",
    };
    lines.iter().enumerate().filter_map(move |(at, line)| {
        Some(DeadCodeItem {
            item_type,
            name: dead_name(line.trim())?,
            line: (at + 1) as u32,
            reason: format!("{what} with no apparent {lacks}"),
        })
    })
}

