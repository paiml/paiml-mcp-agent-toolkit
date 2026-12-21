//! Pure-Rust Canvas2D, WebGL2, and HUD label renderer for `pmat-showcase-wasm`
//! powered by `aprender-present-scene3d` and `web-sys` (#2663).

#![forbid(unsafe_code)]

use crate::models::{
    hex_to_rgb01, is_node_visible, metric_color_hex, rects_overlap, FilterState, ShowcaseInsights,
};
use crate::ShowcaseExplorer3d;
use std::collections::HashMap;
use wasm_bindgen::JsValue;
use web_sys::{
    CanvasRenderingContext2d, WebGl2RenderingContext, WebGlBuffer, WebGlProgram, WebGlShader,
};

const GL_NODE_VS: &str = r#"#version 300 es
in vec2 a_pos; in float a_size; in vec3 a_color; in float a_sel;
uniform vec2 u_res; out vec3 v_color; out float v_sel;
void main() {
  vec2 ndc = (a_pos / u_res) * 2.0 - 1.0;
  gl_Position = vec4(ndc.x, -ndc.y, 0.0, 1.0);
  gl_PointSize = max(4.0, a_size * 2.4);
  v_color = a_color; v_sel = a_sel;
}"#;

const GL_NODE_FS: &str = r#"#version 300 es
precision mediump float; in vec3 v_color; in float v_sel; out vec4 fragColor;
void main() {
  vec2 p = gl_PointCoord * 2.0 - 1.0; float r2 = dot(p, p);
  if (r2 > 1.0) discard;
  vec3 n = normalize(vec3(p.x, -p.y, sqrt(max(0.0, 1.0 - r2))));
  float diff = max(0.28, dot(n, normalize(vec3(-0.4, 0.6, 0.7))));
  float spec = pow(max(0.0, dot(n, normalize(vec3(-0.2, 0.35, 0.9)))), 22.0) * 0.45;
  vec3 col = v_color * diff + vec3(spec);
  if (v_sel > 0.5 && r2 > 0.72) col = vec3(0.99, 0.88, 0.28);
  fragColor = vec4(col, smoothstep(1.0, 0.88, r2));
}"#;

const GL_EDGE_VS: &str = r#"#version 300 es
in vec2 a_pos; uniform vec2 u_res;
void main() { vec2 ndc = (a_pos / u_res) * 2.0 - 1.0; gl_Position = vec4(ndc.x, -ndc.y, 0.0, 1.0); }"#;

const GL_EDGE_FS: &str = r#"#version 300 es
precision mediump float; out vec4 fragColor;
void main() { fragColor = vec4(0.35, 0.62, 0.88, 0.28); }"#;

/// Compiled WebGL2 state for hardware-accelerated 3D sphere/edge rendering.
pub struct WebGl2State {
    pub gl: WebGl2RenderingContext,
    pub node_prog: WebGlProgram,
    pub edge_prog: WebGlProgram,
    pub node_buf: WebGlBuffer,
    pub edge_buf: WebGlBuffer,
}

fn compile_shader(
    gl: &WebGl2RenderingContext,
    kind: u32,
    src: &str,
) -> Result<WebGlShader, String> {
    let sh = gl
        .create_shader(kind)
        .ok_or_else(|| "create_shader failed".to_string())?;
    gl.shader_source(&sh, src);
    gl.compile_shader(&sh);
    if gl
        .get_shader_parameter(&sh, WebGl2RenderingContext::COMPILE_STATUS)
        .as_bool()
        .unwrap_or(false)
    {
        Ok(sh)
    } else {
        let log = gl
            .get_shader_info_log(&sh)
            .unwrap_or_else(|| "shader error".to_string());
        gl.delete_shader(Some(&sh));
        Err(log)
    }
}

fn link_program(gl: &WebGl2RenderingContext, vs: &str, fs: &str) -> Result<WebGlProgram, String> {
    let prog = gl
        .create_program()
        .ok_or_else(|| "create_program failed".to_string())?;
    let v = compile_shader(gl, WebGl2RenderingContext::VERTEX_SHADER, vs)?;
    let f = compile_shader(gl, WebGl2RenderingContext::FRAGMENT_SHADER, fs)?;
    gl.attach_shader(&prog, &v);
    gl.attach_shader(&prog, &f);
    gl.link_program(&prog);
    if gl
        .get_program_parameter(&prog, WebGl2RenderingContext::LINK_STATUS)
        .as_bool()
        .unwrap_or(false)
    {
        Ok(prog)
    } else {
        Err(gl
            .get_program_info_log(&prog)
            .unwrap_or_else(|| "link error".to_string()))
    }
}

/// Initialize a WebGL2 renderer if the browser supports it.
pub fn init_webgl2(gl: WebGl2RenderingContext) -> Result<WebGl2State, String> {
    let node_prog = link_program(&gl, GL_NODE_VS, GL_NODE_FS)?;
    let edge_prog = link_program(&gl, GL_EDGE_VS, GL_EDGE_FS)?;
    let node_buf = gl
        .create_buffer()
        .ok_or_else(|| "node_buf failed".to_string())?;
    let edge_buf = gl
        .create_buffer()
        .ok_or_else(|| "edge_buf failed".to_string())?;
    Ok(WebGl2State {
        gl,
        node_prog,
        edge_prog,
        node_buf,
        edge_buf,
    })
}

fn draw_webgl2_edges(st: &WebGl2State, edges: &[f32], w: f32, h: f32) {
    if edges.len() < 4 {
        return;
    }
    let gl = &st.gl;
    gl.use_program(Some(&st.edge_prog));
    let u_res = gl.get_uniform_location(&st.edge_prog, "u_res");
    gl.uniform2f(u_res.as_ref(), w, h);
    gl.bind_buffer(WebGl2RenderingContext::ARRAY_BUFFER, Some(&st.edge_buf));
    let arr = js_sys::Float32Array::from(edges);
    gl.buffer_data_with_array_buffer_view(
        WebGl2RenderingContext::ARRAY_BUFFER,
        &arr,
        WebGl2RenderingContext::DYNAMIC_DRAW,
    );
    let loc = gl.get_attrib_location(&st.edge_prog, "a_pos");
    if loc >= 0 {
        gl.enable_vertex_attrib_array(loc as u32);
        gl.vertex_attrib_pointer_with_i32(
            loc as u32,
            2,
            WebGl2RenderingContext::FLOAT,
            false,
            0,
            0,
        );
        gl.draw_arrays(WebGl2RenderingContext::LINES, 0, (edges.len() / 2) as i32);
    }
}

fn draw_webgl2_nodes(st: &WebGl2State, packed: &[f32], w: f32, h: f32) {
    if packed.is_empty() {
        return;
    }
    let gl = &st.gl;
    gl.use_program(Some(&st.node_prog));
    let u_res = gl.get_uniform_location(&st.node_prog, "u_res");
    gl.uniform2f(u_res.as_ref(), w, h);
    gl.bind_buffer(WebGl2RenderingContext::ARRAY_BUFFER, Some(&st.node_buf));
    let arr = js_sys::Float32Array::from(packed);
    gl.buffer_data_with_array_buffer_view(
        WebGl2RenderingContext::ARRAY_BUFFER,
        &arr,
        WebGl2RenderingContext::DYNAMIC_DRAW,
    );
    for (name, size, off) in [
        ("a_pos", 2, 0),
        ("a_size", 1, 8),
        ("a_color", 3, 12),
        ("a_sel", 1, 24),
    ] {
        let loc = gl.get_attrib_location(&st.node_prog, name);
        if loc >= 0 {
            gl.enable_vertex_attrib_array(loc as u32);
            gl.vertex_attrib_pointer_with_i32(
                loc as u32,
                size,
                WebGl2RenderingContext::FLOAT,
                false,
                28,
                off,
            );
        }
    }
    gl.draw_arrays(WebGl2RenderingContext::POINTS, 0, (packed.len() / 7) as i32);
}

/// Draw the 3D projected graph using WebGL2 lit-sphere point sprites.
pub fn draw_webgl2(
    st: &WebGl2State,
    explorer: &ShowcaseExplorer3d,
    insights: &ShowcaseInsights,
    filter: &FilterState,
    sel_idx: Option<usize>,
    w: f32,
    h: f32,
) {
    let gl = &st.gl;
    gl.viewport(0, 0, w as i32, h as i32);
    gl.clear_color(0.008, 0.024, 0.09, 1.0);
    gl.clear(WebGl2RenderingContext::COLOR_BUFFER_BIT);
    gl.enable(WebGl2RenderingContext::BLEND);
    gl.blend_func(
        WebGl2RenderingContext::SRC_ALPHA,
        WebGl2RenderingContext::ONE_MINUS_SRC_ALPHA,
    );

    draw_webgl2_edges(st, &explorer.project_edges_2d(w, h), w, h);

    let nodes = explorer.project_nodes_2d(w, h);
    let mut packed: Vec<f32> = Vec::with_capacity(nodes.len());
    for chunk in nodes.chunks_exact(7) {
        let idx = chunk[6] as usize;
        let Some(ins) = insights.nodes_insights.get(idx) else {
            continue;
        };
        if !is_node_visible(filter, ins) {
            continue;
        }
        let rgb = hex_to_rgb01(metric_color_hex(filter, ins, chunk[4] as u16));
        let is_sel = if sel_idx == Some(idx) { 1.0 } else { 0.0 };
        let scale = if is_sel > 0.5 { 1.35 } else { 1.0 };
        packed.extend_from_slice(&[
            chunk[0],
            chunk[1],
            chunk[3] * scale,
            rgb[0],
            rgb[1],
            rgb[2],
            is_sel,
        ]);
    }
    draw_webgl2_nodes(st, &packed, w, h);
}

/// Draw the 3D projected graph onto a 2D `<canvas>` fallback context.
pub fn draw_canvas2d(
    ctx: &CanvasRenderingContext2d,
    explorer: &ShowcaseExplorer3d,
    insights: &ShowcaseInsights,
    filter: &FilterState,
    sel_idx: Option<usize>,
    w: f32,
    h: f32,
) {
    ctx.set_fill_style_str("#020617");
    ctx.fill_rect(0.0, 0.0, f64::from(w), f64::from(h));
    let edges = explorer.project_edges_2d(w, h);
    ctx.set_stroke_style_str("rgba(56, 189, 248, 0.32)");
    ctx.set_line_width(1.25);
    ctx.begin_path();
    for chunk in edges.chunks_exact(4) {
        ctx.move_to(f64::from(chunk[0]), f64::from(chunk[1]));
        ctx.line_to(f64::from(chunk[2]), f64::from(chunk[3]));
    }
    ctx.stroke();

    let nodes = explorer.project_nodes_2d(w, h);
    for chunk in nodes.chunks_exact(7) {
        let idx = chunk[6] as usize;
        let Some(ins) = insights.nodes_insights.get(idx) else {
            continue;
        };
        if !is_node_visible(filter, ins) {
            continue;
        }
        let is_sel = sel_idx == Some(idx);
        let r = f64::from(if is_sel { chunk[3] * 1.4 } else { chunk[3] });
        ctx.begin_path();
        let _ = ctx.arc(
            f64::from(chunk[0]),
            f64::from(chunk[1]),
            r,
            0.0,
            std::f64::consts::TAU,
        );
        ctx.set_fill_style_str(if is_sel {
            "#fde047"
        } else {
            metric_color_hex(filter, ins, chunk[4] as u16)
        });
        ctx.fill();
        if is_sel {
            ctx.set_stroke_style_str("#ffffff");
            ctx.set_line_width(2.5);
            ctx.stroke();
        }
    }
}

fn try_place_label(
    hud: &CanvasRenderingContext2d,
    label: &str,
    pos: [f32; 3],
    bounds: [f32; 2],
    is_sel: bool,
    placed: &mut Vec<[f32; 4]>,
) -> bool {
    let tw = (label.len() as f32) * 6.8 + 10.0;
    let (bx, by) = (pos[0] + pos[2] + 5.0, pos[1] - 9.0);
    if bx < 4.0 || bx + tw > bounds[0] - 4.0 || by < 4.0 || by + 18.0 > bounds[1] - 4.0 {
        return false;
    }
    let rect = [bx, by, bx + tw, by + 18.0];
    if !is_sel && placed.iter().any(|&p| rects_overlap(p, rect)) {
        return false;
    }
    placed.push(rect);
    hud.set_fill_style_str(if is_sel {
        "rgba(253, 224, 71, 0.92)"
    } else {
        "rgba(15, 23, 42, 0.82)"
    });
    hud.fill_rect(f64::from(bx), f64::from(by), f64::from(tw), 18.0);
    hud.set_fill_style_str(if is_sel { "#020617" } else { "#f8fafc" });
    let _ = hud.fill_text(label, f64::from(bx + 5.0), f64::from(by + 13.0));
    true
}

/// Draw non-overlapping floating HUD labels over the 3D scene and return screen coords.
pub fn draw_hud_labels(
    hud: &CanvasRenderingContext2d,
    explorer: &ShowcaseExplorer3d,
    insights: &ShowcaseInsights,
    filter: &FilterState,
    sel_idx: Option<usize>,
    w: f32,
    h: f32,
) -> (Vec<String>, HashMap<usize, [f32; 2]>) {
    hud.clear_rect(0.0, 0.0, f64::from(w), f64::from(h));
    hud.set_font("bold 11px ui-monospace, SFMono-Regular, Menlo, monospace");
    let nodes = explorer.project_nodes_2d(w, h);
    let mut coords = HashMap::with_capacity(nodes.len() / 7);
    let mut placed: Vec<[f32; 4]> = Vec::new();
    let mut labels: Vec<String> = Vec::new();

    for chunk in nodes.chunks_exact(7) {
        let (sx, sy, r, idx) = (chunk[0], chunk[1], chunk[3], chunk[6] as usize);
        coords.insert(idx, [sx, sy]);
        let Some(ins) = insights.nodes_insights.get(idx) else {
            continue;
        };
        if !is_node_visible(filter, ins) {
            continue;
        }
        let is_sel = sel_idx == Some(idx);
        if !is_sel && labels.len() >= 14 && ins.risk_score < 60.0 {
            continue;
        }
        let label = if ins.short_name.is_empty() {
            &ins.path
        } else {
            &ins.short_name
        };
        if try_place_label(hud, label, [sx, sy, r], [w, h], is_sel, &mut placed) {
            labels.push(label.to_string());
        }
    }
    let _ = JsValue::UNDEFINED;
    (labels, coords)
}
