//! Deterministic 3D Graph Binary Exporter (`graph.pmat-graph.bin`) and
//! loopback-only `pmat showcase --serve` helper (v3.72.0, #2632, #2658).
//!
//! Powered directly by the single shared sovereign `aprender-present-scene3d` codec
//! (`contracts/webgpu-showcase-3d-v1.yaml` + `contracts/present-scene3d-v1.yaml`):
//! - `NodeGpu`: 32 bytes (16-byte WGSL aligned, zero `f16`)
//! - `EdgeGpu`: 8 bytes (`src: u32, dst: u32`)
//! - Bounds-checked decoding that never panics on truncated/corrupt buffers.

use anyhow::Result;

pub use super::showcase_serve::{
    mime_type_for_path, safe_resolve_static_path, serve_showcase_loopback,
};
pub use presentar_scene3d::{
    compute_deterministic_3d_layout, pack_churn_complexity, pack_node_meta, EdgeGpu,
    Graph3dBin as DecodedGraph3d, NodeGpu, GRAPH_BIN_HEADER_LEN, GRAPH_BIN_MAGIC,
    GRAPH_BIN_VERSION,
};

/// Encode nodes, edges, and UTF-8 labels into canonical `PMATGR3D` v1 bytes via `aprender-present-scene3d`.
///
/// Bound to `contracts/webgpu-showcase-3d-v1.yaml::deterministic_3d_graph_binary_layout`.
#[provable_contracts_macros::contract(
    "webgpu-showcase-3d-v1.yaml",
    equation = "deterministic_3d_graph_binary_layout"
)]
pub fn encode_graph_bin(
    receipt_sha256: [u8; 32],
    nodes: &[NodeGpu],
    edges: &[EdgeGpu],
    labels: &[String],
) -> Result<Vec<u8>> {
    let graph = DecodedGraph3d::new(
        receipt_sha256,
        nodes.to_vec(),
        edges.to_vec(),
        labels.to_vec(),
    );
    presentar_scene3d::encode_pmatgr3d(&graph).map_err(|e| anyhow::anyhow!("{e}"))
}

/// Bounds-checked decoder for `PMATGR3D` v1 buffers via `aprender-present-scene3d` (never panics on corrupt input).
pub fn decode_graph_bin(buf: &[u8]) -> Result<DecodedGraph3d> {
    presentar_scene3d::decode_pmatgr3d(buf).map_err(|e| anyhow::anyhow!("{e}"))
}

/// Static SVG poster (`<= 4 KB`, default visible on `file://`).
#[must_use]
pub fn render_static_svg_poster(
    target_name: &str,
    node_count: usize,
    edge_count: usize,
    sha_short: &str,
) -> String {
    let safe_name = escape_svg_bounded(target_name, 64);
    let safe_sha = escape_svg_bounded(sha_short, 16);
    format!(
        concat!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 640 280" role="img" aria-label="PMAT 3D Graph Poster">"##,
            r##"<rect width="640" height="280" fill="#0f172a" rx="8"/>"##,
            r##"<g stroke="#38bdf8" stroke-opacity="0.45" stroke-width="1.5">"##,
            r##"<line x1="160" y1="120" x2="320" y2="85"/><line x1="320" y1="85" x2="480" y2="135"/><line x1="160" y1="120" x2="480" y2="135"/>"##,
            r##"</g>"##,
            r##"<circle cx="160" cy="120" r="10" fill="#38bdf8"/><circle cx="320" cy="85" r="14" fill="#34d399"/><circle cx="480" cy="135" r="11" fill="#f59e0b"/>"##,
            r##"<text x="24" y="34" fill="#f8fafc" font-family="monospace" font-size="16" font-weight="700">PMAT 3D Graph Showcase: {name}</text>"##,
            r##"<text x="24" y="220" fill="#cbd5e1" font-family="monospace" font-size="13">{nodes} nodes · {edges} edges · receipt {sha}</text>"##,
            r##"<text x="24" y="248" fill="#94a3b8" font-family="monospace" font-size="12">Static SVG poster (file:// safe). For live 3D WebGPU: run pmat showcase --serve DIR</text>"##,
            r##"</svg>"##
        ),
        name = safe_name,
        nodes = node_count,
        edges = edge_count,
        sha = safe_sha,
    )
}

fn escape_svg_bounded(s: &str, max_chars: usize) -> String {
    let clipped: String = s.chars().take(max_chars).collect();
    clipped
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn test_binary_layout_determinism_and_bounds_safety() {
        assert_eq!(std::mem::size_of::<NodeGpu>(), 32);
        assert_eq!(std::mem::size_of::<EdgeGpu>(), 8);
        assert_eq!(std::mem::offset_of!(NodeGpu, pos), 0);
        assert_eq!(std::mem::offset_of!(NodeGpu, pagerank), 12);
        assert_eq!(std::mem::offset_of!(NodeGpu, packed_meta), 16);
        assert_eq!(std::mem::offset_of!(NodeGpu, churn_u16_complexity_u16), 20);
        assert_eq!(std::mem::offset_of!(NodeGpu, label_off), 24);
        assert_eq!(std::mem::offset_of!(NodeGpu, label_len), 28);

        let comms = [0u16, 1, 1];
        let edges_raw = [(0u32, 1u32), (1, 2)];
        let pos1 = compute_deterministic_3d_layout(&comms, &edges_raw);
        let pos2 = compute_deterministic_3d_layout(&comms, &edges_raw);
        assert_eq!(pos1, pos2);
        assert!(pos1.iter().all(|p| p.iter().all(|c| c.is_finite())));

        let nodes: Vec<NodeGpu> = pos1
            .iter()
            .enumerate()
            .map(|(i, p)| NodeGpu {
                pos: *p,
                pagerank: 0.25 + (i as f32) * 0.1,
                packed_meta: pack_node_meta(b'A', comms[i], 0),
                churn_u16_complexity_u16: pack_churn_complexity(10, 5),
                label_off: 0,
                label_len: 0,
            })
            .collect();
        let edges = vec![EdgeGpu { src: 0, dst: 1 }, EdgeGpu { src: 1, dst: 2 }];
        let labels = vec![
            "src/a.rs".to_string(),
            "src/b.rs".to_string(),
            "src/c.rs".to_string(),
        ];
        let sha = [0x42u8; 32];

        let b1 = encode_graph_bin(sha, &nodes, &edges, &labels).expect("encode 1");
        let b2 = encode_graph_bin(sha, &nodes, &edges, &labels).expect("encode 2");
        assert_eq!(b1, b2, "PMATGR3D encoding must be byte-identical");

        let decoded = decode_graph_bin(&b1).expect("decode");
        assert_eq!(decoded.receipt_sha256, sha);
        assert_eq!(decoded.nodes.len(), 3);
        assert_eq!(decoded.edges, edges);
        assert_eq!(decoded.labels, labels);

        for k in [
            0usize,
            4,
            32,
            GRAPH_BIN_HEADER_LEN - 1,
            GRAPH_BIN_HEADER_LEN + 4,
        ] {
            assert!(decode_graph_bin(&b1[..k]).is_err());
        }
    }

    #[test]
    fn test_static_poster_and_mime_contract() {
        let svg = render_static_svg_poster("pmat", 120, 340, "abcdef123456");
        assert!(
            svg.len() <= 4096,
            "SVG poster must be <= 4 KB, got {}",
            svg.len()
        );
        assert!(svg.contains("run pmat showcase --serve DIR"));
        assert!(!svg.to_ascii_lowercase().contains("<script"));

        assert_eq!(
            mime_type_for_path(Path::new("app.wasm")),
            "application/wasm"
        );
        assert_eq!(
            mime_type_for_path(Path::new("boot.js")),
            "text/javascript; charset=utf-8"
        );
        assert_eq!(
            mime_type_for_path(Path::new("graph.pmat-graph.bin")),
            "application/octet-stream"
        );
        assert!(safe_resolve_static_path(Path::new("/tmp/x"), "/../etc/passwd").is_none());
        assert!(safe_resolve_static_path(Path::new("/tmp/x"), "/index.html").is_some());
    }
}
