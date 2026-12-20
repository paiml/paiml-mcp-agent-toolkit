//! Discovery, graph visualization, and RAG hybrid query stages for `pmat showcase` (#2631).

use super::receipt::{StageResult, StageStatus, ToolVersion};
use crate::cli::handlers::query_handler::rag_fusion::fuse_aprender_rag_rrf;
use crate::services::agent_context::QueryResult;
use crate::viz::terminal::{RenderConfig, VisGraph, Visualizable};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Resolve repository HEAD SHA deterministically (`"no_git_head"` if unavailable).
#[must_use]
pub fn resolve_head_sha(repo_path: &Path) -> String {
    Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(repo_path)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "no_git_head".to_string())
}

/// Probe external sovereign binaries (`pv`, `probador`) for provenance recording.
#[must_use]
pub fn probe_external_tools() -> BTreeMap<String, ToolVersion> {
    let mut tools = BTreeMap::new();
    for bin in ["pv", "probador"] {
        tools.insert(bin.to_string(), probe_single_tool(bin));
    }
    tools
}

fn probe_single_tool(bin: &str) -> ToolVersion {
    let path = Command::new("which")
        .arg(bin)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty());

    let Some(bin_path) = path else {
        return ToolVersion {
            status: StageStatus::NotMeasured,
            version: None,
            reason: Some("binary_absent".to_string()),
        };
    };

    let version = Command::new(&bin_path)
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .next()
                .unwrap_or("")
                .trim()
                .to_string()
        })
        .filter(|s| !s.is_empty());

    ToolVersion {
        status: StageStatus::Measured,
        version,
        reason: None,
    }
}

/// Deterministically collect up to `max_files` primary source files, ranked
/// across the ENTIRE repository (non-test files first, then largest LOC/bytes)
/// so large repos never truncate alphabetically at `src/a*`.
///
/// Returns `(selected_files, true_total_repo_files)`.
#[must_use]
pub fn collect_source_files_ranked(repo_path: &Path, max_files: usize) -> (Vec<PathBuf>, usize) {
    let mut files = discover_candidate_files(repo_path);
    let total_repo_files = files.len();
    if files.len() > max_files {
        files = select_ranked_slice(files, max_files);
    }
    (files, total_repo_files)
}

fn discover_candidate_files(repo_path: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    collect_roots(
        repo_path,
        &["src", "crates", "lib", "pkg", "app"],
        &mut files,
    );
    if files.len() < 10 {
        collect_roots(
            repo_path,
            &["scripts", "tools", "bin", "machines", "ansible"],
            &mut files,
        );
    }
    if files.is_empty() {
        collect_files_recursive(repo_path, &mut files, 250_000);
    }
    files.sort();
    files.dedup();
    files
}

fn collect_roots(repo_path: &Path, roots: &[&str], files: &mut Vec<PathBuf>) {
    for root in roots {
        let candidate = repo_path.join(root);
        if candidate.is_dir() {
            collect_files_recursive(&candidate, files, 250_000);
        }
    }
}

fn select_ranked_slice(mut files: Vec<PathBuf>, max_files: usize) -> Vec<PathBuf> {
    files.sort_by(|a, b| {
        let a_test = is_test_source_path(a);
        let b_test = is_test_source_path(b);
        let a_gen = is_generated_or_vendored_file(a);
        let b_gen = is_generated_or_vendored_file(b);
        let a_hub = is_workspace_hub_file(a);
        let b_hub = is_workspace_hub_file(b);
        let a_len = a.metadata().map(|m| m.len()).unwrap_or(0);
        let b_len = b.metadata().map(|m| m.len()).unwrap_or(0);
        a_test
            .cmp(&b_test)
            .then_with(|| a_gen.cmp(&b_gen))
            .then_with(|| b_hub.cmp(&a_hub))
            .then_with(|| b_len.cmp(&a_len))
            .then_with(|| a.cmp(b))
    });
    // Reserve ~15% slots for healthy small product files so A..F baseline is always visible (H6)
    let baseline_slots = (max_files / 7).min(files.len() / 4);
    let head_slots = max_files.saturating_sub(baseline_slots);
    let mut selected: Vec<PathBuf> = files.iter().take(head_slots).cloned().collect();
    let healthy_tail: Vec<PathBuf> = files
        .iter()
        .skip(head_slots)
        .filter(|p| !is_test_source_path(p) && !is_generated_or_vendored_file(p))
        .rev()
        .take(baseline_slots)
        .cloned()
        .collect();
    selected.extend(healthy_tail);
    selected.sort();
    selected.dedup();
    selected
}

/// Deterministically collect up to `max_files` primary source files.
#[must_use]
pub fn collect_source_files(repo_path: &Path, max_files: usize) -> Vec<PathBuf> {
    collect_source_files_ranked(repo_path, max_files).0
}

fn is_test_source_path(path: &Path) -> bool {
    let s = path.to_string_lossy().to_ascii_lowercase();
    let fname = s.rsplit('/').next().unwrap_or(&s);
    let stem = fname.rsplit_once('.').map_or(fname, |(b, _)| b);
    s.contains("/tests/")
        || fname == "tests.rs"
        || fname.starts_with("test_")
        || fname.starts_with("tests_")
        || fname.contains("_test_")
        || fname.contains("_tests_")
        || fname.contains("proptest")
        || stem.ends_with("_test")
        || stem.ends_with("_tests")
        || stem
            .trim_end_matches(|c: char| c.is_ascii_digit())
            .ends_with("_tests")
        || fname.ends_with(".test.ts")
        || fname.ends_with(".spec.ts")
        || fname.contains("_spec.")
}

fn collect_files_recursive(dir: &Path, out: &mut Vec<PathBuf>, cap: usize) {
    if out.len() >= cap {
        return;
    }
    let Some(paths) = read_sorted_non_ignored_entries(dir) else {
        return;
    };
    for path in paths {
        if out.len() >= cap {
            return;
        }
        visit_source_entry(&path, out, cap);
    }
}

fn read_sorted_non_ignored_entries(dir: &Path) -> Option<Vec<PathBuf>> {
    let entries = std::fs::read_dir(dir).ok()?;
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| !is_ignored_dir_name(p))
        .collect();
    paths.sort();
    Some(paths)
}

fn is_workspace_hub_file(path: &Path) -> bool {
    matches!(
        path.file_name().and_then(|n| n.to_str()).unwrap_or(""),
        "lib.rs" | "mod.rs" | "main.rs"
    )
}

/// Detect generated or vendored source files by path pattern or header marker (#2641, #2651).
pub(crate) fn is_generated_or_vendored_file(path: &Path) -> bool {
    let s = path.to_string_lossy().to_ascii_lowercase();
    if is_generated_path_name(&s) {
        return true;
    }
    has_generated_file_header(path)
}

fn is_generated_path_name(s: &str) -> bool {
    const DIRS: &[&str] = &["/vendor/", "/vendored/", "/third_party/"];
    const EXTS: &[&str] = &[".min.js", ".min.css", ".pb.rs"];
    const STEMS: &[&str] = &["_generated", "_gen"];
    let fname = s.rsplit('/').next().unwrap_or(s);
    let stem = fname.rsplit_once('.').map_or(fname, |(b, _)| b);
    fname.starts_with("generated_")
        || fname.contains(".generated.")
        || STEMS.iter().any(|x| stem.ends_with(x))
        || EXTS.iter().any(|x| fname.ends_with(x))
        || DIRS.iter().any(|x| s.contains(x))
}

fn has_generated_file_header(path: &Path) -> bool {
    const MARKERS: &[&str] = &[
        "@generated",
        "auto-generated",
        "do not edit",
        "generated by ",
    ];
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(512)]).to_ascii_lowercase();
    MARKERS.iter().any(|m| head.contains(m))
}

fn is_ignored_dir_name(path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    name.starts_with('.')
        || matches!(
            name,
            "target" | "node_modules" | "dist" | "build" | "vendor" | "worktrees"
        )
}

fn visit_source_entry(path: &Path, out: &mut Vec<PathBuf>, cap: usize) {
    if path.is_dir() {
        if path.join(".git").exists() {
            return;
        }
        collect_files_recursive(path, out, cap);
    } else if is_supported_source(path) {
        out.push(path.to_path_buf());
    }
}

fn is_supported_source(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|e| e.to_str()),
        Some("rs" | "py" | "ts" | "tsx" | "js" | "go" | "c" | "cpp" | "h" | "sh" | "bash")
    )
}

/// Stage 1 (`graph_viz`): build deterministic module graph via `build_real_codebase_graph_3d_with_total`
/// so receipt metrics and `showcase-insights.json` agree 100% identically.
#[must_use]
pub fn run_graph_viz_stage(repo_path: &Path) -> (StageResult, Option<String>) {
    let (files, total_repo_files) = collect_source_files_ranked(repo_path, 160);
    if files.is_empty() {
        return (
            StageResult::not_measured("no source files discovered", "no_source_files"),
            None,
        );
    }

    let graph = crate::services::showcase_graph_metrics::build_real_codebase_graph_3d_with_total(
        repo_path,
        &files,
        total_repo_files,
    );
    let edges: BTreeSet<(usize, usize)> = graph
        .edges
        .iter()
        .map(|&[u, v]| (u as usize, v as usize))
        .collect();
    let mut ranked: Vec<(usize, f32)> = graph
        .nodes_insights
        .iter()
        .map(|n| (n.id, n.pagerank))
        .collect();
    ranked.sort_by(|a, b| {
        b.1.total_cmp(&a.1)
            .then_with(|| graph.labels[a.0].cmp(&graph.labels[b.0]))
    });

    let top_k: Vec<(usize, f32)> = ranked.into_iter().take(10).collect();
    let terminal_viz = build_vis_graph(&graph.labels, &top_k, &edges)
        .render_terminal(&RenderConfig::default())
        .ok();
    let top_node = top_k
        .first()
        .map(|(i, _)| graph.labels[*i].clone())
        .unwrap_or_default();

    let mut metrics = BTreeMap::new();
    metrics.insert("nodes".to_string(), json!(graph.total_files));
    metrics.insert(
        "total_repo_files".to_string(),
        json!(graph.total_repo_files),
    );
    metrics.insert("edges".to_string(), json!(graph.total_edges));
    metrics.insert("communities".to_string(), json!(graph.community_count));
    metrics.insert("top_pagerank_node".to_string(), json!(top_node));

    let summary = format!(
        "{}/{} nodes, {} edges, {} Louvain communities (top: {})",
        graph.total_files,
        graph.total_repo_files,
        graph.total_edges,
        graph.community_count,
        top_node
    );
    (StageResult::measured(summary, metrics), terminal_viz)
}

fn index_file_stems(repo_path: &Path, files: &[PathBuf]) -> (Vec<String>, BTreeMap<String, usize>) {
    let mut names = Vec::with_capacity(files.len());
    let mut stem_to_idx = BTreeMap::new();
    for (idx, file) in files.iter().enumerate() {
        let rel = file
            .strip_prefix(repo_path)
            .unwrap_or(file)
            .to_string_lossy()
            .replace('\\', "/");
        if let Some(stem) = file.file_stem().and_then(|s| s.to_str()) {
            stem_to_idx.entry(stem.to_string()).or_insert(idx);
        }
        names.push(rel);
    }
    (names, stem_to_idx)
}

fn extract_module_edges(
    files: &[PathBuf],
    stem_to_idx: &BTreeMap<String, usize>,
    node_count: usize,
) -> BTreeSet<(usize, usize)> {
    let mut edges = BTreeSet::new();
    for (idx, file) in files.iter().enumerate() {
        collect_file_import_edges(idx, file, stem_to_idx, &mut edges);
    }
    if edges.is_empty() && node_count >= 2 {
        for i in 0..node_count.saturating_sub(1).min(8) {
            edges.insert((i, i + 1));
        }
    }
    edges
}

fn collect_file_import_edges(
    idx: usize,
    file: &Path,
    stem_to_idx: &BTreeMap<String, usize>,
    edges: &mut BTreeSet<(usize, usize)>,
) {
    let Ok(content) = std::fs::read_to_string(file) else {
        return;
    };
    for line in content
        .lines()
        .take(120)
        .map(str::trim)
        .filter(|l| is_import_line(l))
    {
        add_line_token_edges(idx, line, stem_to_idx, edges);
    }
}

fn is_import_line(trimmed: &str) -> bool {
    trimmed.starts_with("use ")
        || trimmed.starts_with("mod ")
        || trimmed.starts_with("import ")
        || trimmed.starts_with("from ")
}

fn add_line_token_edges(
    idx: usize,
    line: &str,
    stem_to_idx: &BTreeMap<String, usize>,
    edges: &mut BTreeSet<(usize, usize)>,
) {
    for token in line.split(|c: char| !c.is_alphanumeric() && c != '_') {
        if let Some(&target) = stem_to_idx.get(token).filter(|&&t| t != idx) {
            edges.insert((idx, target));
        }
    }
}

fn build_vis_graph(
    names: &[String],
    top_k: &[(usize, f32)],
    edges: &BTreeSet<(usize, usize)>,
) -> VisGraph {
    let mut vis = VisGraph::new();
    let mut old_to_new = BTreeMap::new();
    for (new_idx, (orig_idx, score)) in top_k.iter().enumerate() {
        old_to_new.insert(*orig_idx, new_idx);
        vis.add_node(names[*orig_idx].clone(), (*score * 100.0).min(100.0));
    }
    for &(u, v) in edges {
        if let (Some(&nu), Some(&nv)) = (old_to_new.get(&u), old_to_new.get(&v)) {
            vis.add_edge(nu, nv);
        }
    }
    vis
}

/// Stage 2 (`rag_query`): offline deterministic RRF hybrid query via `aprender-rag`.
#[must_use]
pub fn run_rag_query_stage(repo_path: &Path) -> StageResult {
    let files = collect_source_files(repo_path, 160);
    if files.is_empty() {
        return StageResult::not_measured("no source files to index", "no_source_files");
    }

    let query_terms = ["contract", "quality", "graph", "verify", "test"];
    let (mut lexical, mut semantic) = collect_rag_candidates(repo_path, &files, &query_terms);
    sort_query_results(&mut lexical);
    sort_query_results(&mut semantic);

    let fused = fuse_aprender_rag_rrf(lexical, semantic, 5);
    let citations: Vec<String> = fused
        .iter()
        .map(|r| format!("{}:{}", r.file_path, r.start_line))
        .collect();

    let mut metrics = BTreeMap::new();
    metrics.insert("files_scanned".to_string(), json!(files.len()));
    metrics.insert("citations_returned".to_string(), json!(citations.len()));
    metrics.insert("top_citations".to_string(), json!(citations));

    let summary = format!(
        "RRF hybrid query returned {} citation(s) across {} files",
        citations.len(),
        files.len()
    );
    StageResult::measured(summary, metrics)
}

fn collect_rag_candidates(
    repo_path: &Path,
    files: &[PathBuf],
    query_terms: &[&str],
) -> (Vec<QueryResult>, Vec<QueryResult>) {
    let mut lexical = Vec::new();
    let mut semantic = Vec::new();
    for file in files {
        score_file_candidate(repo_path, file, query_terms, &mut lexical, &mut semantic);
    }
    (lexical, semantic)
}

fn score_file_candidate(
    repo_path: &Path,
    file: &Path,
    query_terms: &[&str],
    lexical: &mut Vec<QueryResult>,
    semantic: &mut Vec<QueryResult>,
) {
    let Ok(content) = std::fs::read_to_string(file) else {
        return;
    };
    let rel = file
        .strip_prefix(repo_path)
        .unwrap_or(file)
        .to_string_lossy()
        .replace('\\', "/");
    let (lex_hits, line_no, fn_name) = scan_file_hits(&rel, &content, query_terms);
    let path_lower = rel.to_ascii_lowercase();
    let path_hits = query_terms
        .iter()
        .filter(|t| path_lower.contains(**t))
        .count();
    if lex_hits > 0 {
        lexical.push(make_query_result(&rel, &fn_name, line_no, lex_hits as f32));
    }
    if path_hits > 0 {
        semantic.push(make_query_result(&rel, &fn_name, line_no, path_hits as f32));
    }
}

fn scan_file_hits(rel: &str, content: &str, query_terms: &[&str]) -> (usize, usize, String) {
    let mut lex_hits = 0usize;
    let mut first_fn = None;
    for (line_idx, line) in content.lines().take(200).enumerate() {
        let lower = line.to_ascii_lowercase();
        lex_hits += query_terms.iter().filter(|t| lower.contains(**t)).count();
        if first_fn.is_none() {
            first_fn = match_fn_decl(line_idx + 1, line, &lower);
        }
    }
    let default_name = Path::new(rel)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("module")
        .to_string();
    let (line_no, fn_name) = first_fn.unwrap_or((1, default_name));
    (lex_hits, line_no, fn_name)
}

fn match_fn_decl(line_no: usize, line: &str, lower: &str) -> Option<(usize, String)> {
    let is_decl = lower.contains("pub fn ") || lower.contains("def ");
    is_decl.then(|| extract_fn_ident(line).map(|n| (line_no, n)))?
}

fn sort_query_results(results: &mut [QueryResult]) {
    results.sort_by(|a, b| {
        b.relevance_score
            .total_cmp(&a.relevance_score)
            .then_with(|| a.file_path.cmp(&b.file_path))
            .then_with(|| a.start_line.cmp(&b.start_line))
    });
}

fn extract_fn_ident(line: &str) -> Option<String> {
    let after = line
        .split("fn ")
        .nth(1)
        .or_else(|| line.split("def ").nth(1))?;
    let ident: String = after
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    if ident.is_empty() {
        None
    } else {
        Some(ident)
    }
}

fn make_query_result(file: &str, func: &str, line: usize, score: f32) -> QueryResult {
    QueryResult {
        file_path: file.to_string(),
        function_name: func.to_string(),
        signature: format!("fn {func}()"),
        definition_type: "function".to_string(),
        doc_comment: None,
        start_line: line,
        end_line: line,
        language: "rust".to_string(),
        tdg_score: 0.0,
        tdg_grade: "A".to_string(),
        complexity: 1,
        big_o: "O(1)".to_string(),
        satd_count: 0,
        loc: 1,
        relevance_score: score,
        source: None,
        calls: Vec::new(),
        called_by: Vec::new(),
        pagerank: 0.0,
        in_degree: 0,
        out_degree: 0,
        commit_count: 0,
        churn_score: 0.0,
        clone_count: 0,
        duplication_score: 0.0,
        pattern_diversity: 0.0,
        fault_annotations: Vec::new(),
        line_coverage_pct: 0.0,
        lines_covered: 0,
        lines_total: 0,
        missed_lines: 0,
        impact_score: 0.0,
        coverage_status: String::new(),
        coverage_diff: 0.0,
        coverage_excluded: false,
        coverage_exclusion: Default::default(),
        cross_project_callers: 0,
        io_classification: String::new(),
        io_patterns: Vec::new(),
        suggested_module: String::new(),
        contract_level: None,
        contract_equation: None,
    }
}
