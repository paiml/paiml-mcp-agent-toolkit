//! Deterministic 3D Graph Binary Exporter (`graph.pmat-graph.bin`) and
//! loopback-only `pmat showcase --serve` helper (v3.71.0, #2632).
//!
//! Layout is bound to `contracts/webgpu-showcase-3d-v1.yaml`:
//! - `NodeGpu`: 32 bytes (16-byte WGSL aligned, zero `f16`)
//! - `EdgeGpu`: 8 bytes (`src: u32, dst: u32`)
//! - Bounds-checked decoding that never panics on truncated/corrupt buffers.

use anyhow::{bail, Result};
use std::f32::consts::TAU;

pub use super::showcase_serve::{
    mime_type_for_path, safe_resolve_static_path, serve_showcase_loopback,
};

/// 8-byte magic header for `graph.pmat-graph.bin`.
pub const GRAPH_BIN_MAGIC: [u8; 8] = *b"PMATGR3D";

/// Binary schema version.
pub const GRAPH_BIN_VERSION: u32 = 1;

/// Fixed byte size of the binary header:
/// 8 (magic) + 4 (version) + 32 (sha256) + 4*4 (node_count, edge_count, strings_off, strings_len) = 60 bytes.
pub const GRAPH_BIN_HEADER_LEN: usize = 60;

/// 32-byte stride, 4-byte WGSL-aligned GPU node record (8 four-byte scalars, zero `f16`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NodeGpu {
    pub pos: [f32; 3],
    pub pagerank: f32,
    pub packed_meta: u32,
    pub churn_u16_complexity_u16: u32,
    pub label_off: u32,
    pub label_len: u32,
}

/// 8-byte GPU edge record (`src -> dst`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EdgeGpu {
    pub src: u32,
    pub dst: u32,
}

/// Decoded 3D graph bundle.
#[derive(Debug, Clone, PartialEq)]
pub struct DecodedGraph3d {
    pub receipt_sha256: [u8; 32],
    pub nodes: Vec<NodeGpu>,
    pub edges: Vec<EdgeGpu>,
    pub labels: Vec<String>,
}

/// Pack `(tdg_grade, community_id, flags)` into `NodeGpu::packed_meta`.
#[must_use]
pub const fn pack_node_meta(tdg_grade: u8, community_id: u16, flags: u8) -> u32 {
    (tdg_grade as u32) | ((community_id as u32) << 8) | ((flags as u32) << 24)
}

/// Pack normalized `(churn_u16, complexity_u16)` into a single `u32`.
#[must_use]
pub const fn pack_churn_complexity(churn_u16: u16, complexity_u16: u16) -> u32 {
    (churn_u16 as u32) | ((complexity_u16 as u32) << 16)
}

/// Compute deterministic 3D coordinates `pos: [f32; 3]` for `n` nodes.
///
/// Places community clusters on a 3D Fibonacci sphere and applies bounded
/// deterministic spring relaxation along edges. Never returns NaN or Inf.
#[must_use]
pub fn compute_deterministic_3d_layout(communities: &[u16], edges: &[(u32, u32)]) -> Vec<[f32; 3]> {
    if communities.is_empty() {
        return Vec::new();
    }
    let mut pos = seed_fibonacci_sphere(communities);
    for _ in 0..8 {
        relax_layout_step(&mut pos, edges);
    }
    pos
}

fn seed_fibonacci_sphere(communities: &[u16]) -> Vec<[f32; 3]> {
    let n = communities.len();
    let golden_angle = std::f32::consts::PI * (3.0 - 5.0_f32.sqrt());
    communities
        .iter()
        .enumerate()
        .map(|(i, &cid)| {
            let t = (i as f32 + 0.5) / (n as f32);
            let y = 1.0 - 2.0 * t;
            let r_xy = (1.0 - y * y).max(0.0).sqrt();
            let theta = golden_angle * (i as f32) + (cid as f32) * (TAU / 13.0);
            let radius = 1.0 + 0.15 * ((cid % 5) as f32);
            [
                radius * r_xy * theta.cos(),
                radius * y,
                radius * r_xy * theta.sin(),
            ]
        })
        .collect()
}

fn relax_layout_step(pos: &mut [[f32; 3]], edges: &[(u32, u32)]) {
    let mut delta = vec![[0.0_f32; 3]; pos.len()];
    for &(u, v) in edges {
        apply_edge_attraction(pos, &mut delta, u as usize, v as usize);
    }
    for (p, d) in pos.iter_mut().zip(delta.iter()) {
        for axis in 0..3 {
            let next = (p[axis] + d[axis]).clamp(-4.0, 4.0);
            p[axis] = if next.is_finite() { next } else { 0.0 };
        }
    }
}

fn apply_edge_attraction(pos: &[[f32; 3]], delta: &mut [[f32; 3]], ui: usize, vi: usize) {
    if ui >= pos.len() || vi >= pos.len() || ui == vi {
        return;
    }
    for axis in 0..3 {
        let d = (pos[vi][axis] - pos[ui][axis]) * 0.04;
        delta[ui][axis] += d;
        delta[vi][axis] -= d;
    }
}

/// Encode nodes, edges, and UTF-8 labels into canonical `PMATGR3D` v1 bytes.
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
    if nodes.len() != labels.len() {
        bail!(
            "nodes/labels length mismatch: {} != {}",
            nodes.len(),
            labels.len()
        );
    }

    let (patched_nodes, string_table) = build_patched_nodes_and_strings(nodes, labels)?;
    let nodes_bytes = std::mem::size_of_val(patched_nodes.as_slice());
    let edges_bytes = std::mem::size_of_val(edges);
    let strings_off = u32::try_from(GRAPH_BIN_HEADER_LEN + nodes_bytes + edges_bytes)?;
    let strings_len = u32::try_from(string_table.len())?;

    let mut out =
        Vec::with_capacity(GRAPH_BIN_HEADER_LEN + nodes_bytes + edges_bytes + string_table.len());
    out.extend_from_slice(&GRAPH_BIN_MAGIC);
    out.extend_from_slice(&GRAPH_BIN_VERSION.to_le_bytes());
    out.extend_from_slice(&receipt_sha256);
    out.extend_from_slice(&u32::try_from(patched_nodes.len())?.to_le_bytes());
    out.extend_from_slice(&u32::try_from(edges.len())?.to_le_bytes());
    out.extend_from_slice(&strings_off.to_le_bytes());
    out.extend_from_slice(&strings_len.to_le_bytes());
    write_nodes_le(&patched_nodes, &mut out);
    for e in edges {
        out.extend_from_slice(&e.src.to_le_bytes());
        out.extend_from_slice(&e.dst.to_le_bytes());
    }
    out.extend_from_slice(&string_table);
    Ok(out)
}

fn build_patched_nodes_and_strings(
    nodes: &[NodeGpu],
    labels: &[String],
) -> Result<(Vec<NodeGpu>, Vec<u8>)> {
    let mut string_table = Vec::new();
    let mut patched_nodes = Vec::with_capacity(nodes.len());
    for (node, label) in nodes.iter().zip(labels.iter()) {
        if !node.pos.iter().all(|c| c.is_finite()) {
            bail!("non-finite 3D coordinate in NodeGpu");
        }
        let off = u32::try_from(string_table.len())?;
        let bytes = label.as_bytes();
        let len = u32::try_from(bytes.len())?;
        string_table.extend_from_slice(bytes);
        patched_nodes.push(NodeGpu {
            label_off: off,
            label_len: len,
            ..*node
        });
    }
    Ok((patched_nodes, string_table))
}

fn write_nodes_le(nodes: &[NodeGpu], out: &mut Vec<u8>) {
    for n in nodes {
        for c in n.pos {
            out.extend_from_slice(&c.to_le_bytes());
        }
        out.extend_from_slice(&n.pagerank.to_le_bytes());
        out.extend_from_slice(&n.packed_meta.to_le_bytes());
        out.extend_from_slice(&n.churn_u16_complexity_u16.to_le_bytes());
        out.extend_from_slice(&n.label_off.to_le_bytes());
        out.extend_from_slice(&n.label_len.to_le_bytes());
    }
}

/// Bounds-checked decoder for `PMATGR3D` v1 buffers (never panics on corrupt input).
pub fn decode_graph_bin(buf: &[u8]) -> Result<DecodedGraph3d> {
    let hdr = parse_graph_header(buf)?;
    let str_slice = &buf[hdr.strings_off..hdr.strings_end];
    let (nodes, labels) = decode_nodes_section(buf, hdr.node_count, str_slice)?;
    let edges = decode_edges_section(buf, hdr.nodes_end, hdr.edge_count, hdr.node_count)?;
    Ok(DecodedGraph3d {
        receipt_sha256: hdr.sha,
        nodes,
        edges,
        labels,
    })
}

struct GraphBinHeader {
    sha: [u8; 32],
    node_count: usize,
    edge_count: usize,
    nodes_end: usize,
    strings_off: usize,
    strings_end: usize,
}

fn parse_graph_header(buf: &[u8]) -> Result<GraphBinHeader> {
    if buf.len() < GRAPH_BIN_HEADER_LEN || buf[..8] != GRAPH_BIN_MAGIC {
        bail!("invalid or truncated PMATGR3D header");
    }
    let version = read_u32(buf, 8)?;
    if version != GRAPH_BIN_VERSION {
        bail!("unsupported PMATGR3D version {version}");
    }
    let mut sha = [0u8; 32];
    sha.copy_from_slice(&buf[12..44]);
    let node_count = read_u32(buf, 44)? as usize;
    let edge_count = read_u32(buf, 48)? as usize;
    let strings_off = read_u32(buf, 52)? as usize;
    let strings_len = read_u32(buf, 56)? as usize;
    let nodes_end = checked_section_end(GRAPH_BIN_HEADER_LEN, node_count, 32)?;
    let edges_end = checked_section_end(nodes_end, edge_count, 8)?;
    let strings_end = strings_off
        .checked_add(strings_len)
        .ok_or_else(|| anyhow::anyhow!("overflow"))?;
    if edges_end > buf.len() || strings_off != edges_end || strings_end != buf.len() {
        bail!("PMATGR3D section bounds mismatch or trailing bytes present");
    }
    Ok(GraphBinHeader {
        sha,
        node_count,
        edge_count,
        nodes_end,
        strings_off,
        strings_end,
    })
}

fn checked_section_end(start: usize, count: usize, stride: usize) -> Result<usize> {
    let bytes = count
        .checked_mul(stride)
        .ok_or_else(|| anyhow::anyhow!("section size overflow"))?;
    start
        .checked_add(bytes)
        .ok_or_else(|| anyhow::anyhow!("section end overflow"))
}

fn decode_nodes_section(
    buf: &[u8],
    node_count: usize,
    str_slice: &[u8],
) -> Result<(Vec<NodeGpu>, Vec<String>)> {
    let mut nodes = Vec::with_capacity(node_count);
    let mut labels = Vec::with_capacity(node_count);
    for i in 0..node_count {
        let (node, label) = decode_single_node(buf, GRAPH_BIN_HEADER_LEN + i * 32, str_slice)?;
        nodes.push(node);
        labels.push(label);
    }
    Ok((nodes, labels))
}

fn decode_single_node(buf: &[u8], base: usize, str_slice: &[u8]) -> Result<(NodeGpu, String)> {
    let node = NodeGpu {
        pos: [
            read_f32(buf, base)?,
            read_f32(buf, base + 4)?,
            read_f32(buf, base + 8)?,
        ],
        pagerank: read_f32(buf, base + 12)?,
        packed_meta: read_u32(buf, base + 16)?,
        churn_u16_complexity_u16: read_u32(buf, base + 20)?,
        label_off: read_u32(buf, base + 24)?,
        label_len: read_u32(buf, base + 28)?,
    };
    if !node.pos.iter().all(|c| c.is_finite()) || !node.pagerank.is_finite() {
        bail!("PMATGR3D contains non-finite float");
    }
    let lo = node.label_off as usize;
    let le = lo
        .checked_add(node.label_len as usize)
        .filter(|&end| end <= str_slice.len())
        .ok_or_else(|| anyhow::anyhow!("PMATGR3D label offset out of bounds"))?;
    let label = std::str::from_utf8(&str_slice[lo..le])?.to_string();
    Ok((node, label))
}

fn decode_edges_section(
    buf: &[u8],
    nodes_end: usize,
    edge_count: usize,
    node_count: usize,
) -> Result<Vec<EdgeGpu>> {
    let mut edges = Vec::with_capacity(edge_count);
    for i in 0..edge_count {
        let base = nodes_end + i * 8;
        let src = read_u32(buf, base)?;
        let dst = read_u32(buf, base + 4)?;
        if (src as usize) >= node_count || (dst as usize) >= node_count {
            bail!("PMATGR3D edge endpoint out of bounds: ({src}, {dst}) >= {node_count}");
        }
        edges.push(EdgeGpu { src, dst });
    }
    Ok(edges)
}

fn read_u32(buf: &[u8], off: usize) -> Result<u32> {
    let slice = buf
        .get(off..off + 4)
        .ok_or_else(|| anyhow::anyhow!("unexpected EOF reading u32"))?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_f32(buf: &[u8], off: usize) -> Result<f32> {
    Ok(f32::from_bits(read_u32(buf, off)?))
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
    let mut out = String::new();
    for ch in s.chars().take(max_chars) {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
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

        // Truncated buffers must fail cleanly, never panic.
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
