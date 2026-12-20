//! Shared pure-Rust 3D scene core for WebGPU and Canvas2D (`#2632`).
//!
//! Includes:
//! - `Camera3D` (spherical orbit, target pan, zoom, perspective `view_proj` matrix)
//! - `raycast_node` (exact 3D ray-sphere hit-testing, zero GPU readback)
//! - `LogRing` (fixed 1,024-entry ring buffer with hand-rolled JSON export)
//! - `WGSL_SPHERE_SHADER` & `WGSL_EDGE_SHADER` (zero `f16`, 16-byte aligned `NodeGpu`)

use std::collections::VecDeque;

/// Maximum entries retained in the instrumentation ring buffer.
pub const LOG_RING_CAPACITY: usize = 1024;

/// 3D node record decoded from `PMATGR3D` v1 (`graph.pmat-graph.bin`).
#[derive(Debug, Clone, PartialEq)]
pub struct Node3d {
    pub pos: [f32; 3],
    pub pagerank: f32,
    pub tdg_grade: u8,
    pub community_id: u16,
    pub label: String,
}

/// Perspective 3D orbit/pan/zoom camera shared identically by WebGPU and Canvas2D.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera3D {
    pub target: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub fov_y_rad: f32,
    pub near: f32,
    pub far: f32,
}

impl Default for Camera3D {
    fn default() -> Self {
        Self {
            target: [0.0, 0.0, 0.0],
            yaw: 0.65,
            pitch: 0.35,
            distance: 4.2,
            fov_y_rad: std::f32::consts::FRAC_PI_4,
            near: 0.05,
            far: 100.0,
        }
    }
}

impl Camera3D {
    /// Orbit camera around `target` by `(delta_yaw, delta_pitch)`.
    pub fn orbit(&mut self, delta_yaw: f32, delta_pitch: f32) {
        self.yaw += delta_yaw;
        self.pitch = (self.pitch + delta_pitch).clamp(-1.45, 1.45);
    }

    /// Pan camera target in view-plane `(dx, dy)`.
    pub fn pan(&mut self, dx: f32, dy: f32) {
        let right = [self.yaw.cos(), 0.0, -self.yaw.sin()];
        self.target[0] += right[0] * dx;
        self.target[1] += dy;
        self.target[2] += right[2] * dx;
    }

    /// Zoom camera distance (clamped to `[0.6, 25.0]`).
    pub fn zoom(&mut self, factor: f32) {
        self.distance = (self.distance * factor).clamp(0.6, 25.0);
    }

    /// World-space camera eye position.
    #[must_use]
    pub fn eye(&self) -> [f32; 3] {
        let cp = self.pitch.cos();
        [
            self.target[0] + self.distance * cp * self.yaw.sin(),
            self.target[1] + self.distance * self.pitch.sin(),
            self.target[2] + self.distance * cp * self.yaw.cos(),
        ]
    }

    /// Compute camera basis vectors `(right, up, forward)` in world space.
    #[must_use]
    pub fn basis(&self) -> ([f32; 3], [f32; 3], [f32; 3]) {
        let eye = self.eye();
        let fwd = normalize([
            self.target[0] - eye[0],
            self.target[1] - eye[1],
            self.target[2] - eye[2],
        ]);
        let right = normalize(cross(fwd, [0.0, 1.0, 0.0]));
        let up = cross(right, fwd);
        (right, up, fwd)
    }

    /// Build a column-major perspective `view_proj` matrix matching `project()` and WGSL `mat4x4<f32>`.
    #[must_use]
    pub fn view_proj(&self, aspect: f32) -> [[f32; 4]; 4] {
        let eye = self.eye();
        let (r, u, f) = self.basis();
        let f_cot = 1.0 / (0.5 * self.fov_y_rad).tan();
        let asp = aspect.max(0.01);
        let nf = self.far - self.near;
        let a = self.far / nf;
        let b = -(self.far * self.near) / nf;

        let tx = -dot(r, eye);
        let ty = -dot(u, eye);
        let tz = -dot(f, eye);

        [
            [r[0] * f_cot / asp, u[0] * f_cot, f[0] * a, f[0]],
            [r[1] * f_cot / asp, u[1] * f_cot, f[1] * a, f[1]],
            [r[2] * f_cot / asp, u[2] * f_cot, f[2] * a, f[2]],
            [tx * f_cot / asp, ty * f_cot, tz * a + b, tz],
        ]
    }

    /// Project a 3D world point to screen pixels `(x, y, depth)` (returns `None` if behind near plane).
    #[must_use]
    pub fn project(&self, p: [f32; 3], width: f32, height: f32) -> Option<[f32; 3]> {
        let eye = self.eye();
        let (right, up, fwd) = self.basis();
        let rel = [p[0] - eye[0], p[1] - eye[1], p[2] - eye[2]];
        let z = dot(rel, fwd);
        if z <= self.near || z >= self.far {
            return None;
        }
        let x = dot(rel, right);
        let y = dot(rel, up);
        let f = 1.0 / (0.5 * self.fov_y_rad).tan();
        let aspect = (width / height.max(1.0)).max(0.01);
        let ndc_x = (x * f / aspect) / z;
        let ndc_y = (y * f) / z;
        let sx = (ndc_x * 0.5 + 0.5) * width;
        let sy = (0.5 - ndc_y * 0.5) * height;
        Some([sx, sy, z])
    }

    /// Build a world-space ray `(origin, direction)` passing through screen pixel `(sx, sy)`.
    #[must_use]
    pub fn screen_ray(&self, sx: f32, sy: f32, width: f32, height: f32) -> ([f32; 3], [f32; 3]) {
        let eye = self.eye();
        let (right, up, fwd) = self.basis();
        let ndc_x = (sx / width.max(1.0)) * 2.0 - 1.0;
        let ndc_y = 1.0 - (sy / height.max(1.0)) * 2.0;
        let tan_half = (0.5 * self.fov_y_rad).tan();
        let aspect = (width / height.max(1.0)).max(0.01);
        let dir = normalize([
            fwd[0] + right[0] * (ndc_x * aspect * tan_half) + up[0] * (ndc_y * tan_half),
            fwd[1] + right[1] * (ndc_x * aspect * tan_half) + up[1] * (ndc_y * tan_half),
            fwd[2] + right[2] * (ndc_x * aspect * tan_half) + up[2] * (ndc_y * tan_half),
        ]);
        (eye, dir)
    }
}

/// Shared sphere radius formula used identically by `WGSL_SPHERE_SHADER` and CPU `raycast_node`.
#[must_use]
pub fn node_sphere_radius(base_radius: f32, pagerank: f32) -> f32 {
    base_radius * (0.75 + (pagerank * 2.0).clamp(0.0, 1.5))
}

/// Exact 3D ray-sphere hit-tester shared by WebGPU and Canvas2D (returns nearest hit index).
#[must_use]
pub fn raycast_node(
    cam: &Camera3D,
    sx: f32,
    sy: f32,
    width: f32,
    height: f32,
    nodes: &[Node3d],
    base_radius: f32,
) -> Option<usize> {
    let (orig, dir) = cam.screen_ray(sx, sy, width, height);
    let mut best: Option<(usize, f32)> = None;
    for (idx, node) in nodes.iter().enumerate() {
        let r = node_sphere_radius(base_radius, node.pagerank);
        let oc = [
            orig[0] - node.pos[0],
            orig[1] - node.pos[1],
            orig[2] - node.pos[2],
        ];
        let b = dot(oc, dir);
        let c = dot(oc, oc) - r * r;
        let disc = b * b - c;
        if disc < 0.0 {
            continue;
        }
        let t = -b - disc.sqrt();
        if t > cam.near && best.is_none_or(|(_, bt)| t < bt) {
            best = Some((idx, t));
        }
    }
    best.map(|(i, _)| i)
}

/// Single structured instrumentation log entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEvent {
    pub ts_ms: u64,
    pub level: &'static str,
    pub stage: &'static str,
    pub msg: String,
}

/// Fixed-capacity 1,024-entry instrumentation ring buffer with zero-dependency JSON export.
#[derive(Debug, Default)]
pub struct LogRing {
    entries: VecDeque<LogEvent>,
}

impl LogRing {
    #[must_use]
    pub fn new() -> Self {
        Self {
            entries: VecDeque::with_capacity(LOG_RING_CAPACITY),
        }
    }

    pub fn push(
        &mut self,
        ts_ms: u64,
        level: &'static str,
        stage: &'static str,
        msg: impl Into<String>,
    ) {
        if self.entries.len() >= LOG_RING_CAPACITY {
            self.entries.pop_front();
        }
        self.entries.push_back(LogEvent {
            ts_ms,
            level,
            stage,
            msg: msg.into(),
        });
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Hand-rolled JSON array serializer (zero `serde_json` bloat in WASM).
    #[must_use]
    pub fn export_json(&self) -> String {
        let mut out = String::from("[");
        for (i, e) in self.entries.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str("{\"ts_ms\":");
            out.push_str(&e.ts_ms.to_string());
            out.push_str(",\"level\":\"");
            out.push_str(e.level);
            out.push_str("\",\"stage\":\"");
            out.push_str(e.stage);
            out.push_str("\",\"msg\":\"");
            escape_json_str(&e.msg, &mut out);
            out.push_str("\"}");
        }
        out.push(']');
        out
    }
}

const JSON_ESCAPES: &[(char, &str)] = &[
    ('"', "\\\""),
    ('\\', "\\\\"),
    ('\n', "\\n"),
    ('\r', "\\r"),
    ('\t', "\\t"),
];

fn escape_json_str(s: &str, out: &mut String) {
    for ch in s.chars() {
        if let Some(&(_, esc)) = JSON_ESCAPES.iter().find(|&&(k, _)| k == ch) {
            out.push_str(esc);
        } else if (ch as u32) < 0x20 {
            use std::fmt::Write;
            let _ = write!(out, "\\u{:04x}", ch as u32);
        } else {
            out.push(ch);
        }
    }
}

/// WGSL vertex/fragment shader for instanced 3D SDF spheres (32-byte stride, zero `f16`).
pub const WGSL_SPHERE_SHADER: &str = r#"
struct Uniforms {
    view_proj: mat4x4<f32>,
    camera_right: vec4<f32>,
    camera_up: vec4<f32>,
    filter_params: vec4<f32>, // x = min_pagerank, y = max_tdg_ascii, z = base_radius, w = selected_idx (<0 none)
};

struct NodeGpu {
    pos_x: f32,
    pos_y: f32,
    pos_z: f32,
    pagerank: f32,
    packed_meta: u32,
    churn_complexity: u32,
    label_off: u32,
    label_len: u32,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var<storage, read> nodes: array<NodeGpu>;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) local_uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32, @builtin(instance_index) iid: u32) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0)
    );
    let n = nodes[iid];
    let tdg_ascii = f32(n.packed_meta & 0xffu);
    let visible = (n.pagerank >= u.filter_params.x) && (tdg_ascii <= u.filter_params.y);
    let uv = corners[vid];
    let r = select(0.0, u.filter_params.z * (0.75 + clamp(n.pagerank * 2.0, 0.0, 1.5)), visible);
    let world = vec3<f32>(n.pos_x, n.pos_y, n.pos_z)
        + u.camera_right.xyz * (uv.x * r)
        + u.camera_up.xyz * (uv.y * r);
    var out: VsOut;
    out.clip_pos = select(vec4<f32>(2.0, 2.0, 2.0, 1.0), u.view_proj * vec4<f32>(world, 1.0), visible);
    out.local_uv = uv;
    let cid = (n.packed_meta >> 8u) & 0xffffu;
    let hue = f32(cid % 6u) / 6.0;
    let is_sel = (u.filter_params.w >= 0.0) && (u32(u.filter_params.w) == iid);
    out.color = select(
        vec4<f32>(0.25 + 0.65 * hue, 0.78 - 0.3 * hue, 0.92, 1.0),
        vec4<f32>(1.0, 0.92, 0.35, 1.0),
        is_sel
    );
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let d2 = dot(in.local_uv, in.local_uv);
    if (d2 > 1.0) {
        discard;
    }
    let nz = sqrt(max(0.0, 1.0 - d2));
    let lit = clamp(0.35 + 0.65 * nz, 0.0, 1.0);
    return vec4<f32>(in.color.rgb * lit, 1.0);
}
"#;

/// WGSL vertex/fragment shader for depth-tested 3D dependency edges.
pub const WGSL_EDGE_SHADER: &str = r#"
struct Uniforms {
    view_proj: mat4x4<f32>,
    camera_right: vec4<f32>,
    camera_up: vec4<f32>,
    filter_params: vec4<f32>,
};

struct NodeGpu {
    pos_x: f32,
    pos_y: f32,
    pos_z: f32,
    pagerank: f32,
    packed_meta: u32,
    churn_complexity: u32,
    label_off: u32,
    label_len: u32,
};

struct EdgeGpu {
    src: u32,
    dst: u32,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var<storage, read> nodes: array<NodeGpu>;
@group(0) @binding(2) var<storage, read> edges: array<EdgeGpu>;

@vertex
fn vs_edge(@builtin(vertex_index) vid: u32, @builtin(instance_index) iid: u32) -> @builtin(position) vec4<f32> {
    let e = edges[iid];
    let n = select(nodes[e.src], nodes[e.dst], vid == 1u);
    return u.view_proj * vec4<f32>(n.pos_x, n.pos_y, n.pos_z, 1.0);
}

@fragment
fn fs_edge() -> @location(0) vec4<f32> {
    return vec4<f32>(0.22, 0.74, 0.97, 0.35);
}
"#;

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let len = dot(v, v).sqrt().max(1e-6);
    [v[0] / len, v[1] / len, v[2] / len]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_camera3d_raycast_and_log_ring() {
        let mut cam = Camera3D::default();
        let nodes = vec![
            Node3d {
                pos: [-1.0, 0.0, 0.0],
                pagerank: 0.4,
                tdg_grade: b'A',
                community_id: 0,
                label: "a.rs".into(),
            },
            Node3d {
                pos: [0.0, 0.5, 0.0],
                pagerank: 0.7,
                tdg_grade: b'A',
                community_id: 1,
                label: "b.rs".into(),
            },
            Node3d {
                pos: [1.0, -0.3, 0.2],
                pagerank: 0.3,
                tdg_grade: b'B',
                community_id: 2,
                label: "c.rs".into(),
            },
        ];

        for (idx, n) in nodes.iter().enumerate() {
            let proj = cam.project(n.pos, 800.0, 600.0).expect("node visible");
            let hit = raycast_node(&cam, proj[0], proj[1], 800.0, 600.0, &nodes, 0.18);
            assert_eq!(hit, Some(idx), "raycast must hit projected 3D node {idx}");
        }

        let before = cam.project(nodes[0].pos, 800.0, 600.0).expect("before");
        cam.orbit(0.4, 0.1);
        cam.pan(0.1, -0.05);
        cam.zoom(0.9);
        let after = cam.project(nodes[0].pos, 800.0, 600.0).expect("after");
        assert_ne!(
            before, after,
            "3D camera orbit/pan/zoom must move projected coordinates"
        );

        let mut ring = LogRing::new();
        for i in 0..(LOG_RING_CAPACITY + 20) {
            ring.push(i as u64, "info", "render", format!("frame \"#{i}\""));
        }
        assert_eq!(ring.len(), LOG_RING_CAPACITY);
        let json = ring.export_json();
        assert!(json.starts_with('[') && json.ends_with(']'));
        assert!(json.contains("\\\"#1043\\\""));
        assert!(!json.contains("\\\"#0\\\""));
    }
}
