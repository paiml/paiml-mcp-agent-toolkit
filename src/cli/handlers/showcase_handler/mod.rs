//! `pmat showcase` — Sovereign repo showcase command (v3.70.0, #2631).
//!
//! Runs 5 deterministic offline sovereign stages (`graph_viz`, `rag_query`,
//! `wasm_budgets`, `pv_comply`, `mcp_parity`) plus opt-in isolated `--falsify`,
//! enforces the anti-vacuity floor (`>= 3` measured, `0` failed), emits a
//! canonical deterministic JSON receipt (timings strictly separate), and
//! renders pure-function terminal, Markdown, and zero-JS static HTML reports.

pub mod receipt;
pub mod render;
pub mod stages;
pub mod stages_verify;

#[cfg(test)]
mod tests;

use anyhow::Result;
use receipt::{
    canonical_receipt_sha256, evaluate_showcase_gate, ShowcaseBundle, ShowcaseReceipt,
    ShowcaseTimings, StageId, SHOWCASE_SCHEMA_VERSION,
};
use render::{render_html, render_markdown, render_terminal_summary};
use stages::{probe_external_tools, resolve_head_sha, run_graph_viz_stage, run_rag_query_stage};
use stages_verify::{
    run_falsify_stage, run_mcp_parity_stage, run_pv_comply_stage, run_wasm_budgets_stage,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// CLI arguments for `pmat showcase`.
#[derive(Debug, Clone)]
pub struct ShowcaseArgs {
    pub path: PathBuf,
    pub out: Option<PathBuf>,
    pub falsify: bool,
    pub strict_all: bool,
    pub self_test: bool,
    pub json: bool,
    pub webgpu: bool,
    pub serve: Option<PathBuf>,
    pub port: u16,
    pub export_mp4: Option<PathBuf>,
}

/// Execute all showcase stages and return the complete `ShowcaseBundle`.
pub fn execute_showcase(args: &ShowcaseArgs) -> Result<ShowcaseBundle> {
    let total_start = Instant::now();
    let repo_path = if args.path.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        args.path.clone()
    };
    let canonical_dir = repo_path
        .canonicalize()
        .unwrap_or_else(|_| repo_path.clone());
    let target_name = canonical_dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("repository")
        .to_string();

    let repo_head_sha = resolve_head_sha(&canonical_dir);
    let external_tools = probe_external_tools();

    let mut stages_map = BTreeMap::new();
    let mut per_stage_ms = BTreeMap::new();

    let t0 = Instant::now();
    let (graph_res, graph_terminal) = run_graph_viz_stage(&canonical_dir);
    per_stage_ms.insert(StageId::GraphViz, t0.elapsed().as_millis() as u64);
    stages_map.insert(StageId::GraphViz, graph_res);

    let t1 = Instant::now();
    let rag_res = run_rag_query_stage(&canonical_dir);
    per_stage_ms.insert(StageId::RagQuery, t1.elapsed().as_millis() as u64);
    stages_map.insert(StageId::RagQuery, rag_res);

    let t2 = Instant::now();
    let wasm_res = run_wasm_budgets_stage(&canonical_dir, args.self_test);
    per_stage_ms.insert(StageId::WasmBudgets, t2.elapsed().as_millis() as u64);
    stages_map.insert(StageId::WasmBudgets, wasm_res);

    let t3 = Instant::now();
    let pv_res = run_pv_comply_stage(&canonical_dir, &external_tools);
    per_stage_ms.insert(StageId::PvComply, t3.elapsed().as_millis() as u64);
    stages_map.insert(StageId::PvComply, pv_res);

    let t4 = Instant::now();
    let mcp_res = run_mcp_parity_stage();
    per_stage_ms.insert(StageId::McpParity, t4.elapsed().as_millis() as u64);
    stages_map.insert(StageId::McpParity, mcp_res);

    if args.falsify {
        let t5 = Instant::now();
        let falsify_res = run_falsify_stage(&canonical_dir);
        per_stage_ms.insert(StageId::Falsify, t5.elapsed().as_millis() as u64);
        stages_map.insert(StageId::Falsify, falsify_res);
    }

    let receipt = ShowcaseReceipt {
        schema_version: SHOWCASE_SCHEMA_VERSION,
        repo_head_sha,
        target_name,
        stages: stages_map,
        external_tools,
        graph_terminal,
    };
    let canonical_sha256 = canonical_receipt_sha256(&receipt)?;
    let timings = ShowcaseTimings {
        total_ms: total_start.elapsed().as_millis() as u64,
        per_stage_ms,
    };

    Ok(ShowcaseBundle {
        receipt,
        canonical_sha256,
        timings,
    })
}

/// Write `showcase-receipt.json`, `showcase.md`, and zero-JS `showcase.html` into `out_dir`.
pub fn write_showcase_artifacts(bundle: &ShowcaseBundle, out_dir: &Path) -> Result<()> {
    std::fs::create_dir_all(out_dir)?;
    let receipt_json = serde_json::to_string_pretty(bundle)?;
    let md = render_markdown(&bundle.receipt, &bundle.canonical_sha256);
    let html = render_html(&bundle.receipt, &bundle.canonical_sha256);

    std::fs::write(out_dir.join("showcase-receipt.json"), receipt_json)?;
    std::fs::write(out_dir.join("showcase.md"), md)?;
    std::fs::write(out_dir.join("showcase.html"), html)?;
    Ok(())
}

/// Export deterministic 3D `graph.pmat-graph.bin`, static SVG poster `index.html`,
/// and 2-line generated `boot.js` for `pmat showcase --webgpu` (#2632).
pub fn write_webgpu_3d_artifacts(
    bundle: &ShowcaseBundle,
    repo_path: &Path,
    out_dir: &Path,
) -> Result<()> {
    use crate::services::showcase_graph_bin::{
        compute_deterministic_3d_layout, encode_graph_bin, pack_churn_complexity, pack_node_meta,
        render_static_svg_poster, EdgeGpu, NodeGpu,
    };

    std::fs::create_dir_all(out_dir)?;
    let files = stages::collect_source_files(repo_path, 160);
    let labels: Vec<String> = if files.is_empty() {
        vec!["root".to_string()]
    } else {
        files
            .iter()
            .map(|f| {
                f.strip_prefix(repo_path)
                    .unwrap_or(f)
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect()
    };

    let communities: Vec<u16> = (0..labels.len()).map(|i| (i % 6) as u16).collect();
    let raw_edges: Vec<(u32, u32)> = (0..labels.len().saturating_sub(1))
        .map(|i| (i as u32, (i + 1) as u32))
        .collect();
    let positions = compute_deterministic_3d_layout(&communities, &raw_edges);
    let nodes: Vec<NodeGpu> = positions
        .iter()
        .enumerate()
        .map(|(i, p)| NodeGpu {
            pos: *p,
            pagerank: 1.0 / (labels.len().max(1) as f32),
            packed_meta: pack_node_meta(b'A', communities[i], 0),
            churn_u16_complexity_u16: pack_churn_complexity(0, 1),
            label_off: 0,
            label_len: 0,
        })
        .collect();
    let edges: Vec<EdgeGpu> = raw_edges
        .iter()
        .map(|&(src, dst)| EdgeGpu { src, dst })
        .collect();

    let mut sha_bytes = [0u8; 32];
    for (i, chunk) in bundle
        .canonical_sha256
        .as_bytes()
        .chunks(2)
        .take(32)
        .enumerate()
    {
        if let Ok(hex) = std::str::from_utf8(chunk) {
            sha_bytes[i] = u8::from_str_radix(hex, 16).unwrap_or(0);
        }
    }

    let bin = encode_graph_bin(sha_bytes, &nodes, &edges, &labels)?;
    std::fs::write(out_dir.join("graph.pmat-graph.bin"), bin)?;

    let sha_short = bundle
        .canonical_sha256
        .get(..12)
        .unwrap_or(&bundle.canonical_sha256);
    let svg_poster = render_static_svg_poster(
        &bundle.receipt.target_name,
        nodes.len(),
        edges.len(),
        sha_short,
    );
    crate::services::showcase_webgpu_bundle::write_webgpu_explorer_files(
        out_dir,
        &bundle.receipt.target_name,
        &svg_poster,
    )?;
    Ok(())
}

/// Export a guaranteed 1920x1080 60fps 60-second H.264/AVC MP4 repo tour (`#2632`).
pub fn export_showcase_mp4(repo_path: &Path, mp4_path: &Path) -> Result<()> {
    use crate::services::showcase_graph_bin::{
        compute_deterministic_3d_layout, pack_churn_complexity, pack_node_meta, EdgeGpu, NodeGpu,
    };
    use crate::services::showcase_mp4::{export_repo_tour_mp4, TOUR_TOTAL_FRAMES};

    let files = stages::collect_source_files(repo_path, 160);
    let n = files.len().max(1);
    let communities: Vec<u16> = (0..n).map(|i| (i % 6) as u16).collect();
    let raw_edges: Vec<(u32, u32)> = (0..n.saturating_sub(1))
        .map(|i| (i as u32, (i + 1) as u32))
        .collect();
    let positions = compute_deterministic_3d_layout(&communities, &raw_edges);
    let nodes: Vec<NodeGpu> = positions
        .iter()
        .enumerate()
        .map(|(i, p)| NodeGpu {
            pos: *p,
            pagerank: (n - i) as f32 / (n as f32 * 2.0),
            packed_meta: pack_node_meta(b'A' + (i % 5) as u8, communities[i], 0),
            churn_u16_complexity_u16: pack_churn_complexity(0, 1),
            label_off: 0,
            label_len: 0,
        })
        .collect();
    let edges: Vec<EdgeGpu> = raw_edges
        .iter()
        .map(|&(src, dst)| EdgeGpu { src, dst })
        .collect();

    export_repo_tour_mp4(mp4_path, &nodes, &edges, TOUR_TOTAL_FRAMES)
}

/// Top-level CLI handler for `pmat showcase`.
pub async fn handle_showcase(args: ShowcaseArgs) -> Result<()> {
    if let Some(serve_dir) = &args.serve {
        return crate::services::showcase_graph_bin::serve_showcase_loopback(serve_dir, args.port);
    }

    let bundle = execute_showcase(&args)?;

    if let Some(out_dir) = &args.out {
        write_showcase_artifacts(&bundle, out_dir)?;
        if args.webgpu {
            write_webgpu_3d_artifacts(&bundle, &args.path, out_dir)?;
        }
    }

    if let Some(mp4_path) = &args.export_mp4 {
        export_showcase_mp4(&args.path, mp4_path)?;
    }

    if args.json {
        println!("{}", serde_json::to_string_pretty(&bundle)?);
    } else {
        print!(
            "{}",
            render_terminal_summary(&bundle.receipt, &bundle.canonical_sha256)
        );
    }

    evaluate_showcase_gate(&bundle.receipt, args.strict_all)?;
    Ok(())
}
