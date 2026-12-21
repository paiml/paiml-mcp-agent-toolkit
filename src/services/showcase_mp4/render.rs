//! 3D software rasterizer (camera, lit spheres, anti-aliased edges) for `showcase_mp4` (#2663).

use super::hud::draw_hud_overlays;
use super::{TourFrameState, TOUR_HEIGHT, TOUR_WIDTH};
use crate::services::showcase_graph_bin::{EdgeGpu, NodeGpu};
use crate::services::showcase_graph_metrics::CodebaseGraph3d;

/// Build the warm obsidian `#0a0a0a` studio backdrop with subtle radial depth.
pub(crate) fn build_studio_backdrop() -> Vec<u8> {
    let mut bg = vec![0u8; TOUR_WIDTH * TOUR_HEIGHT * 4];
    let cx = TOUR_WIDTH as f32 * 0.5;
    let cy = TOUR_HEIGHT as f32 * 0.5;
    let max_d = (cx * cx + cy * cy).sqrt();
    for y in 0..TOUR_HEIGHT {
        let dy = y as f32 - cy;
        for x in 0..TOUR_WIDTH {
            let dx = x as f32 - cx;
            let t = ((dx * dx + dy * dy).sqrt() / max_d).clamp(0.0, 1.0);
            let glow = (1.0 - t).powf(2.4);
            let v = (10.0 + glow * 8.0) as u8;
            let off = (y * TOUR_WIDTH + x) * 4;
            bg[off] = v;
            bg[off + 1] = v;
            bg[off + 2] = v.saturating_add((glow * 3.0) as u8);
            bg[off + 3] = 0xff;
        }
    }
    bg
}

/// Render a single 1920x1080 RGBA frame of the 3D codebase tour.
pub(crate) fn render_actionable_frame(
    rgba: &mut [u8],
    backdrop: &[u8],
    graph: &CodebaseGraph3d,
    state: &TourFrameState,
    frame: u32,
    total_frames: u32,
    use_ttf: bool,
) {
    rgba.copy_from_slice(backdrop);
    let cam = TourCamera::from_state(state);
    let projected = project_visible_nodes(&graph.nodes_gpu, state, &cam);
    draw_tour_edges(rgba, &graph.nodes_gpu, &graph.edges_gpu, state, &cam);
    draw_tour_spheres(rgba, &projected, state.highlight_idx);
    draw_hud_overlays(rgba, graph, state, frame, total_frames, use_ttf);
}

/// Okabe-Ito WCAG >= 7:1 scientific color palette for TDG grades.
pub(crate) fn tdg_risk_rgb(tdg_ascii: u8) -> [u8; 3] {
    match tdg_ascii {
        b'A' => [0x56, 0xB4, 0xE9],
        b'B' => [0x34, 0xD3, 0x99],
        b'C' => [0xF0, 0xE4, 0x42],
        b'D' => [0xFF, 0xB0, 0x00],
        _ => [0xFF, 0x8C, 0x69],
    }
}

pub(crate) struct TourCamera {
    eye: [f32; 3],
    right: [f32; 3],
    up: [f32; 3],
    fwd: [f32; 3],
}

impl TourCamera {
    pub(crate) fn from_state(s: &TourFrameState) -> Self {
        let cp = s.pitch.cos();
        let eye = [
            s.target[0] + s.distance * cp * s.yaw.sin(),
            s.target[1] + s.distance * s.pitch.sin(),
            s.target[2] + s.distance * cp * s.yaw.cos(),
        ];
        let fwd = norm3([
            s.target[0] - eye[0],
            s.target[1] - eye[1],
            s.target[2] - eye[2],
        ]);
        let right = norm3(cross3(fwd, [0.0, 1.0, 0.0]));
        let up = cross3(right, fwd);
        Self {
            eye,
            right,
            up,
            fwd,
        }
    }

    pub(crate) fn project(&self, p: [f32; 3]) -> Option<(f32, f32, f32)> {
        let rel = [p[0] - self.eye[0], p[1] - self.eye[1], p[2] - self.eye[2]];
        let z = dot3(rel, self.fwd);
        if z <= 0.1 || z >= 100.0 {
            return None;
        }
        let f = 1.0 / std::f32::consts::FRAC_PI_8.tan();
        let aspect = TOUR_WIDTH as f32 / TOUR_HEIGHT as f32;
        let sx = ((dot3(rel, self.right) * f / aspect) / z * 0.5 + 0.5) * TOUR_WIDTH as f32;
        let sy = (0.5 - (dot3(rel, self.up) * f) / z * 0.5) * TOUR_HEIGHT as f32;
        Some((sx, sy, z))
    }
}

fn project_visible_nodes(
    nodes: &[NodeGpu],
    state: &TourFrameState,
    cam: &TourCamera,
) -> Vec<(f32, f32, f32, f32, usize, u8)> {
    let mut items = Vec::with_capacity(nodes.len());
    for (idx, n) in nodes.iter().enumerate() {
        let tdg = (n.packed_meta & 0xff) as u8;
        if n.pagerank < state.min_pagerank || tdg < state.min_tdg_ascii {
            continue;
        }
        if let Some((sx, sy, z)) = cam.project(n.pos) {
            let r_world = 0.055 * (0.75 + (n.pagerank * 1.6).clamp(0.0, 1.4));
            let r_px = ((r_world * TOUR_HEIGHT as f32 * 0.55) / z).clamp(3.5, 13.0);
            items.push((z, sx, sy, r_px, idx, tdg));
        }
    }
    items.sort_by(|a, b| b.0.total_cmp(&a.0));
    items
}

fn draw_tour_edges(
    rgba: &mut [u8],
    nodes: &[NodeGpu],
    edges: &[EdgeGpu],
    state: &TourFrameState,
    cam: &TourCamera,
) {
    for e in edges {
        let (Some(u), Some(v)) = (nodes.get(e.src as usize), nodes.get(e.dst as usize)) else {
            continue;
        };
        if u.pagerank < state.min_pagerank || v.pagerank < state.min_pagerank {
            continue;
        }
        let incident = state.highlight_idx == Some(e.src as usize)
            || state.highlight_idx == Some(e.dst as usize);
        let boost = if incident {
            [0xFF, 0xB0, 0x00]
        } else {
            [0x1C, 0x35, 0x46]
        };
        if let (Some((x0, y0, _)), Some((x1, y1, _))) = (cam.project(u.pos), cam.project(v.pos)) {
            draw_line_alpha(rgba, x0 as i32, y0 as i32, x1 as i32, y1 as i32, boost);
        }
    }
}

fn draw_line_alpha(rgba: &mut [u8], x0: i32, y0: i32, x1: i32, y1: i32, boost: [u8; 3]) {
    let steps = (x1 - x0).abs().max((y1 - y0).abs()).clamp(1, 2200);
    let dx = (x1 - x0) as f32 / steps as f32;
    let dy = (y1 - y0) as f32 / steps as f32;
    for s in 0..=steps {
        let fx = x0 as f32 + dx * s as f32;
        let fy = y0 as f32 + dy * s as f32;
        let (ix, iy) = (fx.floor() as i32, fy.floor() as i32);
        let (tx, ty) = (fx - ix as f32, fy - iy as f32);
        blend_pixel_add(rgba, ix, iy, boost, (1.0 - tx) * (1.0 - ty));
        blend_pixel_add(rgba, ix + 1, iy, boost, tx * (1.0 - ty));
        blend_pixel_add(rgba, ix, iy + 1, boost, (1.0 - tx) * ty);
        blend_pixel_add(rgba, ix + 1, iy + 1, boost, tx * ty);
    }
}

fn blend_pixel_add(rgba: &mut [u8], x: i32, y: i32, boost: [u8; 3], w: f32) {
    if x < 0 || x >= TOUR_WIDTH as i32 || y < 0 || y >= TOUR_HEIGHT as i32 {
        return;
    }
    let off = (y as usize * TOUR_WIDTH + x as usize) * 4;
    rgba[off] = rgba[off].saturating_add((f32::from(boost[0]) * w) as u8);
    rgba[off + 1] = rgba[off + 1].saturating_add((f32::from(boost[1]) * w) as u8);
    rgba[off + 2] = rgba[off + 2].saturating_add((f32::from(boost[2]) * w) as u8);
}

fn draw_tour_spheres(
    rgba: &mut [u8],
    projected: &[(f32, f32, f32, f32, usize, u8)],
    highlight_idx: Option<usize>,
) {
    for &(_, cx, cy, r_px, idx, tdg) in projected {
        let is_hl = highlight_idx == Some(idx);
        let rgb = if is_hl {
            [0xFF, 0xB0, 0x00]
        } else {
            tdg_risk_rgb(tdg)
        };
        let radius = if is_hl { r_px * 1.5 } else { r_px };
        draw_shaded_disc(rgba, cx, cy, radius, rgb);
        if is_hl {
            draw_target_ring(rgba, cx, cy, radius + 7.0, [0xFF, 0xB0, 0x00]);
        }
    }
}

fn draw_target_ring(rgba: &mut [u8], cx: f32, cy: f32, r: f32, rgb: [u8; 3]) {
    let min_x = ((cx - r - 2.0).floor() as i32).max(0);
    let max_x = ((cx + r + 2.0).ceil() as i32).min(TOUR_WIDTH as i32 - 1);
    let min_y = ((cy - r - 2.0).floor() as i32).max(0);
    let max_y = ((cy + r + 2.0).ceil() as i32).min(TOUR_HEIGHT as i32 - 1);
    for y in min_y..=max_y {
        let dy = y as f32 - cy;
        for x in min_x..=max_x {
            let ring_d = (((x as f32 - cx).hypot(dy)) - r).abs();
            if ring_d < 1.6 {
                let cov = (1.6 - ring_d) / 1.6;
                let off = (y as usize * TOUR_WIDTH + x as usize) * 4;
                for c in 0..3 {
                    rgba[off + c] =
                        (f32::from(rgb[c]) * cov + f32::from(rgba[off + c]) * (1.0 - cov)) as u8;
                }
            }
        }
    }
}

fn draw_shaded_disc(rgba: &mut [u8], cx: f32, cy: f32, r: f32, rgb: [u8; 3]) {
    let halo_r = r * 1.65;
    let min_x = ((cx - halo_r).floor() as i32).max(0);
    let max_x = ((cx + halo_r).ceil() as i32).min(TOUR_WIDTH as i32 - 1);
    let min_y = ((cy - halo_r).floor() as i32).max(0);
    let max_y = ((cy + halo_r).ceil() as i32).min(TOUR_HEIGHT as i32 - 1);
    let inv_r = 1.0 / r.max(1.0);
    for y in min_y..=max_y {
        let dy = y as f32 - cy;
        for x in min_x..=max_x {
            let dx = x as f32 - cx;
            let dist = dx.hypot(dy);
            let off = (y as usize * TOUR_WIDTH + x as usize) * 4;
            if dist <= r + 1.0 {
                let cov = (r + 0.75 - dist).clamp(0.0, 1.0);
                let (nx, ny) = ((dx * inv_r).clamp(-1.0, 1.0), (dy * inv_r).clamp(-1.0, 1.0));
                let nz = (1.0 - nx * nx - ny * ny).max(0.0).sqrt();
                let diff = (nx * -0.35 + ny * -0.45 + nz * 0.82).clamp(0.0, 1.0);
                let (spec, lit, inv_c) = (diff.powf(12.0) * 0.55, 0.28 + 0.72 * diff, 1.0 - cov);
                for c in 0..3 {
                    let s = (f32::from(rgb[c]) * lit + 255.0 * spec).min(255.0);
                    rgba[off + c] = (s * cov + f32::from(rgba[off + c]) * inv_c) as u8;
                }
            } else if dist < halo_r {
                let falloff = (1.0 - (dist - r) / (halo_r - r)).powf(2.2) * 0.28;
                for c in 0..3 {
                    rgba[off + c] =
                        rgba[off + c].saturating_add((f32::from(rgb[c]) * falloff) as u8);
                }
            }
        }
    }
}

pub(crate) fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm3(v: [f32; 3]) -> [f32; 3] {
    let len = dot3(v, v).sqrt().max(1e-6);
    [v[0] / len, v[1] / len, v[2] / len]
}
