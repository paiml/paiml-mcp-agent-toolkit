//! Probar C001 execution, full-branch coverage & structured telemetry tests for `pmat-showcase-wasm` (#2632).

use pmat_showcase_wasm::scene3d::{
    node_sphere_radius, raycast_node, Camera3D, LogRing, Node3d, WGSL_EDGE_SHADER,
    WGSL_SPHERE_SHADER,
};
use pmat_showcase_wasm::{RenderTier, ShowcaseExplorer3d};

fn build_valid_pmatgr3d_buf() -> Vec<u8> {
    let labels = b"src/lib.rssrc/core.rs";
    let node_count = 2u32;
    let edge_count = 1u32;
    let strings_off = 60 + node_count * 32 + edge_count * 8;
    let mut buf = Vec::new();
    buf.extend_from_slice(b"PMATGR3D"); // 0..8
    buf.extend_from_slice(&1u32.to_le_bytes()); // 8..12 version
    buf.extend_from_slice(&[0u8; 32]); // 12..44 reserved/sha
    buf.extend_from_slice(&node_count.to_le_bytes()); // 44..48
    buf.extend_from_slice(&edge_count.to_le_bytes()); // 48..52
    buf.extend_from_slice(&strings_off.to_le_bytes()); // 52..56
    buf.extend_from_slice(&(labels.len() as u32).to_le_bytes()); // 56..60
                                                                 // Node 0 at origin, TDG A, community 1, pagerank 0.6, label "src/lib.rs" (0..10)
    for v in [0.0f32, 0.0, 0.0, 0.6] {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    let meta0 = u32::from(b'A') | (1u32 << 8);
    buf.extend_from_slice(&meta0.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes()); // pad
    buf.extend_from_slice(&0u32.to_le_bytes()); // label_off
    buf.extend_from_slice(&10u32.to_le_bytes()); // label_len
                                                 // Node 1 at (1, 0, -1), TDG F, community 2, pagerank 0.1, label "src/core.rs" (10..21)
    for v in [1.0f32, 0.0, -1.0, 0.1] {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    let meta1 = u32::from(b'F') | (2u32 << 8);
    buf.extend_from_slice(&meta1.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&10u32.to_le_bytes());
    buf.extend_from_slice(&11u32.to_le_bytes());
    // Edge 0 -> 1
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&1u32.to_le_bytes());
    // Strings
    buf.extend_from_slice(labels);
    buf
}

#[test]
fn test_render_tier_strings_and_device_lost_fallback() {
    assert_eq!(RenderTier::WebGpu.as_str(), "webgpu");
    assert_eq!(RenderTier::Canvas2d.as_str(), "canvas2d");
    assert_eq!(RenderTier::StaticSvg.as_str(), "svg");

    let mut ex = ShowcaseExplorer3d::new("webgpu");
    assert_eq!(ex.active_tier(), "webgpu");
    ex.on_device_lost(42, "adapter lost");
    assert_eq!(ex.active_tier(), "webgl2");
    ex.on_device_lost(43, "webgl2 lost");
    assert_eq!(ex.active_tier(), "canvas2d");
    ex.on_device_lost(44, "canvas2d lost");
    assert_eq!(ex.active_tier(), "svg");
    ex.on_device_lost(45, "terminal");
    assert_eq!(ex.active_tier(), "svg");
    assert_eq!(
        ShowcaseExplorer3d::new("canvas2d").active_tier(),
        "canvas2d"
    );
    assert_eq!(ShowcaseExplorer3d::new("other").active_tier(), "svg");
}

#[test]
fn test_full_graph_load_projection_picking_filtering_and_telemetry() {
    assert!(ShowcaseExplorer3d::wgsl_sphere_shader().contains("@vertex"));
    assert!(ShowcaseExplorer3d::wgsl_edge_shader().contains("@fragment"));
    assert!(!WGSL_SPHERE_SHADER.is_empty());
    assert!(!WGSL_EDGE_SHADER.is_empty());

    let mut ex = ShowcaseExplorer3d::new("webgpu");
    let buf = build_valid_pmatgr3d_buf();
    let count = ex.load_graph_bin_native(&buf, 100).expect("valid PMATGR3D");
    assert_eq!(count, 2);
    assert_eq!(ex.visible_node_count(), 2);

    // Projection (nodes + edges)
    let proj_nodes = ex.project_nodes_2d(1280.0, 720.0);
    assert_eq!(proj_nodes.len(), 14, "2 nodes * 7 floats");
    let proj_edges = ex.project_edges_2d(1280.0, 720.0);
    assert_eq!(proj_edges.len(), 4, "1 edge * 4 floats");

    // Pick center (hits node 0 at origin) and far corner (misses)
    let hit = ex.pick_node(640.0, 360.0, 1280.0, 720.0, 110);
    assert_eq!(hit, 0);
    assert_eq!(ex.pick_node(5.0, 5.0, 1280.0, 720.0, 115), -1);
    assert!(ex.node_summary(0).contains("src/lib.rs"));
    assert_eq!(ex.node_summary(99), "No node selected");

    // Filtering reduces visible nodes & edges
    ex.set_min_pagerank(0.5, 120);
    assert_eq!(ex.visible_node_count(), 1);
    assert_eq!(ex.project_nodes_2d(1280.0, 720.0).len(), 7);
    assert!(ex.project_edges_2d(1280.0, 720.0).is_empty());

    ex.set_min_pagerank(0.0, 125);
    ex.set_min_tdg_grade(b'C', 130);
    assert_eq!(ex.visible_node_count(), 1);

    // Camera controls & uniforms
    let vp = ex.view_proj_flat(16.0 / 9.0);
    assert_eq!(vp.len(), 16);
    assert!(vp.iter().all(|v| v.is_finite()));
    let ru = ex.camera_right_up();
    assert_eq!(ru.len(), 6);
    ex.orbit(0.25, -0.1, 140);
    ex.pan(0.1, 0.2, 150);
    ex.zoom(0.9, 160);
    ex.reset_camera(170);

    // Structured JSON telemetry ring contains all categories
    let logs = ex.export_logs_json();
    for expected in [
        "\"init\"",
        "\"loader\"",
        "\"pick\"",
        "\"filter\"",
        "\"camera\"",
    ] {
        assert!(
            logs.contains(expected),
            "missing telemetry category {expected}"
        );
    }
}

#[test]
fn test_pmatgr3d_error_paths_all_refuse_loudly() {
    let mut ex = ShowcaseExplorer3d::new("canvas2d");
    assert!(ex.load_graph_bin_native(&[0u8; 12], 1).is_err());

    let mut bad_magic = build_valid_pmatgr3d_buf();
    bad_magic[0] = b'X';
    assert!(ex.load_graph_bin_native(&bad_magic, 2).is_err());

    let mut bad_ver = build_valid_pmatgr3d_buf();
    bad_ver[8] = 9;
    assert!(ex.load_graph_bin_native(&bad_ver, 3).is_err());

    let mut bad_bounds = build_valid_pmatgr3d_buf();
    bad_bounds.truncate(70);
    assert!(ex.load_graph_bin_native(&bad_bounds, 4).is_err());

    let mut bad_utf8 = build_valid_pmatgr3d_buf();
    let len = bad_utf8.len();
    bad_utf8[len - 1] = 0xff;
    assert!(ex.load_graph_bin_native(&bad_utf8, 5).is_err());
}

#[test]
fn test_scene3d_camera_raycast_and_log_ring() {
    let mut cam = Camera3D::default();
    cam.orbit(0.1, 0.1);
    cam.pan(0.05, -0.05);
    cam.zoom(1.1);
    let proj = cam.project([0.0, 0.0, 0.0], 1280.0, 720.0);
    assert!(proj.is_some());

    let r = node_sphere_radius(0.14, 0.5);
    assert!(r >= 0.14);

    let nodes = vec![Node3d::new([0.0, 0.0, 0.0], 0.5, b'A', 1, "src/lib.rs")];
    let hit = raycast_node(&cam, 640.0, 360.0, 1280.0, 720.0, &nodes, 0.25);
    assert!(hit.is_some());

    let mut ring = LogRing::new();
    for i in 0..10 {
        ring.push(i, "info", "test", format!("msg {i}"));
    }
    assert!(ring.len() >= 10);
}
