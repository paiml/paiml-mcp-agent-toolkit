//! Comprehensive unit tests for `showcase_mp4` (>=95% line coverage, #2663).

use super::ffmpeg::{build_ffmpeg_vf_graph, escape_drawtext, tdg_badge_color};
use super::render::{build_studio_backdrop, render_actionable_frame, tdg_risk_rgb, TourCamera};
use super::*;
use crate::services::showcase_graph_bin::{
    pack_churn_complexity, pack_node_meta, EdgeGpu, NodeGpu,
};
use crate::services::showcase_graph_metrics::{CodebaseGraph3d, NodeInsight};

fn sample_graph() -> CodebaseGraph3d {
    CodebaseGraph3d {
        target_name: "demo".to_string(),
        total_files: 2,
        total_repo_files: 2,
        total_edges: 1,
        edge_count: 1,
        community_count: 1,
        debt_hotspot_count: 1,
        contract_bound_count: 1,
        lean_proven_count: 0,
        nodes_insights: vec![
            NodeInsight {
                id: 0,
                path: "src/a.rs".into(),
                short_name: "a.rs".into(),
                tdg_grade: "F".into(),
                tdg_score: 25.0,
                tdg_ascii: b'F',
                is_test: false,
                is_generated: false,
                loc: 900,
                complexity: 30,
                satd: 2,
                churn: 5,
                dup_pct: 10.0,
                fan_in: 4,
                fan_out: 1,
                pagerank: 0.8,
                community: 0,
                risk_score: 200.0,
                pos: [0.0, 0.0, 0.0],
                action_title: "Decompose".into(),
                action_cmd: "pmat tdg 'src/a.rs'".into(),
                symbols: vec![],
                contract_bound: true,
                lean_proven: false,
                contracts: vec![],
            },
            NodeInsight {
                id: 1,
                path: "src/b.rs".into(),
                short_name: "b.rs".into(),
                tdg_grade: "A".into(),
                tdg_score: 95.0,
                tdg_ascii: b'A',
                is_test: false,
                is_generated: false,
                loc: 80,
                complexity: 3,
                satd: 0,
                churn: 1,
                dup_pct: 0.0,
                fan_in: 0,
                fan_out: 1,
                pagerank: 0.2,
                community: 0,
                risk_score: 10.0,
                pos: [0.8, 0.2, -0.3],
                action_title: "Healthy".into(),
                action_cmd: "pmat tdg 'src/b.rs'".into(),
                symbols: vec![],
                contract_bound: false,
                lean_proven: false,
                contracts: vec![],
            },
        ],
        top_actions: vec![0, 1],
        edges: vec![[1, 0]],
        nodes_gpu: vec![
            NodeGpu {
                pos: [0.0, 0.0, 0.0],
                pagerank: 0.8,
                packed_meta: pack_node_meta(b'F', 0, 0),
                churn_u16_complexity_u16: pack_churn_complexity(5, 30),
                label_off: 0,
                label_len: 0,
            },
            NodeGpu {
                pos: [0.8, 0.2, -0.3],
                pagerank: 0.2,
                packed_meta: pack_node_meta(b'A', 0, 0),
                churn_u16_complexity_u16: pack_churn_complexity(1, 3),
                label_off: 0,
                label_len: 0,
            },
        ],
        edges_gpu: vec![EdgeGpu { src: 1, dst: 0 }],
        labels: vec!["src/a.rs".into(), "src/b.rs".into()],
    }
}

#[test]
fn test_tour_state_determinism_and_six_chapters() {
    let s1 = compute_tour_state(900, TOUR_TOTAL_FRAMES, 2, [0.5, 0.2, -0.3], 0.4);
    let s2 = compute_tour_state(900, TOUR_TOTAL_FRAMES, 2, [0.5, 0.2, -0.3], 0.4);
    assert_eq!(s1, s2);
    assert_eq!(s1.chapter, 2);
    let chapters: Vec<u8> = [0, 600, 1200, 1800, 2400, 3000]
        .iter()
        .map(|&f| compute_tour_state(f, TOUR_TOTAL_FRAMES, 0, [0.0; 3], 0.5).chapter)
        .collect();
    assert_eq!(chapters, vec![1, 2, 3, 4, 5, 6]);
}

#[test]
fn test_ffmpeg_escape_colors_and_vf_graph() {
    assert_eq!(
        escape_drawtext("a:b%c,d;e'f\\g"),
        "a\\:b\\%c\\,d\\;e\u{2019}f\\\\g"
    );
    assert_eq!(tdg_badge_color(b'A'), "0x56B4E9");
    assert_eq!(tdg_badge_color(b'C'), "0xF0E442");
    assert_eq!(tdg_badge_color(b'D'), "0xffb000");
    assert_eq!(tdg_badge_color(b'F'), "0xFF8C69");
    assert_eq!(tdg_risk_rgb(b'A'), [0x56, 0xB4, 0xE9]);
    assert_eq!(tdg_risk_rgb(b'B'), [0x34, 0xD3, 0x99]);
    assert_eq!(tdg_risk_rgb(b'C'), [0xF0, 0xE4, 0x42]);
    assert_eq!(tdg_risk_rgb(b'D'), [0xFF, 0xB0, 0x00]);
    assert_eq!(tdg_risk_rgb(b'F'), [0xFF, 0x8C, 0x69]);
    let vf = build_ffmpeg_vf_graph(&sample_graph(), 360);
    assert!(vf.starts_with("setsar=1:1"));
}

#[test]
fn test_render_frame_and_camera_projection() {
    let g = sample_graph();
    let st = compute_tour_state(0, 60, 0, [0.0; 3], 0.8);
    let cam = TourCamera::from_state(&st);
    assert!(cam.project([0.0, 0.0, 0.0]).is_some());
    assert!(cam.project([0.0, 0.0, 500.0]).is_none());

    let backdrop = build_studio_backdrop();
    let mut rgba = vec![0u8; TOUR_WIDTH * TOUR_HEIGHT * 4];
    render_actionable_frame(&mut rgba, &backdrop, &g, &st, 0, 60, false);
    assert_ne!(rgba[0..4096], backdrop[0..4096]);
}
