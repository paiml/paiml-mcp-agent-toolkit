//! FFmpeg filtergraph & H.264/AVC 1080p60 encoder spawning for `showcase_mp4` (#2663).

use super::CHAPTER_TITLES;
use crate::services::showcase_graph_metrics::CodebaseGraph3d;
use anyhow::{Context, Result};
use std::path::Path;
use std::process::{Child, Command, Stdio};

const DRAWTEXT_ESCAPES: &[(char, &str)] = &[
    ('\\', "\\\\"),
    (':', "\\:"),
    ('\'', "\u{2019}"),
    ('%', "\\%"),
    (',', "\\,"),
    (';', "\\;"),
];

fn find_ttf_font(candidates: &[&str]) -> Option<String> {
    candidates
        .iter()
        .find(|p| Path::new(p).is_file())
        .map(|s| (*s).to_string())
}

pub(crate) fn escape_drawtext(s: &str) -> String {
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

pub(crate) fn tdg_badge_color(tdg_ascii: u8) -> &'static str {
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
    let badge = escape_drawtext(&format!("GRADE {}", ins.tdg_grade));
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

/// Build the FFmpeg `-vf` drawtext filtergraph for the 6-chapter tour.
pub(crate) fn build_ffmpeg_vf_graph(graph: &CodebaseGraph3d, total_frames: u32) -> String {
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
        "FILES {}/{}  ·  EDGES {}  ·  DEBT {}  ·  WITH CONTRACT {}",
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

/// Spawn `ffmpeg` configured for 1080p60 BT.709 H.264/AVC faststart output.
pub(crate) fn spawn_ffmpeg_1080p60(out_mp4: &Path, vf_graph: &str) -> Result<Child> {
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
