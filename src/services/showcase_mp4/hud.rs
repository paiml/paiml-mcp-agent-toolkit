//! Non-occluding perimeter HUD bands and fallback action cards for `showcase_mp4` (#2663).

use super::render::tdg_risk_rgb;
use super::{TourFrameState, TOUR_HEIGHT, TOUR_WIDTH};
use crate::services::showcase_font::draw_text_rgba;
use crate::services::showcase_graph_metrics::{CodebaseGraph3d, NodeInsight};

/// Draw NASA-ERS-EXPORT-001 perimeter bands (`Top 64px`, `Bottom 80px`, amber progress hairline).
pub(crate) fn draw_hud_overlays(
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

    fill_rect_rgb(rgba, 0, 0, TOUR_WIDTH, 63, HUD_BG);
    fill_rect_rgb(rgba, 0, 63, TOUR_WIDTH, 64, BORDER);
    fill_rect_rgb(
        rgba,
        0,
        TOUR_HEIGHT - 80,
        TOUR_WIDTH,
        TOUR_HEIGHT - 79,
        BORDER,
    );
    fill_rect_rgb(rgba, 0, TOUR_HEIGHT - 79, TOUR_WIDTH, TOUR_HEIGHT, HUD_BG);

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
    let (x1c, y1c) = (x1.min(TOUR_WIDTH), y1.min(TOUR_HEIGHT));
    for y in y0..y1c {
        let is_y_edge = y == y0 || y + 1 == y1c;
        for x in x0..x1c {
            let is_edge = is_y_edge || x == x0 || x + 1 == x1c;
            let off = (y * TOUR_WIDTH + x) * 4;
            if is_edge {
                rgba[off..off + 3].copy_from_slice(&border);
            } else {
                for c in 0..3 {
                    rgba[off + c] =
                        ((u16::from(bg[c]) * 220 + u16::from(rgba[off + c]) * 36) >> 8) as u8;
                }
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
    let line1 = format!("ACTION #{rank}: {}  [GRADE {}]", ins.path, ins.tdg_grade);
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
            rgba[off..off + 3].copy_from_slice(&rgb);
        }
    }
}
