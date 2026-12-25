//! `pmat-showcase-wasm` — Zero-unsafe 3D WebGPU / WebGL2 / Canvas2D codebase graph explorer (#2632).
//!
//! Powered by the sovereign zero-dependency `aprender-present-scene3d` crate.

#![forbid(unsafe_code)]

#[cfg(target_arch = "wasm32")]
pub mod app;
pub mod models;
#[cfg(target_arch = "wasm32")]
pub mod render_dom;
pub mod widgets;

#[cfg(target_arch = "wasm32")]
pub use app::mount_showcase;

pub use presentar_scene3d as scene3d;
pub use presentar_scene3d::RenderTier;

use presentar_scene3d::{
    decode_pmatgr3d, next_tier, node_sphere_radius, raycast_node, Camera3D, LogRing, Node3d,
    TierFailure, WGSL_EDGE_SHADER, WGSL_SPHERE_SHADER,
};
use wasm_bindgen::prelude::*;

/// Interactive 3D codebase graph controller exported to the generated WASM loader.
#[wasm_bindgen]
pub struct ShowcaseExplorer3d {
    camera: Camera3D,
    nodes: Vec<Node3d>,
    edges: Vec<(u32, u32)>,
    tier: RenderTier,
    min_pagerank: f32,
    min_tdg_grade: u8,
    selected_node: Option<usize>,
    logs: LogRing,
}

#[wasm_bindgen]
impl ShowcaseExplorer3d {
    /// Construct a new explorer with a default camera and empty scene.
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new(initial_tier: &str) -> Self {
        let tier = match initial_tier {
            "webgpu" => RenderTier::WebGpu,
            "webgl2" => RenderTier::WebGl2,
            "canvas2d" => RenderTier::Canvas2d,
            _ => RenderTier::StaticSvg,
        };
        let mut logs = LogRing::new();
        logs.push(
            0,
            "info",
            "init",
            format!("initialized tier={}", tier.as_str()),
        );
        Self {
            camera: Camera3D::default(),
            nodes: Vec::new(),
            edges: Vec::new(),
            tier,
            min_pagerank: 0.0,
            min_tdg_grade: b'F',
            selected_node: None,
            logs,
        }
    }

    /// Return active rendering tier (`"webgpu"`, `"webgl2"`, `"canvas2d"`, or `"svg"`).
    #[must_use]
    pub fn active_tier(&self) -> String {
        self.tier.as_str().to_string()
    }

    /// Return the embedded WGSL 3D SDF sphere shader source.
    #[must_use]
    pub fn wgsl_sphere_shader() -> String {
        WGSL_SPHERE_SHADER.to_string()
    }

    /// Return the embedded WGSL 3D edge shader source.
    #[must_use]
    pub fn wgsl_edge_shader() -> String {
        WGSL_EDGE_SHADER.to_string()
    }

    /// Return column-major 16-float `view_proj` matrix for WebGPU/WebGL2 uniforms.
    #[must_use]
    pub fn view_proj_flat(&self, aspect: f32) -> Vec<f32> {
        let m = self.camera.view_proj(aspect);
        let mut out = Vec::with_capacity(16);
        for col in m {
            out.extend_from_slice(&col);
        }
        out
    }

    /// Return `[right.x, right.y, right.z, up.x, up.y, up.z]` for GPU billboard uniforms.
    #[must_use]
    pub fn camera_right_up(&self) -> Vec<f32> {
        let (r, u, _) = self.camera.basis();
        vec![r[0], r[1], r[2], u[0], u[1], u[2]]
    }

    /// Project visible 3D nodes to 2D screen space, painter-sorted back-to-front for Canvas2D.
    /// Packed stride-7 floats: `[sx, sy, depth, radius_px, community_id, is_selected, node_idx]`.
    #[must_use]
    pub fn project_nodes_2d(&self, width: f32, height: f32) -> Vec<f32> {
        let mut items: Vec<(f32, [f32; 7])> = Vec::new();
        for (idx, n) in self.nodes.iter().enumerate() {
            if n.pagerank < self.min_pagerank || n.tdg_grade > self.min_tdg_grade {
                continue;
            }
            if let Some([sx, sy, depth]) = self.camera.project(n.pos, width, height) {
                let r_world = node_sphere_radius(0.14, n.pagerank);
                let r_px = ((r_world * height * 0.55) / depth.max(0.2)).clamp(3.0, 26.0);
                let sel = if self.selected_node == Some(idx) {
                    1.0
                } else {
                    0.0
                };
                items.push((
                    depth,
                    [
                        sx,
                        sy,
                        depth,
                        r_px,
                        f32::from(n.community_id),
                        sel,
                        idx as f32,
                    ],
                ));
            }
        }
        items.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut out = Vec::with_capacity(items.len() * 7);
        for (_, rec) in items {
            out.extend_from_slice(&rec);
        }
        out
    }

    /// Project visible 3D edges to 2D screen segments `[x1, y1, x2, y2, ...]` for Canvas2D.
    #[must_use]
    pub fn project_edges_2d(&self, width: f32, height: f32) -> Vec<f32> {
        let mut out = Vec::new();
        for &(u, v) in &self.edges {
            let (Some(nu), Some(nv)) = (self.nodes.get(u as usize), self.nodes.get(v as usize))
            else {
                continue;
            };
            if nu.pagerank < self.min_pagerank
                || nu.tdg_grade > self.min_tdg_grade
                || nv.pagerank < self.min_pagerank
                || nv.tdg_grade > self.min_tdg_grade
            {
                continue;
            }
            if let (Some([x1, y1, _]), Some([x2, y2, _])) = (
                self.camera.project(nu.pos, width, height),
                self.camera.project(nv.pos, width, height),
            ) {
                out.extend_from_slice(&[x1, y1, x2, y2]);
            }
        }
        out
    }

    /// Human-readable inspector string for a selected node index.
    #[must_use]
    pub fn node_summary(&self, idx: usize) -> String {
        self.nodes.get(idx).map_or_else(
            || "No node selected".to_string(),
            |n| {
                format!(
                    "{} | Grade: {} | PageRank: {:.4} | Community: {} | Pos3D: ({:.2}, {:.2}, {:.2})",
                    n.label,
                    n.tdg_grade as char,
                    n.pagerank,
                    n.community_id,
                    n.pos[0],
                    n.pos[1],
                    n.pos[2]
                )
            },
        )
    }

    /// Handle GPU `device.lost` via monotone `next_tier` (`WebGpu -> WebGl2 -> Canvas2d -> StaticSvg`).
    pub fn on_device_lost(&mut self, ts_ms: u64, reason: &str) {
        let (next, code) = next_tier(self.tier, TierFailure::DeviceLost);
        self.tier = next;
        self.logs.push(
            ts_ms,
            "warn",
            "gpu",
            format!("device.lost ({reason}); {code} -> {}", self.tier.as_str()),
        );
    }

    /// Orbit the 3D camera.
    pub fn orbit(&mut self, delta_yaw: f32, delta_pitch: f32, ts_ms: u64) {
        self.camera.orbit(delta_yaw, delta_pitch);
        self.logs.push(ts_ms, "debug", "camera", "orbit");
    }

    /// Pan the 3D camera.
    pub fn pan(&mut self, dx: f32, dy: f32, ts_ms: u64) {
        self.camera.pan(dx, dy);
        self.logs.push(ts_ms, "debug", "camera", "pan");
    }

    /// Zoom the 3D camera.
    pub fn zoom(&mut self, factor: f32, ts_ms: u64) {
        self.camera.zoom(factor);
        self.logs.push(ts_ms, "debug", "camera", "zoom");
    }

    /// Reset 3D camera to default orbit view.
    pub fn reset_camera(&mut self, ts_ms: u64) {
        self.camera.reset();
        self.logs.push(ts_ms, "info", "camera", "reset");
    }

    /// Update the PageRank threshold slider.
    pub fn set_min_pagerank(&mut self, value: f32, ts_ms: u64) {
        self.min_pagerank = value.clamp(0.0, 1.0);
        self.logs.push(
            ts_ms,
            "info",
            "filter",
            format!("min_pagerank={:.3}", self.min_pagerank),
        );
    }

    /// Update the TDG grade floor slider (`A`=65 .. `F`=70).
    pub fn set_min_tdg_grade(&mut self, grade_ascii: u8, ts_ms: u64) {
        self.min_tdg_grade = grade_ascii.clamp(b'A', b'F');
        self.logs.push(
            ts_ms,
            "info",
            "filter",
            format!("min_tdg_grade={}", self.min_tdg_grade as char),
        );
    }

    /// Load a `PMATGR3D` v1 binary buffer (`graph.pmat-graph.bin`) with strict bounds checking.
    pub fn load_graph_bin(&mut self, buf: &[u8], ts_ms: u64) -> Result<usize, JsValue> {
        self.load_graph_bin_native(buf, ts_ms)
            .map_err(|e| JsValue::from_str(&e))
    }

    /// Native (non-JS) `PMATGR3D` loader backed by `aprender-present-scene3d::decode_pmatgr3d`.
    pub fn load_graph_bin_native(&mut self, buf: &[u8], ts_ms: u64) -> Result<usize, String> {
        let decoded = decode_pmatgr3d(buf).map_err(|e| e.to_string())?;
        let count = decoded.nodes.len();
        self.nodes = decoded
            .nodes
            .into_iter()
            .zip(decoded.labels)
            .map(|(n, label)| {
                Node3d::new(
                    n.pos,
                    n.pagerank,
                    (n.packed_meta & 0xff) as u8,
                    ((n.packed_meta >> 8) & 0xffff) as u16,
                    label,
                )
            })
            .collect();
        self.edges = decoded.edges.into_iter().map(|e| (e.src, e.dst)).collect();
        self.selected_node = None;
        self.logs.push(
            ts_ms,
            "info",
            "loader",
            format!("loaded PMATGR3D: {count} nodes, {} edges", self.edges.len()),
        );
        Ok(count)
    }

    /// Pick a 3D node via shared CPU ray-sphere hit-testing (returns `-1` if none).
    pub fn pick_node(&mut self, sx: f32, sy: f32, width: f32, height: f32, ts_ms: u64) -> i32 {
        let hit = raycast_node(&self.camera, sx, sy, width, height, &self.nodes, 0.18);
        self.selected_node = hit;
        if let Some(idx) = hit {
            self.logs.push(
                ts_ms,
                "info",
                "pick",
                format!("selected node {idx}: {}", self.nodes[idx].label),
            );
            idx as i32
        } else {
            -1
        }
    }

    /// Count currently visible nodes under active TDG + PageRank filters.
    #[must_use]
    pub fn visible_node_count(&self) -> usize {
        self.nodes
            .iter()
            .filter(|n| n.pagerank >= self.min_pagerank && n.tdg_grade <= self.min_tdg_grade)
            .count()
    }

    /// Export the 1,024-entry instrumentation log ring buffer as JSON.
    #[must_use]
    pub fn export_logs_json(&self) -> String {
        self.logs.export_json()
    }
}
