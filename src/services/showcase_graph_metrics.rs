//! Real per-file structural metrics, dependency graph, and ranked actionable
//! refactoring queue for `pmat showcase --webgpu` and `--export-mp4` (#2632).
//!
//! Replaces synthetic chains/grades with real import edges, `trueno_graph::pagerank`,
//! `trueno_graph::louvain`, per-file LOC/complexity/SATD/fan-in/fan-out, and
//! concrete `pmat` fix recommendations.

use super::showcase_graph_bin::{
    compute_deterministic_3d_layout, pack_churn_complexity, pack_node_meta, EdgeGpu, NodeGpu,
};
use super::showcase_proof_metrics::{
    collect_git_churn, compute_duplicate_ratios, ContractProofIndex,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Actionable per-node insight exported to `showcase-insights.json` and MP4 HUD.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeInsight {
    pub id: usize,
    pub path: String,
    pub short_name: String,
    pub tdg_grade: String,
    pub tdg_score: f32,
    pub tdg_ascii: u8,
    pub is_test: bool,
    #[serde(default)]
    pub is_generated: bool,
    pub loc: u32,
    pub complexity: u32,
    pub satd: u32,
    pub churn: u32,
    pub dup_pct: f32,
    pub fan_in: u32,
    pub fan_out: u32,
    pub pagerank: f32,
    pub community: u16,
    pub risk_score: f32,
    pub pos: [f32; 3],
    pub action_title: String,
    pub action_cmd: String,
    #[serde(default)]
    pub symbols: Vec<String>,
    #[serde(default)]
    pub contract_bound: bool,
    #[serde(default)]
    pub lean_proven: bool,
    #[serde(default)]
    pub contracts: Vec<String>,
}

/// Complete real-data 3D codebase graph + ranked actionable hotspots.
#[derive(Debug, Clone, Serialize)]
pub struct CodebaseGraph3d {
    pub target_name: String,
    pub total_files: usize,
    pub total_repo_files: usize,
    pub total_edges: usize,
    pub edge_count: usize,
    pub community_count: usize,
    pub debt_hotspot_count: usize,
    pub contract_bound_count: usize,
    pub lean_proven_count: usize,
    pub nodes_insights: Vec<NodeInsight>,
    pub top_actions: Vec<usize>,
    pub edges: Vec<[u32; 2]>,
    #[serde(skip)]
    pub nodes_gpu: Vec<NodeGpu>,
    #[serde(skip)]
    pub edges_gpu: Vec<EdgeGpu>,
    #[serde(skip)]
    pub labels: Vec<String>,
}

/// Build the real 3D codebase graph, real metrics, and ranked actionable queue.
#[must_use]
pub fn build_real_codebase_graph_3d(repo_path: &Path, files: &[PathBuf]) -> CodebaseGraph3d {
    build_real_codebase_graph_3d_with_total(repo_path, files, files.len())
}

/// Build the real 3D codebase graph with explicit pre-truncation `total_repo_files`.
#[must_use]
#[provable_contracts_macros::contract("repo-showcase-v1.yaml", equation = "real_graph_metrics")]
pub fn build_real_codebase_graph_3d_with_total(
    repo_path: &Path,
    files: &[PathBuf],
    total_repo_files: usize,
) -> CodebaseGraph3d {
    let canon_repo = repo_path
        .canonicalize()
        .unwrap_or_else(|_| repo_path.to_path_buf());
    let target_name = canon_repo
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("repository")
        .to_string();
    let labels = build_rel_paths(repo_path, files);
    let mod_index = ModulePathIndex::build(&labels);
    let raw_edges = extract_module_path_edges(files, &labels, &mod_index);
    let (ranks, communities, comm_count) = run_sovereign_graph_algos(labels.len(), &raw_edges);
    let positions = compute_deterministic_3d_layout(&communities, &raw_edges);
    let (fan_in, fan_out) = compute_degrees(labels.len(), &raw_edges);
    let churn_map = collect_git_churn(repo_path);
    let dup_pcts = compute_duplicate_ratios(files);
    let proof_index = ContractProofIndex::scan(&canon_repo);

    let mut insights = Vec::with_capacity(labels.len());
    let mut nodes_gpu = Vec::with_capacity(labels.len());
    for i in 0..labels.len() {
        let (loc, complexity, satd, symbols, inline_contracts) = measure_file_metrics(&files[i]);
        let (contract_bound, lean_proven, contracts) =
            proof_index.resolve_for_file(&labels[i], &inline_contracts);
        let churn = churn_map.get(&labels[i]).copied().unwrap_or(0);
        let dup_pct = dup_pcts.get(i).copied().unwrap_or(0.0);
        let (tdg_ascii, tdg_score) = grade_and_score_from_metrics(loc, complexity, satd);
        let is_test = is_test_path(&labels[i]);
        let is_generated = is_generated_path_or_header(&labels[i], &files[i]);
        let pr = ranks.get(i).copied().unwrap_or(0.0);
        let risk = compute_risk_score(tdg_ascii, loc, complexity, satd, fan_in[i])
            + (churn as f32) * 1.2
            + dup_pct * 0.4;
        let (action_title, action_cmd) = recommend_action(
            &labels[i],
            ActionMetrics {
                tdg_ascii,
                loc,
                complexity,
                satd,
                churn,
                dup_pct,
                fan_in: fan_in[i],
            },
        );
        let short_name = short_label(&labels[i]);
        insights.push(NodeInsight {
            id: i,
            path: labels[i].clone(),
            short_name,
            tdg_grade: (tdg_ascii as char).to_string(),
            tdg_score,
            tdg_ascii,
            is_test,
            is_generated,
            loc,
            complexity,
            satd,
            churn,
            dup_pct,
            fan_in: fan_in[i],
            fan_out: fan_out[i],
            pagerank: pr,
            community: communities[i],
            risk_score: risk,
            pos: positions[i],
            action_title,
            action_cmd,
            symbols,
            contract_bound,
            lean_proven,
            contracts,
        });
        nodes_gpu.push(NodeGpu {
            pos: positions[i],
            pagerank: pr,
            packed_meta: pack_node_meta(tdg_ascii, communities[i], 0),
            churn_u16_complexity_u16: pack_churn_complexity(
                churn.min(u32::from(u16::MAX)) as u16,
                complexity.min(u32::from(u16::MAX)) as u16,
            ),
            label_off: 0,
            label_len: 0,
        });
    }

    let mut ranked_ids: Vec<usize> = (0..insights.len()).collect();
    ranked_ids.sort_by(|&a, &b| {
        insights[a]
            .is_test
            .cmp(&insights[b].is_test)
            .then_with(|| insights[a].is_generated.cmp(&insights[b].is_generated))
            .then_with(|| insights[b].risk_score.total_cmp(&insights[a].risk_score))
            .then_with(|| insights[b].pagerank.total_cmp(&insights[a].pagerank))
            .then_with(|| insights[a].path.cmp(&insights[b].path))
    });
    let non_test: Vec<usize> = ranked_ids
        .iter()
        .copied()
        .filter(|&i| !insights[i].is_test)
        .take(12)
        .collect();
    let top_actions: Vec<usize> = if non_test.is_empty() {
        ranked_ids.into_iter().take(12).collect()
    } else {
        non_test
    };
    let debt_hotspot_count = insights.iter().filter(|n| n.tdg_ascii >= b'D').count();
    let contract_bound_count = insights.iter().filter(|n| n.contract_bound).count();
    let lean_proven_count = insights.iter().filter(|n| n.lean_proven).count();
    tracing::info!(
        target = %target_name,
        total_files = labels.len(),
        total_repo_files,
        edges = raw_edges.len(),
        communities = comm_count,
        debt_hotspots = debt_hotspot_count,
        contract_bound = contract_bound_count,
        lean_proven = lean_proven_count,
        "built real 3D codebase showcase graph"
    );
    let edges: Vec<[u32; 2]> = raw_edges.iter().map(|&(s, d)| [s, d]).collect();
    let edges_gpu: Vec<EdgeGpu> = raw_edges
        .iter()
        .map(|&(src, dst)| EdgeGpu { src, dst })
        .collect();

    CodebaseGraph3d {
        target_name,
        total_files: insights.len(),
        total_repo_files: total_repo_files.max(insights.len()),
        total_edges: edges_gpu.len(),
        edge_count: edges_gpu.len(),
        community_count: comm_count,
        debt_hotspot_count,
        contract_bound_count,
        lean_proven_count,
        nodes_insights: insights,
        top_actions,
        edges,
        nodes_gpu,
        edges_gpu,
        labels,
    }
}

fn build_rel_paths(repo_path: &Path, files: &[PathBuf]) -> Vec<String> {
    files
        .iter()
        .map(|file| {
            file.strip_prefix(repo_path)
                .unwrap_or(file)
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect()
}

struct ModulePathIndex {
    /// Intra-crate lookup: `(crate_root, "mod::submod")` -> node index.
    by_crate_mod: BTreeMap<(String, String), usize>,
    /// Workspace-wide lookup: `"crate_ident::mod::submod"` or `"crate_ident"` -> node index.
    by_workspace_path: BTreeMap<String, usize>,
    /// Sibling lookup: `(dir, stem)` -> node index.
    by_dir_stem: BTreeMap<(String, String), usize>,
}

impl ModulePathIndex {
    fn build(labels: &[String]) -> Self {
        let mut idx_map = Self {
            by_crate_mod: BTreeMap::new(),
            by_workspace_path: BTreeMap::new(),
            by_dir_stem: BTreeMap::new(),
        };
        for (idx, rel) in labels.iter().enumerate() {
            idx_map.insert_file(idx, rel);
        }
        idx_map
    }

    fn insert_file(&mut self, idx: usize, rel: &str) {
        let (crate_root, crate_ident, mod_path) = split_workspace_mod_path(rel);
        if !mod_path.is_empty() {
            self.by_crate_mod
                .entry((crate_root.clone(), mod_path.clone()))
                .or_insert(idx);
            if crate_root.is_empty() {
                self.by_workspace_path
                    .entry(mod_path.clone())
                    .or_insert(idx);
            }
        }
        if !crate_ident.is_empty() {
            let ws_key = if mod_path.is_empty() || mod_path == "lib" {
                crate_ident
            } else {
                format!("{crate_ident}::{mod_path}")
            };
            self.by_workspace_path.entry(ws_key).or_insert(idx);
        }
        self.insert_dir_stem(idx, rel);
    }

    fn insert_dir_stem(&mut self, idx: usize, rel: &str) {
        let (dir, stem) = split_dir_stem(rel);
        if !stem.is_empty() {
            self.by_dir_stem
                .entry((dir.clone(), stem.clone()))
                .or_insert(idx);
        }
        if matches!(stem.as_str(), "mod" | "index" | "__init__") {
            let (parent, folder) = dir.rsplit_once('/').unwrap_or(("", dir.as_str()));
            if !folder.is_empty() {
                self.by_dir_stem
                    .entry((parent.to_string(), folder.to_string()))
                    .or_insert(idx);
            }
        }
    }

    fn resolve_crate_path(&self, crate_root: &str, raw: &str) -> Option<usize> {
        let parts: Vec<&str> = raw
            .split("::")
            .map(str::trim)
            .take_while(|s| !s.is_empty() && !s.starts_with('{') && *s != "*")
            .collect();
        for len in (1..=parts.len()).rev() {
            let key = parts[..len].join("::");
            if let Some(&idx) = self.by_crate_mod.get(&(crate_root.to_string(), key)) {
                return Some(idx);
            }
        }
        None
    }

    fn resolve_workspace_path(&self, raw: &str) -> Option<usize> {
        let parts: Vec<&str> = raw
            .split("::")
            .map(str::trim)
            .take_while(|s| !s.is_empty() && !s.starts_with('{') && *s != "*")
            .collect();
        for len in (1..=parts.len()).rev() {
            let key = parts[..len].join("::");
            if let Some(&idx) = self.by_workspace_path.get(&key) {
                return Some(idx);
            }
        }
        None
    }

    fn resolve_sibling(&self, dir: &str, name: &str) -> Option<usize> {
        self.by_dir_stem
            .get(&(dir.to_string(), name.to_string()))
            .copied()
    }
}

/// Split `crates/aprender-core/src/foo/bar.rs` into `("crates/aprender-core", "aprender_core", "foo::bar")`,
/// or `src/foo/bar.rs` into `("", "", "foo::bar")` (#2643).
fn split_workspace_mod_path(rel: &str) -> (String, String, String) {
    let (crate_root, crate_ident, after_src) = if let Some(rest) = rel.strip_prefix("crates/") {
        if let Some((crate_dir, inner)) = rest.split_once("/src/") {
            let ident = crate_dir.replace('-', "_");
            (format!("crates/{crate_dir}"), ident, inner)
        } else if let Some((crate_dir, inner)) = rest.split_once('/') {
            let ident = crate_dir.replace('-', "_");
            (format!("crates/{crate_dir}"), ident, inner)
        } else {
            (String::new(), String::new(), rel)
        }
    } else if let Some(inner) = rel
        .strip_prefix("src/")
        .or_else(|| rel.strip_prefix("lib/"))
    {
        (String::new(), String::new(), inner)
    } else {
        (String::new(), String::new(), rel)
    };
    let no_ext = after_src
        .rsplit_once('.')
        .map_or(after_src, |(base, _)| base);
    let trimmed = no_ext
        .strip_suffix("/mod")
        .or_else(|| no_ext.strip_suffix("/index"))
        .or_else(|| no_ext.strip_suffix("/__init__"))
        .unwrap_or(no_ext);
    let mod_path = if trimmed == "lib" || trimmed == "main" {
        String::new()
    } else {
        trimmed.replace('/', "::")
    };
    (crate_root, crate_ident, mod_path)
}

fn split_dir_stem(rel: &str) -> (String, String) {
    let (dir, file) = rel.rsplit_once('/').unwrap_or(("", rel));
    let stem = file.rsplit_once('.').map_or(file, |(b, _)| b);
    (dir.to_string(), stem.to_string())
}

fn extract_module_path_edges(
    files: &[PathBuf],
    labels: &[String],
    index: &ModulePathIndex,
) -> Vec<(u32, u32)> {
    let mut edges = BTreeSet::new();
    for (idx, file) in files.iter().enumerate() {
        let (dir, _) = split_dir_stem(&labels[idx]);
        let (crate_root, _, _) = split_workspace_mod_path(&labels[idx]);
        scan_file_module_edges(idx, file, &dir, &crate_root, index, &mut edges);
    }
    edges.into_iter().collect()
}

fn scan_file_module_edges(
    idx: usize,
    file: &Path,
    dir: &str,
    crate_root: &str,
    index: &ModulePathIndex,
    edges: &mut BTreeSet<(u32, u32)>,
) {
    let Ok(content) = std::fs::read_to_string(file) else {
        return;
    };
    let parent_dir = dir.rsplit_once('/').map_or("", |(p, _)| p);
    for line in content.lines().take(200).map(str::trim) {
        if let Some(target) = resolve_import_line(line, dir, parent_dir, crate_root, index) {
            if target != idx {
                edges.insert((idx as u32, target as u32));
            }
        }
    }
}

fn resolve_mod_decl(line: &str, dir: &str, index: &ModulePathIndex) -> Option<usize> {
    let rest = line
        .strip_prefix("mod ")
        .or_else(|| line.strip_prefix("pub mod "))
        .or_else(|| line.strip_prefix("pub(crate) mod "))?;
    let name = rest.trim_end_matches(';').trim();
    name.chars()
        .all(|c| c.is_alphanumeric() || c == '_')
        .then(|| index.resolve_sibling(dir, name))
        .flatten()
}

fn resolve_import_line(
    line: &str,
    dir: &str,
    parent_dir: &str,
    crate_root: &str,
    index: &ModulePathIndex,
) -> Option<usize> {
    if let Some(rest) = line.strip_prefix("use crate::") {
        return index.resolve_crate_path(crate_root, rest.trim_end_matches(';'));
    }
    if let Some(rest) = line.strip_prefix("use super::") {
        let first = rest.split("::").next()?.trim_end_matches(';').trim();
        return index
            .resolve_sibling(parent_dir, first)
            .or_else(|| index.resolve_sibling(dir, first));
    }
    if let Some(rest) = line.strip_prefix("use self::") {
        let first = rest.split("::").next()?.trim_end_matches(';').trim();
        return index.resolve_sibling(dir, first);
    }
    if let Some(target) = resolve_mod_decl(line, dir, index) {
        return Some(target);
    }
    let cleaned = line.strip_prefix("use ")?.trim_end_matches(';').trim();
    index.resolve_workspace_path(cleaned).or_else(|| {
        let first = cleaned.split("::").next()?.trim();
        index.resolve_sibling(dir, first)
    })
}

fn is_generated_path_or_header(rel: &str, full_path: &Path) -> bool {
    let lower = rel.to_ascii_lowercase();
    if is_generated_rel_path(&lower) {
        return true;
    }
    const MARKERS: &[&str] = &[
        "@generated",
        "auto-generated",
        "do not edit",
        "generated by ",
    ];
    let Ok(bytes) = std::fs::read(full_path) else {
        return false;
    };
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(512)]).to_ascii_lowercase();
    MARKERS.iter().any(|m| head.contains(m))
}

fn is_generated_rel_path(lower: &str) -> bool {
    const DIRS: &[&str] = &["/vendor/", "/vendored/", "/third_party/"];
    const EXTS: &[&str] = &[".min.js", ".min.css", ".pb.rs"];
    const STEMS: &[&str] = &["_generated", "_gen"];
    let fname = lower.rsplit('/').next().unwrap_or(lower);
    let stem = fname.rsplit_once('.').map_or(fname, |(b, _)| b);
    fname.starts_with("generated_")
        || fname.contains(".generated.")
        || STEMS.iter().any(|x| stem.ends_with(x))
        || EXTS.iter().any(|x| fname.ends_with(x))
        || DIRS.iter().any(|x| lower.contains(x))
}

fn is_test_path(rel: &str) -> bool {
    let lower = rel.to_ascii_lowercase();
    let fname = lower.rsplit('/').next().unwrap_or(&lower);
    let stem = fname.rsplit_once('.').map_or(fname, |(b, _)| b);
    lower.starts_with("tests/")
        || lower.contains("/tests/")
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

fn assign_louvain_communities(csr: &trueno_graph::CsrGraph, n: usize) -> (Vec<u16>, usize) {
    let mut comms = vec![0u16; n];
    let Ok(res) = trueno_graph::louvain(csr) else {
        return (comms, 1);
    };
    if res.communities.is_empty() {
        return (comms, 1);
    }
    for (cid, group) in res.communities.iter().enumerate() {
        let label = (cid % usize::from(u16::MAX)) as u16;
        for &nid in group {
            if let Some(slot) = comms.get_mut(nid.0 as usize) {
                *slot = label;
            }
        }
    }
    (comms, res.communities.len())
}

fn run_sovereign_graph_algos(n: usize, edges: &[(u32, u32)]) -> (Vec<f32>, Vec<u16>, usize) {
    if n == 0 {
        return (Vec::new(), Vec::new(), 0);
    }
    let mut csr = trueno_graph::CsrGraph::new();
    for &(u, v) in edges {
        let _ = csr.add_edge(trueno_graph::NodeId(u), trueno_graph::NodeId(v), 1.0);
    }
    let raw_ranks = trueno_graph::pagerank(&csr, 20, 1e-6).unwrap_or_default();
    let max_r = raw_ranks.iter().copied().fold(0.0_f32, f32::max).max(1e-6);
    let ranks: Vec<f32> = (0..n)
        .map(|i| (raw_ranks.get(i).copied().unwrap_or(0.0) / max_r).clamp(0.0, 1.0))
        .collect();
    let (comms, comm_count) = assign_louvain_communities(&csr, n);
    (ranks, comms, comm_count)
}

fn compute_degrees(n: usize, edges: &[(u32, u32)]) -> (Vec<u32>, Vec<u32>) {
    let mut fan_in = vec![0u32; n];
    let mut fan_out = vec![0u32; n];
    for &(u, v) in edges {
        if let Some(slot) = fan_out.get_mut(u as usize) {
            *slot += 1;
        }
        if let Some(slot) = fan_in.get_mut(v as usize) {
            *slot += 1;
        }
    }
    (fan_in, fan_out)
}

fn record_non_test_line(
    t: &str,
    cyc: &mut u32,
    satd: &mut u32,
    symbols: &mut Vec<String>,
    inline_contracts: &mut Vec<String>,
) {
    *satd += u32::from(is_satd_comment_line(t));
    *cyc += count_branch_tokens(t);
    if symbols.len() < 16 {
        if let Some(sym) = extract_symbol_name(t).filter(|s| !symbols.contains(s)) {
            symbols.push(sym);
        }
    }
    if let Some(cname) = extract_inline_contract_macro(t).filter(|c| !inline_contracts.contains(c))
    {
        inline_contracts.push(cname);
    }
}

fn measure_file_metrics(path: &Path) -> (u32, u32, u32, Vec<String>, Vec<String>) {
    let Ok(content) = std::fs::read_to_string(path) else {
        return (1, 1, 0, Vec::new(), Vec::new());
    };
    let (mut loc, mut cyc, mut satd) = (0u32, 1u32, 0u32);
    let (mut symbols, mut inline_contracts) = (Vec::new(), Vec::new());
    let mut in_cfg_test = false;
    for t in content.lines().map(str::trim).filter(|l| !l.is_empty()) {
        in_cfg_test |= t.starts_with("#[cfg(test)]");
        loc += 1;
        if !in_cfg_test {
            record_non_test_line(t, &mut cyc, &mut satd, &mut symbols, &mut inline_contracts);
        }
    }
    (loc.max(1), cyc, satd, symbols, inline_contracts)
}

/// Only count SATD markers inside actual comments, never inside string literals
/// or detector code (prevents linter self-detection false positives).
fn is_satd_comment_line(trimmed: &str) -> bool {
    let is_comment = trimmed.starts_with("//")
        || trimmed.starts_with("/*")
        || trimmed.starts_with('*')
        || trimmed.starts_with("# ");
    is_comment
        && (trimmed.contains("TODO:")
            || trimmed.contains("FIXME:")
            || trimmed.contains("HACK:")
            || trimmed.contains("TODO(")
            || trimmed.contains("FIXME("))
}

fn extract_inline_contract_macro(trimmed: &str) -> Option<String> {
    if !trimmed.starts_with("#[") || !trimmed.contains("contract(") {
        return None;
    }
    let after = trimmed.split("contract(").nth(1)?;
    let quoted = after.split('"').nth(1)?;
    let valid = quoted.len() >= 2
        && quoted.len() <= 64
        && quoted
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
    if valid {
        Some(quoted.to_string())
    } else {
        None
    }
}

fn extract_symbol_name(trimmed: &str) -> Option<String> {
    let prefixes = [
        "pub fn ",
        "pub async fn ",
        "fn ",
        "async fn ",
        "pub struct ",
        "struct ",
        "pub enum ",
        "enum ",
        "pub trait ",
        "trait ",
        "def ",
        "class ",
        "export function ",
        "function ",
    ];
    for p in prefixes {
        if let Some(rest) = trimmed.strip_prefix(p) {
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if name.len() >= 3 {
                return Some(name);
            }
        }
    }
    None
}

fn count_branch_tokens(trimmed: &str) -> u32 {
    let mut c = 0u32;
    if trimmed.starts_with("if ")
        || trimmed.starts_with("else if ")
        || trimmed.starts_with("for ")
        || trimmed.starts_with("while ")
        || trimmed.starts_with("match ")
    {
        c += 1;
    }
    if trimmed.contains("&&") || trimmed.contains("||") {
        c += 1;
    }
    c
}

fn grade_and_score_from_metrics(loc: u32, complexity: u32, satd: u32) -> (u8, f32) {
    let penalty = (loc / 120) + (complexity / 12) + satd * 2;
    let score = (100.0 - (penalty as f32) * 5.0).clamp(0.0, 100.0);
    let grade = match penalty {
        0..=2 => b'A',
        3..=5 => b'B',
        6..=9 => b'C',
        10..=14 => b'D',
        _ => b'F',
    };
    (grade, score)
}

fn shell_quote_path(path: &str) -> String {
    format!("'{}'", path.replace('\'', "'\\''"))
}

fn compute_risk_score(tdg_ascii: u8, loc: u32, complexity: u32, satd: u32, fan_in: u32) -> f32 {
    let grade_pen = f32::from(tdg_ascii.saturating_sub(b'A')) * 22.0;
    let base = grade_pen + (complexity as f32) * 1.8 + (satd as f32) * 10.0 + (loc as f32) / 35.0;
    base * (1.0 + (fan_in as f32) * 0.35)
}

struct ActionMetrics {
    tdg_ascii: u8,
    loc: u32,
    complexity: u32,
    satd: u32,
    churn: u32,
    dup_pct: f32,
    fan_in: u32,
}

fn recommend_action(path: &str, m: ActionMetrics) -> (String, String) {
    let ActionMetrics {
        tdg_ascii,
        loc,
        complexity,
        satd,
        churn,
        dup_pct,
        fan_in,
    } = m;
    let quoted = shell_quote_path(path);
    if fan_in >= 8 {
        (
            format!("Audit high-blast-radius hub ({fan_in} callers, {loc} LOC)"),
            format!("pmat tdg {quoted} --include-components"),
        )
    } else if complexity >= 50 {
        (
            format!("Reduce extreme cyclomatic complexity (cyc {complexity}, {loc} LOC)"),
            format!("pmat analyze complexity --path {quoted}"),
        )
    } else if dup_pct >= 25.0 {
        (
            format!("Deduplicate repeated code blocks ({dup_pct:.1}% dup, {loc} LOC)"),
            format!("pmat analyze duplicates --path {quoted}"),
        )
    } else if satd >= 2 {
        (
            format!("Resolve {satd} SATD debt markers ({loc} LOC, cyc {complexity})"),
            format!("pmat analyze satd --path {quoted}"),
        )
    } else if churn >= 5 {
        (
            format!("Stabilize high-churn hotspot ({churn} commits, cyc {complexity})"),
            format!("pmat analyze churn --path {quoted}"),
        )
    } else if loc >= 600 || tdg_ascii >= b'D' {
        (
            format!(
                "Decompose oversized module ({loc} LOC, TDG {}, cyc {complexity})",
                tdg_ascii as char
            ),
            format!("pmat tdg {quoted} --include-components"),
        )
    } else {
        (
            format!(
                "Healthy module (TDG {}, {loc} LOC, cyc {complexity})",
                tdg_ascii as char
            ),
            format!("pmat tdg {quoted}"),
        )
    }
}

fn short_label(path: &str) -> String {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() <= 2 {
        path.to_string()
    } else {
        format!("{}/{}", parts[parts.len() - 2], parts[parts.len() - 1])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_real_codebase_graph_metrics_and_action_ranking() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let hub = tmp.path().join("core_hub.rs");
        let debt = tmp.path().join("debt_monster.rs");
        std::fs::write(&hub, "pub fn shared() -> usize { 1 }\n").expect("write hub");
        let mut heavy = String::from("use core_hub;\n// TODO fix debt\n");
        for i in 0..140 {
            heavy.push_str(&format!("if x == {i} && y > 0 {{ }}\n"));
        }
        std::fs::write(&debt, heavy).expect("write debt");

        let graph = build_real_codebase_graph_3d(tmp.path(), &[hub, debt]);
        assert_eq!(graph.total_files, 2);
        assert_eq!(graph.total_edges, 1);
        assert_eq!(graph.top_actions[0], 1, "debt_monster.rs must rank #1");
        assert!(graph.nodes_insights[1].tdg_ascii >= b'C');
        assert!(graph.nodes_insights[1]
            .action_cmd
            .contains("debt_monster.rs"));
    }
}
