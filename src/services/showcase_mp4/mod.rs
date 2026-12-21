//! Deterministic 1080p 60fps 60-second Actionable MP4 Repo-Tour Exporter (`#2632`, `#2663`).
//!
//! Renders 3,600 exact virtual-clock frames (`t = k / 60.0`) using real codebase
//! import edges, Okabe-Ito WCAG >= 7:1 TDG risk coloring, and non-occluding
//! perimeter HUD bands.

mod ffmpeg;
mod hud;
mod render;
#[cfg(test)]
mod tests;

use super::showcase_graph_metrics::CodebaseGraph3d;
use anyhow::{bail, Context, Result};
use ffmpeg::{build_ffmpeg_vf_graph, spawn_ffmpeg_1080p60};
use render::{build_studio_backdrop, lerp3, render_actionable_frame};
use std::f32::consts::TAU;
use std::io::Write;
use std::path::Path;

pub const TOUR_WIDTH: usize = 1920;
pub const TOUR_HEIGHT: usize = 1080;
pub const TOUR_FPS: u32 = 60;
pub const TOUR_DURATION_SECS: u32 = 60;
pub const TOUR_TOTAL_FRAMES: u32 = TOUR_FPS * TOUR_DURATION_SECS;

pub(crate) const CHAPTER_TITLES: [&str; 6] = [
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
    let _span = tracing::info_span!(
        "showcase_export_mp4",
        target = %graph.target_name,
        total_frames
    )
    .entered();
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
