//! Real per-file structural metrics, dependency graph, and ranked actionable
//! refactoring queue for `pmat showcase --webgpu` and `--export-mp4` (#2632, #2663).
//!
//! Uses single-pass parallel `rayon` file loading, `trueno_graph::pagerank`,
//! `trueno_graph::louvain`, and structured `tracing` spans.

mod edges;
mod metrics;
#[cfg(test)]
mod tests;

use super::showcase_graph_bin::{
    compute_deterministic_3d_layout, pack_churn_complexity, pack_node_meta, EdgeGpu, NodeGpu,
};
use super::showcase_proof_metrics::{
    collect_git_churn, compute_duplicate_ratios, ContractProofIndex,
};
use edges::{extract_module_path_edges_from_contents, ModulePathIndex};
pub(crate) use metrics::is_test_path;
use metrics::{
    compute_risk_score, grade_and_score_from_metrics, is_generated_content,
    measure_content_metrics, recommend_action, short_label, ActionMetrics,
};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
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
    let _span = tracing::info_span!(
        "showcase_build_graph_3d",
        files = files.len(),
        total_repo_files
    )
    .entered();
    let canon_repo = repo_path
        .canonicalize()
        .unwrap_or_else(|_| repo_path.to_path_buf());
    let target_name = canon_repo
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("repository")
        .to_string();
    let labels = build_rel_paths(repo_path, files);

    // Single-pass parallel file read (eliminates 3x redundant sequential disk I/O).
    let contents: Vec<String> = files
        .par_iter()
        .map(|f| std::fs::read_to_string(f).unwrap_or_default())
        .collect();

    let mod_index = ModulePathIndex::build(&labels);
    let raw_edges = extract_module_path_edges_from_contents(&contents, &labels, &mod_index);
    let (ranks, communities, comm_count) = run_sovereign_graph_algos(labels.len(), &raw_edges);
    let positions = compute_deterministic_3d_layout(&communities, &raw_edges);
    let (fan_in, fan_out) = compute_degrees(labels.len(), &raw_edges);
    let churn_map = collect_git_churn(repo_path);
    let dup_pcts = compute_duplicate_ratios(files);
    let proof_index = ContractProofIndex::scan(&canon_repo);

    let built: Vec<(NodeInsight, NodeGpu)> = (0..labels.len())
        .into_par_iter()
        .map(|i| {
            let (loc, complexity, satd, symbols, inline_contracts) =
                measure_content_metrics(&contents[i]);
            let (contract_bound, lean_proven, contracts) =
                proof_index.resolve_for_file(&labels[i], &inline_contracts);
            let churn = churn_map.get(&labels[i]).copied().unwrap_or(0);
            let dup_pct = dup_pcts.get(i).copied().unwrap_or(0.0);
            let (tdg_ascii, tdg_score) = grade_and_score_from_metrics(loc, complexity, satd);
            let is_test = is_test_path(&labels[i]);
            let is_generated = is_generated_content(&labels[i], &contents[i]);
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
            let insight = NodeInsight {
                id: i,
                path: labels[i].clone(),
                short_name: short_label(&labels[i]),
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
            };
            let gpu = NodeGpu {
                pos: positions[i],
                pagerank: pr,
                packed_meta: pack_node_meta(tdg_ascii, communities[i], 0),
                churn_u16_complexity_u16: pack_churn_complexity(
                    churn.min(u32::from(u16::MAX)) as u16,
                    complexity.min(u32::from(u16::MAX)) as u16,
                ),
                label_off: 0,
                label_len: 0,
            };
            (insight, gpu)
        })
        .collect();

    let (insights, nodes_gpu): (Vec<_>, Vec<_>) = built.into_iter().unzip();
    let top_actions = rank_top_actions(&insights);
    let debt_hotspot_count = insights.iter().filter(|n| n.tdg_ascii >= b'D').count();
    let contract_bound_count = insights.iter().filter(|n| n.contract_bound).count();
    let lean_proven_count = insights.iter().filter(|n| n.lean_proven).count();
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

fn rank_top_actions(insights: &[NodeInsight]) -> Vec<usize> {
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
    if non_test.is_empty() {
        ranked_ids.into_iter().take(12).collect()
    } else {
        non_test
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

pub(crate) fn run_sovereign_graph_algos(
    n: usize,
    edges: &[(u32, u32)],
) -> (Vec<f32>, Vec<u16>, usize) {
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

pub(crate) fn compute_degrees(n: usize, edges: &[(u32, u32)]) -> (Vec<u32>, Vec<u32>) {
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
