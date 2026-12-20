//! Deterministic 1080p 60fps 60-second MP4 Repo-Tour Exporter (`#2632`).
//!
//! Modeled on `interactive.paiml.com` (`crates/mp4-export-web`: `cadence.rs`,
//! `framing.rs`, `watermark.rs`): renders 3,600 exact virtual-clock frames
//! (`t = k / 60.0`) across 6 scripted 10-second chapters (`Overview 360°`,
//! `Top PageRank Hub`, `Louvain Communities`, `TDG Quality Floor`,
//! `PageRank Spine`, `Pull-Back Finale & Receipt`) with a corner PAIML
//! watermark pill and pipes raw RGBA frames into `ffmpeg` (`libx264`,
//! `yuv420p`, High L4.2, `bt709`, GOP 120, `+faststart`).

use super::showcase_graph_bin::{EdgeGpu, NodeGpu};
use anyhow::{bail, Context, Result};
use std::f32::consts::TAU;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

pub const TOUR_WIDTH: usize = 1920;
pub const TOUR_HEIGHT: usize = 1080;
pub const TOUR_FPS: u32 = 60;
pub const TOUR_DURATION_SECS: u32 = 60;
pub const TOUR_TOTAL_FRAMES: u32 = TOUR_FPS * TOUR_DURATION_SECS;

const PALETTE: [[u8; 3]; 6] = [
    [0x38, 0xbd, 0xf8], // cyan
    [0x34, 0xd3, 0x99], // emerald
    [0xf5, 0x9e, 0x0b], // amber
    [0xa7, 0x8b, 0xfa], // violet
    [0xf4, 0x72, 0xb6], // pink
    [0xfb, 0x71, 0x85], // rose
];

/// Deterministic virtual-clock tour camera & filter state for frame `k` of `total`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TourFrameState {
    pub chapter: u8,
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub target: [f32; 3],
    pub min_pagerank: f32,
    pub max_tdg_ascii: u8,
    pub highlight_idx: Option<usize>,
}

/// Pure-function 6-chapter choreography (`t = frame / total`).
#[must_use]
pub fn compute_tour_state(
    frame: u32,
    total_frames: u32,
    top_hub_idx: usize,
    top_hub_pos: [f32; 3],
    max_pagerank: f32,
) -> TourFrameState {
    let denom = total_frames.max(1) as f32;
    let progress = (frame as f32 / denom).clamp(0.0, 1.0);
    let chapter = ((progress * 6.0).floor() as u8).min(5) + 1;
    let local = (progress * 6.0 - f32::from(chapter - 1)).clamp(0.0, 1.0);
    let smooth = local * local * (3.0 - 2.0 * local);

    match chapter {
        1 => TourFrameState {
            chapter,
            yaw: local * TAU,
            pitch: 0.30 + 0.15 * (local * TAU).sin(),
            distance: 4.4,
            target: [0.0, 0.0, 0.0],
            min_pagerank: 0.0,
            max_tdg_ascii: b'F',
            highlight_idx: None,
        },
        2 => TourFrameState {
            chapter,
            yaw: 0.5 + local * 1.6,
            pitch: 0.25,
            distance: 4.4 - smooth * 2.4,
            target: lerp3([0.0, 0.0, 0.0], top_hub_pos, smooth),
            min_pagerank: 0.0,
            max_tdg_ascii: b'F',
            highlight_idx: Some(top_hub_idx),
        },
        3 => TourFrameState {
            chapter,
            yaw: 2.1 + local * TAU * 0.75,
            pitch: 0.45 * (local * TAU).cos(),
            distance: 3.1,
            target: lerp3(top_hub_pos, [0.0, 0.0, 0.0], smooth),
            min_pagerank: 0.0,
            max_tdg_ascii: b'F',
            highlight_idx: None,
        },
        4 => TourFrameState {
            chapter,
            yaw: 0.8 + local * TAU * 0.5,
            pitch: 0.35,
            distance: 3.8,
            target: [0.0, 0.0, 0.0],
            min_pagerank: 0.0,
            max_tdg_ascii: b'F'.saturating_sub((local * 5.0).round() as u8).max(b'A'),
            highlight_idx: None,
        },
        5 => TourFrameState {
            chapter,
            yaw: 3.9 + local * TAU * 0.5,
            pitch: 0.28,
            distance: 3.6,
            target: [0.0, 0.0, 0.0],
            min_pagerank: local * max_pagerank * 0.65,
            max_tdg_ascii: b'F',
            highlight_idx: Some(top_hub_idx),
        },
        _ => TourFrameState {
            chapter: 6,
            yaw: local * TAU * 0.5,
            pitch: 0.32,
            distance: 3.6 + smooth * 1.1,
            target: [0.0, 0.0, 0.0],
            min_pagerank: 0.0,
            max_tdg_ascii: b'F',
            highlight_idx: None,
        },
    }
}

/// Export a guaranteed 1920x1080 60fps 60-second H.264/AVC MP4 repo tour via `ffmpeg`.
pub fn export_repo_tour_mp4(
    out_mp4: &Path,
    nodes: &[NodeGpu],
    edges: &[EdgeGpu],
    total_frames: u32,
) -> Result<()> {
    if let Some(parent) = out_mp4.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }

    let (top_idx, top_pos, max_pr) = find_top_pagerank_hub(nodes);
    let mut child = spawn_ffmpeg_1080p60(out_mp4)?;
    let mut stdin = child
        .stdin
        .take()
        .context("failed to open ffmpeg stdin pipe")?;

    let mut rgba = vec![0u8; TOUR_WIDTH * TOUR_HEIGHT * 4];
    for frame in 0..total_frames {
        let state = compute_tour_state(frame, total_frames, top_idx, top_pos, max_pr);
        render_tour_frame_rgba(&mut rgba, nodes, edges, &state, frame, total_frames);
        stdin.write_all(&rgba)?;
    }
    drop(stdin);

    let status = child.wait()?;
    if !status.success() {
        bail!("ffmpeg exited with status {:?}", status.code());
    }
    Ok(())
}

fn spawn_ffmpeg_1080p60(out_mp4: &Path) -> Result<std::process::Child> {
    Command::new("ffmpeg")
        .args([
            "-y",
            "-loglevel",
            "error",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-s",
            "1920x1080",
            "-r",
            "60",
            "-i",
            "-",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "20",
            "-pix_fmt",
            "yuv420p",
            "-profile:v",
            "high",
            "-level:v",
            "4.2",
            "-colorspace",
            "bt709",
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
            "-color_range",
            "tv",
            "-g",
            "120",
            "-movflags",
            "+faststart",
        ])
        .arg(out_mp4)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn()
        .context("ffmpeg_absent: install ffmpeg to export 1080p60 MP4 tours")
}

fn find_top_pagerank_hub(nodes: &[NodeGpu]) -> (usize, [f32; 3], f32) {
    let mut best_idx = 0usize;
    let mut best_pr = 0.0_f32;
    let mut best_pos = [0.0_f32; 3];
    for (i, n) in nodes.iter().enumerate() {
        if n.pagerank > best_pr {
            best_pr = n.pagerank;
            best_idx = i;
            best_pos = n.pos;
        }
    }
    (best_idx, best_pos, best_pr.max(0.001))
}

fn render_tour_frame_rgba(
    rgba: &mut [u8],
    nodes: &[NodeGpu],
    edges: &[EdgeGpu],
    state: &TourFrameState,
    frame: u32,
    total_frames: u32,
) {
    clear_slate_background(rgba);
    let cam = TourCamera::from_state(state);
    let projected = project_visible_nodes(nodes, state, &cam);
    draw_tour_edges(rgba, nodes, edges, state, &cam);
    draw_tour_spheres(rgba, &projected, state.highlight_idx);
    draw_progress_and_watermark(rgba, state.chapter, frame, total_frames);
}

fn clear_slate_background(rgba: &mut [u8]) {
    let (pixels, _) = rgba.as_chunks_mut::<4>();
    for px in pixels {
        *px = [0x02, 0x06, 0x17, 0xff];
    }
}

struct TourCamera {
    eye: [f32; 3],
    right: [f32; 3],
    up: [f32; 3],
    fwd: [f32; 3],
}

impl TourCamera {
    fn from_state(s: &TourFrameState) -> Self {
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

    fn project(&self, p: [f32; 3]) -> Option<(f32, f32, f32)> {
        let rel = [p[0] - self.eye[0], p[1] - self.eye[1], p[2] - self.eye[2]];
        let z = dot3(rel, self.fwd);
        if z <= 0.1 || z >= 100.0 {
            return None;
        }
        let f = 1.0 / (std::f32::consts::FRAC_PI_8).tan();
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
) -> Vec<(f32, f32, f32, f32, usize, u16)> {
    let mut items = Vec::with_capacity(nodes.len());
    for (idx, n) in nodes.iter().enumerate() {
        let tdg = (n.packed_meta & 0xff) as u8;
        if n.pagerank < state.min_pagerank || tdg > state.max_tdg_ascii {
            continue;
        }
        if let Some((sx, sy, z)) = cam.project(n.pos) {
            let r_world = 0.14 * (0.75 + (n.pagerank * 2.0).clamp(0.0, 1.5));
            let r_px = ((r_world * TOUR_HEIGHT as f32 * 0.55) / z).clamp(4.0, 42.0);
            let cid = ((n.packed_meta >> 8) & 0xffff) as u16;
            items.push((z, sx, sy, r_px, idx, cid));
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
        draw_single_tour_edge(rgba, nodes, e, state.min_pagerank, cam);
    }
}

fn draw_single_tour_edge(
    rgba: &mut [u8],
    nodes: &[NodeGpu],
    e: &EdgeGpu,
    min_pr: f32,
    cam: &TourCamera,
) {
    let (Some(u), Some(v)) = (nodes.get(e.src as usize), nodes.get(e.dst as usize)) else {
        return;
    };
    if u.pagerank < min_pr || v.pagerank < min_pr {
        return;
    }
    if let (Some((x0, y0, _)), Some((x1, y1, _))) = (cam.project(u.pos), cam.project(v.pos)) {
        draw_line_alpha(rgba, x0 as i32, y0 as i32, x1 as i32, y1 as i32);
    }
}

fn draw_line_alpha(rgba: &mut [u8], x0: i32, y0: i32, x1: i32, y1: i32) {
    let dx = (x1 - x0).abs();
    let dy = (y1 - y0).abs();
    let steps = dx.max(dy).clamp(1, 2200);
    for s in 0..=steps {
        let x = x0 + ((x1 - x0) * s) / steps;
        let y = y0 + ((y1 - y0) * s) / steps;
        if x >= 0 && x < TOUR_WIDTH as i32 && y >= 0 && y < TOUR_HEIGHT as i32 {
            let off = (y as usize * TOUR_WIDTH + x as usize) * 4;
            rgba[off] = rgba[off].saturating_add(24);
            rgba[off + 1] = rgba[off + 1].saturating_add(72);
            rgba[off + 2] = rgba[off + 2].saturating_add(96);
        }
    }
}

fn draw_tour_spheres(
    rgba: &mut [u8],
    projected: &[(f32, f32, f32, f32, usize, u16)],
    highlight_idx: Option<usize>,
) {
    for &(_, cx, cy, r_px, idx, cid) in projected {
        let is_hl = highlight_idx == Some(idx);
        let base_rgb = if is_hl {
            [0xfd, 0xe0, 0x47]
        } else {
            PALETTE[(cid as usize) % PALETTE.len()]
        };
        let radius = if is_hl { r_px * 1.35 } else { r_px };
        draw_shaded_disc(rgba, cx, cy, radius, base_rgb);
    }
}

fn draw_shaded_disc(rgba: &mut [u8], cx: f32, cy: f32, r: f32, rgb: [u8; 3]) {
    let min_x = ((cx - r).floor() as i32).max(0);
    let max_x = ((cx + r).ceil() as i32).min(TOUR_WIDTH as i32 - 1);
    let min_y = ((cy - r).floor() as i32).max(0);
    let max_y = ((cy + r).ceil() as i32).min(TOUR_HEIGHT as i32 - 1);
    let r2 = (r * r).max(1.0);
    for y in min_y..=max_y {
        let dy = y as f32 - cy;
        for x in min_x..=max_x {
            let dx = x as f32 - cx;
            let d2 = dx * dx + dy * dy;
            if d2 <= r2 {
                let lit = 0.35 + 0.65 * (1.0 - d2 / r2).sqrt();
                let off = (y as usize * TOUR_WIDTH + x as usize) * 4;
                rgba[off] = (f32::from(rgb[0]) * lit) as u8;
                rgba[off + 1] = (f32::from(rgb[1]) * lit) as u8;
                rgba[off + 2] = (f32::from(rgb[2]) * lit) as u8;
            }
        }
    }
}

/// Draw crisp bottom chapter progress bar + top-right PAIML watermark pill.
fn draw_progress_and_watermark(rgba: &mut [u8], chapter: u8, frame: u32, total_frames: u32) {
    let fill_w =
        (((frame as usize + 1) * TOUR_WIDTH) / (total_frames.max(1) as usize)).min(TOUR_WIDTH);
    let ch_rgb = PALETTE[(chapter.saturating_sub(1) as usize) % PALETTE.len()];
    fill_rect_rgb(rgba, 0, TOUR_HEIGHT - 8, fill_w, TOUR_HEIGHT - 2, ch_rgb);
    fill_rect_rgb(
        rgba,
        TOUR_WIDTH - 204,
        24,
        TOUR_WIDTH - 24,
        60,
        [0x0f, 0x17, 0x2a],
    );
    fill_rect_rgb(
        rgba,
        TOUR_WIDTH - 204,
        24,
        TOUR_WIDTH - 24,
        26,
        [0x38, 0xbd, 0xf8],
    );
    fill_rect_rgb(
        rgba,
        TOUR_WIDTH - 204,
        58,
        TOUR_WIDTH - 24,
        60,
        [0x38, 0xbd, 0xf8],
    );
}

fn fill_rect_rgb(rgba: &mut [u8], x0: usize, y0: usize, x1: usize, y1: usize, rgb: [u8; 3]) {
    for y in y0..y1 {
        for x in x0..x1 {
            let off = (y * TOUR_WIDTH + x) * 4;
            rgba[off] = rgb[0];
            rgba[off + 1] = rgb[1];
            rgba[off + 2] = rgb[2];
        }
    }
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tour_state_determinism_and_six_chapters() {
        let s1 = compute_tour_state(900, TOUR_TOTAL_FRAMES, 2, [0.5, 0.2, -0.3], 0.4);
        let s2 = compute_tour_state(900, TOUR_TOTAL_FRAMES, 2, [0.5, 0.2, -0.3], 0.4);
        assert_eq!(s1, s2);
        assert_eq!(s1.chapter, 2);
        assert_eq!(s1.highlight_idx, Some(2));

        let chapters: Vec<u8> = [0, 600, 1200, 1800, 2400, 3000]
            .iter()
            .map(|&f| compute_tour_state(f, TOUR_TOTAL_FRAMES, 0, [0.0; 3], 0.5).chapter)
            .collect();
        assert_eq!(chapters, vec![1, 2, 3, 4, 5, 6]);
    }
}
