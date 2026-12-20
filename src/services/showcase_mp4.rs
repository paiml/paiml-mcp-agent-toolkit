//! Deterministic 1080p 60fps 60-second Actionable MP4 Repo-Tour Exporter (`#2632`).
//!
//! Renders 3,600 exact virtual-clock frames (`t = k / 60.0`) with:
//! - Real codebase import edges, real TDG risk coloring (`A`=emerald, `B`=cyan, `C`=amber, `D/F`=crimson)
//! - Floating 3D labels on top-8 debt hotspots / hubs
//! - Top-left Repo & Chapter HUD + live counts (`FILES`, `EDGES`, `DEBT HOTSPOTS`)
//! - Bottom-left Actionable Fix Card (`HOTSPOT`, `TDG / LOC / CYC / CALLERS`, exact `pmat` command)
//! - Top-right `PAIML | PMAT` watermark pill + chapter progress bar

use super::showcase_font::draw_text_rgba;
use super::showcase_graph_bin::{EdgeGpu, NodeGpu};
use super::showcase_graph_metrics::{CodebaseGraph3d, NodeInsight};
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

const CHAPTER_TITLES: [&str; 6] = [
    "1/6 OVERVIEW & TDG RISK MAP",
    "2/6 TOP RISK HOTSPOT FLY-TO",
    "3/6 BLAST RADIUS & CALLERS",
    "4/6 TDG QUALITY FLOOR SWEEP",
    "5/6 ARCHITECTURAL SPINE",
    "6/6 ACTION QUEUE & RECEIPT",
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
    pub min_tdg_ascii: u8,
    pub highlight_idx: Option<usize>,
}

fn tour_chapter_camera(
    chapter: u8,
    local: f32,
    smooth: f32,
    top_hub_pos: [f32; 3],
) -> (f32, f32, f32, [f32; 3]) {
    const ZERO: [f32; 3] = [0.0, 0.0, 0.0];
    let poses: [(f32, f32, f32, [f32; 3]); 6] = [
        (local * TAU, 0.30 + 0.14 * (local * TAU).sin(), 4.3, ZERO),
        (
            0.5 + local * 1.6,
            0.25,
            4.3 - smooth * 2.3,
            lerp3(ZERO, top_hub_pos, smooth),
        ),
        (
            2.1 + local * TAU * 0.75,
            0.42 * (local * TAU).cos(),
            3.0,
            lerp3(top_hub_pos, ZERO, smooth),
        ),
        (0.8 + local * TAU * 0.5, 0.35, 3.7, ZERO),
        (3.9 + local * TAU * 0.5, 0.28, 3.5, ZERO),
        (local * TAU * 0.5, 0.32, 3.5 + smooth * 1.1, ZERO),
    ];
    poses[usize::from(chapter.saturating_sub(1)).min(5)]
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
    let progress = (frame as f32 / total_frames.max(1) as f32).clamp(0.0, 1.0);
    let chapter = ((progress * 6.0).floor() as u8).min(5) + 1;
    let local = (progress * 6.0 - f32::from(chapter - 1)).clamp(0.0, 1.0);
    let smooth = local * local * (3.0 - 2.0 * local);
    let (yaw, pitch, distance, target) = tour_chapter_camera(chapter, local, smooth, top_hub_pos);
    let min_tdg_ascii = if chapter == 4 {
        (b'A' + (local * 3.0).round() as u8).min(b'D')
    } else {
        b'A'
    };
    let min_pagerank = if chapter == 5 {
        local * max_pagerank * 0.55
    } else {
        0.0
    };
    TourFrameState {
        chapter,
        yaw,
        pitch,
        distance,
        target,
        min_pagerank,
        min_tdg_ascii,
        highlight_idx: Some(top_hub_idx),
    }
}

/// Export an actionable 1920x1080 60fps 60-second H.264/AVC MP4 repo tour via `ffmpeg`.
pub fn export_actionable_tour_mp4(
    out_mp4: &Path,
    graph: &CodebaseGraph3d,
    total_frames: u32,
) -> Result<()> {
    if let Some(parent) = out_mp4.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }

    let focus_idx = graph.top_actions.first().copied().unwrap_or(0);
    let focus_pos = graph
        .nodes_insights
        .get(focus_idx)
        .map_or([0.0; 3], |n| n.pos);
    let max_pr = graph
        .nodes_gpu
        .iter()
        .map(|n| n.pagerank)
        .fold(0.0_f32, f32::max)
        .max(0.001);

    let tmp_mp4 = out_mp4.with_extension("tmp.mp4");
    let vf_graph = build_ffmpeg_vf_graph(graph, total_frames);
    let use_ttf = vf_graph.contains("drawtext=");
    let mut child = spawn_ffmpeg_1080p60(&tmp_mp4, &vf_graph)?;
    let mut stdin = child
        .stdin
        .take()
        .context("failed to open ffmpeg stdin pipe")?;

    let backdrop = build_studio_backdrop();
    let mut rgba = vec![0u8; TOUR_WIDTH * TOUR_HEIGHT * 4];
    for frame in 0..total_frames {
        let progress = (frame as f32 / total_frames.max(1) as f32).clamp(0.0, 1.0);
        let chapter_slot = ((progress * 6.0).floor() as usize).min(5);
        let ch_focus_idx = if graph.top_actions.is_empty() {
            focus_idx
        } else {
            graph.top_actions[chapter_slot % graph.top_actions.len()]
        };
        let ch_focus_pos = graph
            .nodes_insights
            .get(ch_focus_idx)
            .map_or(focus_pos, |n| n.pos);
        let state = compute_tour_state(frame, total_frames, ch_focus_idx, ch_focus_pos, max_pr);
        render_actionable_frame(
            &mut rgba,
            &backdrop,
            graph,
            &state,
            frame,
            total_frames,
            use_ttf,
        );
        stdin.write_all(&rgba)?;
    }
    drop(stdin);

    let status = child.wait()?;
    if !status.success() {
        let _ = std::fs::remove_file(&tmp_mp4);
        bail!("ffmpeg exited with status {:?}", status.code());
    }
    std::fs::rename(&tmp_mp4, out_mp4)?;
    Ok(())
}

fn find_ttf_font(candidates: &[&str]) -> Option<String> {
    candidates
        .iter()
        .find(|p| Path::new(p).is_file())
        .map(|s| (*s).to_string())
}

const DRAWTEXT_ESCAPES: &[(char, &str)] = &[
    ('\\', "\\\\"),
    (':', "\\:"),
    ('\'', "\u{2019}"),
    ('%', "\\%"),
    (',', "\\,"),
    (';', "\\;"),
];

fn escape_drawtext(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 16);
    for ch in s.chars() {
        if let Some(&(_, esc)) = DRAWTEXT_ESCAPES.iter().find(|&&(k, _)| k == ch) {
            out.push_str(esc);
        } else {
            out.push(ch);
        }
    }
    out
}

fn tdg_badge_color(tdg_ascii: u8) -> &'static str {
    match tdg_ascii {
        b'A' | b'B' => "0x56B4E9",
        b'C' => "0xF0E442",
        b'D' => "0xffb000",
        _ => "0xFF8C69",
    }
}

fn push_chapter_drawtext(
    filters: &mut Vec<String>,
    graph: &CodebaseGraph3d,
    sans_font: &str,
    mono_font: &str,
    ch: usize,
    t0: f32,
    t1: f32,
) {
    let ch_title = escape_drawtext(CHAPTER_TITLES[ch]);
    filters.push(format!(
        "drawtext=fontfile='{sans_font}':text='{ch_title}':expansion=none:x=430:y=23:fontsize=16:fontcolor=0xffb000:enable='between(t,{t0:.3},{t1:.3})'"
    ));
    let Some(&node_id) = graph.top_actions.get(ch % graph.top_actions.len().max(1)) else {
        return;
    };
    let Some(ins) = graph.nodes_insights.get(node_id) else {
        return;
    };
    let badge = escape_drawtext(&format!("TDG {}", ins.tdg_grade));
    let badge_col = tdg_badge_color(ins.tdg_ascii);
    let l1 = escape_drawtext(&format!(
        "{}   ·   LOC {}  Cyc {}  SATD {}  Dup {:.1}%  Callers {}",
        ins.path, ins.loc, ins.complexity, ins.satd, ins.dup_pct, ins.fan_in
    ));
    let l2 = escape_drawtext(&format!("$ {}", ins.action_cmd));
    filters.push(format!(
        "drawtext=fontfile='{sans_font}':text='{badge}':expansion=none:x=40:y=h-50:fontsize=15:fontcolor={badge_col}:enable='between(t,{t0:.3},{t1:.3})'"
    ));
    filters.push(format!(
        "drawtext=fontfile='{sans_font}':text='{l1}':expansion=none:x=134:y=h-62:fontsize=16:fontcolor=0xebe7dd:enable='between(t,{t0:.3},{t1:.3})'"
    ));
    filters.push(format!(
        "drawtext=fontfile='{mono_font}':text='{l2}':expansion=none:x=134:y=h-34:fontsize=14:fontcolor=0x56B4E9:enable='between(t,{t0:.3},{t1:.3})'"
    ));
}

fn build_ffmpeg_vf_graph(graph: &CodebaseGraph3d, total_frames: u32) -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    let user_sans = format!("{home}/.local/share/fonts/inter/Inter-Regular.ttf");
    let user_mono = format!("{home}/.local/share/fonts/jetbrains-mono/JetBrainsMono-Regular.ttf");
    let sans = find_ttf_font(&[
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/truetype/liberation2/LiberationSans-Bold.ttf",
        &user_sans,
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ]);
    let mono = find_ttf_font(&[
        &user_mono,
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
    ]);
    let (Some(sans_font), Some(mono_font)) = (sans, mono) else {
        return "setsar=1:1".to_string();
    };

    let dur_s = (total_frames as f32 / 60.0).max(1.0);
    let ch_len = dur_s / 6.0;
    let mut filters = vec!["setsar=1:1".to_string()];

    let title = escape_drawtext(&format!("PMAT 3D Audit  |  {}", graph.target_name));
    let stats = escape_drawtext(&format!(
        "FILES {}/{}  ·  EDGES {}  ·  DEBT {}  ·  PROVEN {}",
        graph.total_files,
        graph.total_repo_files,
        graph.total_edges,
        graph.debt_hotspot_count,
        graph.contract_bound_count
    ));
    filters.push(format!(
        "drawtext=fontfile='{sans_font}':text='{title}':expansion=none:x=28:y=22:fontsize=19:fontcolor=0xebe7dd"
    ));
    filters.push(format!(
        "drawtext=fontfile='{mono_font}':text='{stats}':expansion=none:x=w-tw-28:y=24:fontsize=14:fontcolor=0xc4bfb3"
    ));
    filters.push(format!(
        "drawtext=fontfile='{sans_font}':text='PAIML  ·  interactive.paiml.com':expansion=none:x=w-tw-42:y=h-49:fontsize=15:fontcolor=0xebe7dd"
    ));

    for ch in 0..6usize {
        let t0 = ch as f32 * ch_len;
        let t1 = if ch == 5 {
            dur_s + 0.5
        } else {
            (ch + 1) as f32 * ch_len
        };
        push_chapter_drawtext(&mut filters, graph, &sans_font, &mono_font, ch, t0, t1);
    }
    filters.join(",")
}

fn spawn_ffmpeg_1080p60(out_mp4: &Path, vf_graph: &str) -> Result<std::process::Child> {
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
            "-vf",
            vf_graph,
            "-c:v",
            "libx264",
            "-preset",
            "fast",
            "-crf",
            "22",
            "-maxrate",
            "1250k",
            "-bufsize",
            "2500k",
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

fn build_studio_backdrop() -> Vec<u8> {
    // Exact interactive.paiml.com warm obsidian ground (#0a0a0a) with subtle center depth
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

fn render_actionable_frame(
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
    // Zero blocky 5x7 bitmap labels over the 3D stage — clean unobstructed interactive.paiml.com aesthetic!
    draw_hud_overlays(rgba, graph, state, frame, total_frames, use_ttf);
}

fn tdg_risk_rgb(tdg_ascii: u8) -> [u8; 3] {
    // Okabe-Ito WCAG >= 7:1 scientific palette from interactive.paiml.com/framing.rs
    match tdg_ascii {
        b'A' => [0x56, 0xB4, 0xE9], // sky blue (healthy)
        b'B' => [0x34, 0xD3, 0x99], // teal-emerald
        b'C' => [0xF0, 0xE4, 0x42], // scientific yellow
        b'D' => [0xFF, 0xB0, 0x00], // PAIML amber-gold
        _ => [0xFF, 0x8C, 0x69],    // warm coral-salmon (F debt)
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
) -> Vec<(f32, f32, f32, f32, usize, u8)> {
    let mut items = Vec::with_capacity(nodes.len());
    for (idx, n) in nodes.iter().enumerate() {
        let tdg = (n.packed_meta & 0xff) as u8;
        if n.pagerank < state.min_pagerank || tdg < state.min_tdg_ascii {
            continue;
        }
        if let Some((sx, sy, z)) = cam.project(n.pos) {
            // Refined scientific node sizing (4..13px) so the 3D topology breathes cleanly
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
        draw_single_tour_edge(rgba, nodes, e, state, cam);
    }
}

fn draw_single_tour_edge(
    rgba: &mut [u8],
    nodes: &[NodeGpu],
    e: &EdgeGpu,
    state: &TourFrameState,
    cam: &TourCamera,
) {
    let (Some(u), Some(v)) = (nodes.get(e.src as usize), nodes.get(e.dst as usize)) else {
        return;
    };
    if u.pagerank < state.min_pagerank || v.pagerank < state.min_pagerank {
        return;
    }
    let incident =
        state.highlight_idx == Some(e.src as usize) || state.highlight_idx == Some(e.dst as usize);
    let boost = if incident {
        [0xFF, 0xB0, 0x00]
    } else {
        [0x1C, 0x35, 0x46]
    };
    if let (Some((x0, y0, _)), Some((x1, y1, _))) = (cam.project(u.pos), cam.project(v.pos)) {
        draw_line_alpha(rgba, x0 as i32, y0 as i32, x1 as i32, y1 as i32, boost);
    }
}

fn draw_line_alpha(rgba: &mut [u8], x0: i32, y0: i32, x1: i32, y1: i32, boost: [u8; 3]) {
    let steps = (x1 - x0).abs().max((y1 - y0).abs()).clamp(1, 2200);
    let dx = (x1 - x0) as f32 / steps as f32;
    let dy = (y1 - y0) as f32 / steps as f32;
    for s in 0..=steps {
        let fx = x0 as f32 + dx * s as f32;
        let fy = y0 as f32 + dy * s as f32;
        let ix = fx.floor() as i32;
        let iy = fy.floor() as i32;
        let tx = fx - ix as f32;
        let ty = fy - iy as f32;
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
            let dx = x as f32 - cx;
            let dist = (dx * dx + dy * dy).sqrt();
            let ring_d = (dist - r).abs();
            if ring_d < 1.6 {
                let cov = (1.6 - ring_d) / 1.6;
                let off = (y as usize * TOUR_WIDTH + x as usize) * 4;
                rgba[off] = (f32::from(rgb[0]) * cov + f32::from(rgba[off]) * (1.0 - cov)) as u8;
                rgba[off + 1] =
                    (f32::from(rgb[1]) * cov + f32::from(rgba[off + 1]) * (1.0 - cov)) as u8;
                rgba[off + 2] =
                    (f32::from(rgb[2]) * cov + f32::from(rgba[off + 2]) * (1.0 - cov)) as u8;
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
            let dist = (dx * dx + dy * dy).sqrt();
            let off = (y as usize * TOUR_WIDTH + x as usize) * 4;
            if dist <= r + 1.0 {
                // Smooth subpixel anti-aliased Phong lit sphere + top-left specular
                let cov = (r + 0.75 - dist).clamp(0.0, 1.0);
                let nx = (dx * inv_r).clamp(-1.0, 1.0);
                let ny = (dy * inv_r).clamp(-1.0, 1.0);
                let nz = (1.0 - nx * nx - ny * ny).max(0.0).sqrt();
                let diff = (nx * -0.35 + ny * -0.45 + nz * 0.82).clamp(0.0, 1.0);
                let spec = diff.powf(12.0) * 0.55;
                let lit = 0.28 + 0.72 * diff;
                let sr = (f32::from(rgb[0]) * lit + 255.0 * spec).min(255.0);
                let sg = (f32::from(rgb[1]) * lit + 255.0 * spec).min(255.0);
                let sb = (f32::from(rgb[2]) * lit + 255.0 * spec).min(255.0);
                let inv_c = 1.0 - cov;
                rgba[off] = (sr * cov + f32::from(rgba[off]) * inv_c) as u8;
                rgba[off + 1] = (sg * cov + f32::from(rgba[off + 1]) * inv_c) as u8;
                rgba[off + 2] = (sb * cov + f32::from(rgba[off + 2]) * inv_c) as u8;
            } else if dist < halo_r {
                // Soft outer bloom halo
                let falloff = (1.0 - (dist - r) / (halo_r - r)).powf(2.2) * 0.28;
                rgba[off] = rgba[off].saturating_add((f32::from(rgb[0]) * falloff) as u8);
                rgba[off + 1] = rgba[off + 1].saturating_add((f32::from(rgb[1]) * falloff) as u8);
                rgba[off + 2] = rgba[off + 2].saturating_add((f32::from(rgb[2]) * falloff) as u8);
            }
        }
    }
}

/// Draw de-overlapped floating 3D labels right beside the top-8 actionable hotspots.
fn draw_floating_3d_labels(
    rgba: &mut [u8],
    graph: &CodebaseGraph3d,
    projected: &[(f32, f32, f32, f32, usize, u8)],
) {
    let top_set: &[usize] = &graph.top_actions[..graph.top_actions.len().min(8)];
    let mut placed: Vec<(usize, usize, usize, usize)> = Vec::new();
    for &(_, cx, cy, r_px, idx, tdg) in projected {
        if !top_set.contains(&idx) {
            continue;
        }
        let Some(ins) = graph.nodes_insights.get(idx) else {
            continue;
        };
        let lx = (cx + r_px + 8.0) as usize;
        let ly = (cy - 10.0).max(140.0) as usize;
        if lx + 260 >= TOUR_WIDTH || ly + 26 >= TOUR_HEIGHT - 160 {
            continue;
        }
        let tag = format!("[{}] {}", ins.tdg_grade, ins.short_name);
        let box_w = (tag.len().min(28) * 12 + 12).min(TOUR_WIDTH - lx);
        let rect = (
            lx.saturating_sub(4),
            ly.saturating_sub(4),
            lx + box_w,
            ly + 18,
        );
        if placed.iter().any(|&(ax0, ay0, ax1, ay1)| {
            rect.0 < ax1 && rect.2 > ax0 && rect.1 < ay1 && rect.3 > ay0
        }) {
            continue;
        }
        placed.push(rect);
        fill_rect_rgb(rgba, rect.0, rect.1, rect.2, rect.3, [0x0f, 0x17, 0x2a]);
        draw_text_rgba(
            rgba,
            TOUR_WIDTH,
            TOUR_HEIGHT,
            lx,
            ly,
            2,
            tdg_risk_rgb(tdg),
            &tag,
        );
    }
}

/// Draw non-occluding NASA-ERS-EXPORT-001 perimeter bands (`interactive.paiml.com` spec):
/// Top Band (`64px`), Bottom Telemetry Band (`80px`), `#101010` surface, `#2e2b24` hairline borders.
fn draw_hud_overlays(
    rgba: &mut [u8],
    graph: &CodebaseGraph3d,
    state: &TourFrameState,
    frame: u32,
    total_frames: u32,
    use_ttf: bool,
) {
    const HUD_BG: [u8; 3] = [0x10, 0x10, 0x10];
    const BORDER: [u8; 3] = [0x2e, 0x2b, 0x24];
    const ACCENT: [u8; 3] = [0xff, 0xb0, 0x00];

    // 1. Top Perimeter Band (y=0..64, zero overlap with 3D stage)
    fill_rect_rgb(rgba, 0, 0, TOUR_WIDTH, 63, HUD_BG);
    fill_rect_rgb(rgba, 0, 63, TOUR_WIDTH, 64, BORDER);

    // 2. Bottom Perimeter Band (y=1000..1080)
    fill_rect_rgb(
        rgba,
        0,
        TOUR_HEIGHT - 80,
        TOUR_WIDTH,
        TOUR_HEIGHT - 79,
        BORDER,
    );
    fill_rect_rgb(rgba, 0, TOUR_HEIGHT - 79, TOUR_WIDTH, TOUR_HEIGHT, HUD_BG);

    // 3. Left WCAG >= 7:1 TDG Status Pill in Bottom Band
    if !graph.top_actions.is_empty() {
        let slot = (state.chapter.saturating_sub(1) as usize) % graph.top_actions.len();
        let node_id = graph.top_actions[slot];
        if let Some(ins) = graph.nodes_insights.get(node_id) {
            fill_glass_panel(
                rgba,
                28,
                TOUR_HEIGHT - 60,
                118,
                TOUR_HEIGHT - 22,
                [0x0a, 0x0a, 0x0a],
                tdg_risk_rgb(ins.tdg_ascii),
            );
            if !use_ttf {
                draw_action_card(rgba, slot + 1, ins);
            }
        }
    }

    // 4. Lower-Right PAIML · interactive.paiml.com Watermark Pill in Bottom Band
    fill_glass_panel(
        rgba,
        TOUR_WIDTH - 310,
        TOUR_HEIGHT - 60,
        TOUR_WIDTH - 28,
        TOUR_HEIGHT - 22,
        [0x0a, 0x0a, 0x0a],
        BORDER,
    );

    if !use_ttf {
        let title = format!("PMAT 3D Audit | {}", graph.target_name);
        draw_text_rgba(
            rgba,
            TOUR_WIDTH,
            TOUR_HEIGHT,
            28,
            22,
            2,
            [0xeb, 0xe7, 0xdd],
            &title,
        );
    }

    // 5. Sleek 2px amber-gold progress hairline at very bottom
    let fill_w =
        (((frame as usize + 1) * TOUR_WIDTH) / (total_frames.max(1) as usize)).min(TOUR_WIDTH);
    fill_rect_rgb(rgba, 0, TOUR_HEIGHT - 2, fill_w, TOUR_HEIGHT, ACCENT);
}

fn fill_glass_panel(
    rgba: &mut [u8],
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    bg: [u8; 3],
    border: [u8; 3],
) {
    let x1c = x1.min(TOUR_WIDTH);
    let y1c = y1.min(TOUR_HEIGHT);
    for y in y0..y1c {
        let is_y_edge = y == y0 || y + 1 == y1c;
        for x in x0..x1c {
            let is_edge = is_y_edge || x == x0 || x + 1 == x1c;
            let off = (y * TOUR_WIDTH + x) * 4;
            if is_edge {
                rgba[off] = border[0];
                rgba[off + 1] = border[1];
                rgba[off + 2] = border[2];
            } else {
                // 86% opaque frosted glass blend
                rgba[off] = ((u16::from(bg[0]) * 220 + u16::from(rgba[off]) * 36) >> 8) as u8;
                rgba[off + 1] =
                    ((u16::from(bg[1]) * 220 + u16::from(rgba[off + 1]) * 36) >> 8) as u8;
                rgba[off + 2] =
                    ((u16::from(bg[2]) * 220 + u16::from(rgba[off + 2]) * 36) >> 8) as u8;
            }
        }
    }
}

fn draw_action_card(rgba: &mut [u8], rank: usize, ins: &NodeInsight) {
    fill_rect_rgb(
        rgba,
        24,
        TOUR_HEIGHT - 146,
        1180,
        TOUR_HEIGHT - 24,
        [0x0b, 0x12, 0x20],
    );
    fill_rect_rgb(
        rgba,
        24,
        TOUR_HEIGHT - 146,
        30,
        TOUR_HEIGHT - 24,
        tdg_risk_rgb(ins.tdg_ascii),
    );
    let line1 = format!("ACTION #{rank}: {}  [TDG {}]", ins.path, ins.tdg_grade);
    let line2 = format!(
        "LOC: {} | CYC: {} | SATD: {} | CALLERS: {} | RISK: {:.0}",
        ins.loc, ins.complexity, ins.satd, ins.fan_in, ins.risk_score
    );
    let line3 = format!("FIX > {}", ins.action_cmd);
    draw_text_rgba(
        rgba,
        TOUR_WIDTH,
        TOUR_HEIGHT,
        44,
        TOUR_HEIGHT - 132,
        2,
        [0xfd, 0xe0, 0x47],
        &line1,
    );
    draw_text_rgba(
        rgba,
        TOUR_WIDTH,
        TOUR_HEIGHT,
        44,
        TOUR_HEIGHT - 98,
        2,
        [0xcb, 0xd5, 0xe1],
        &line2,
    );
    draw_text_rgba(
        rgba,
        TOUR_WIDTH,
        TOUR_HEIGHT,
        44,
        TOUR_HEIGHT - 64,
        2,
        [0x34, 0xd3, 0x99],
        &line3,
    );
}

fn fill_rect_rgb(rgba: &mut [u8], x0: usize, y0: usize, x1: usize, y1: usize, rgb: [u8; 3]) {
    for y in y0..y1.min(TOUR_HEIGHT) {
        for x in x0..x1.min(TOUR_WIDTH) {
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
