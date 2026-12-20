//! Embedded WebGPU/Canvas2D 3D WASM showcase bundle exporter (`#2632`).
//!
//! Gunzips the verified `pmat_showcase_wasm_bg.wasm.gz` (32 KB) at export time
//! into a plain `.wasm` alongside `pmat_showcase_wasm.js`, `boot.js`, and
//! `index.html` (default-visible static SVG poster on `file://`, live 3D
//! WebGPU -> Canvas2D explorer over `pmat showcase --serve DIR`).

use anyhow::Result;
use flate2::read::GzDecoder;
use std::io::Read;
use std::path::Path;

const EMBEDDED_WASM_GZ: &[u8] = include_bytes!("../assets/showcase/pmat_showcase_wasm_bg.wasm.gz");
const EMBEDDED_WASM_JS: &str = include_str!("../assets/showcase/pmat_showcase_wasm.js");

/// Gunzip the embedded `pmat-showcase-wasm` binary into plain WebAssembly bytes.
pub fn gunzip_showcase_wasm() -> Result<Vec<u8>> {
    let mut decoder = GzDecoder::new(EMBEDDED_WASM_GZ);
    let mut out = Vec::with_capacity(80 * 1024);
    decoder.read_to_end(&mut out)?;
    Ok(out)
}

/// Write `pmat_showcase_wasm_bg.wasm`, `pmat_showcase_wasm.js`, `boot.js`, and `index.html`.
pub fn write_webgpu_explorer_files(
    out_dir: &Path,
    target_name: &str,
    svg_poster: &str,
) -> Result<()> {
    let wasm_bytes = gunzip_showcase_wasm()?;
    std::fs::write(out_dir.join("pmat_showcase_wasm_bg.wasm"), wasm_bytes)?;
    std::fs::write(out_dir.join("pmat_showcase_wasm.js"), EMBEDDED_WASM_JS)?;
    std::fs::write(out_dir.join("boot.js"), BOOT_JS)?;
    let html = build_explorer_index_html(target_name, svg_poster);
    std::fs::write(out_dir.join("index.html"), html)?;
    Ok(())
}

fn build_explorer_index_html(target_name: &str, svg_poster: &str) -> String {
    let safe_title = target_name
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;");
    format!(
        r##"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>PMAT 3D Graph Showcase — {safe_title}</title>
<style>
:root {{ color-scheme: dark; }}
* {{ box-sizing: border-box; }}
body {{ margin: 0; background: #020617; color: #e2e8f0; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }}
header {{ display: flex; flex-wrap: wrap; align-items: center; gap: 0.75rem; padding: 0.75rem 1rem; background: #0f172a; border-bottom: 1px solid #1e293b; }}
header h1 {{ margin: 0; font-size: 1rem; color: #f8fafc; }}
.pill {{ padding: 0.2rem 0.55rem; border-radius: 999px; font-size: 0.75rem; font-weight: 700; background: #1e293b; color: #38bdf8; }}
.controls {{ display: flex; flex-wrap: wrap; gap: 0.75rem; align-items: center; padding: 0.6rem 1rem; background: #0b1220; border-bottom: 1px solid #1e293b; font-size: 0.8rem; }}
label {{ display: inline-flex; align-items: center; gap: 0.4rem; }}
button {{ background: #1e293b; color: #e2e8f0; border: 1px solid #334155; border-radius: 4px; padding: 0.25rem 0.6rem; cursor: pointer; font: inherit; }}
button:hover {{ border-color: #38bdf8; }}
#stage {{ position: relative; width: 100%; height: calc(100vh - 150px); min-height: 420px; background: #020617; }}
#poster-wrap {{ position: absolute; inset: 0; display: flex; flex-direction: column; align-items: center; justify-content: center; padding: 1rem; z-index: 2; }}
#poster-wrap svg {{ max-width: 720px; width: 100%; height: auto; }}
#canvas-host {{ position: absolute; inset: 0; width: 100%; height: 100%; }}
#graph-3d {{ width: 100%; height: 100%; display: block; cursor: grab; }}
#graph-3d:active {{ cursor: grabbing; }}
footer {{ display: flex; flex-wrap: wrap; justify-content: space-between; gap: 0.75rem; padding: 0.5rem 1rem; background: #0f172a; border-top: 1px solid #1e293b; font-size: 0.8rem; }}
#log-drawer {{ display: none; max-height: 180px; overflow: auto; background: #0b1220; border-top: 1px solid #1e293b; padding: 0.5rem 1rem; font-size: 0.75rem; white-space: pre-wrap; }}
</style>
</head>
<body>
<header>
  <h1>PMAT 3D Graph Explorer &mdash; {safe_title}</h1>
  <span id="tier-badge" class="pill">tier: svg</span>
  <span id="stats-badge" class="pill">nodes: -</span>
  <span id="fps-badge" class="pill">cpu: - ms</span>
  <output id="sr-status" aria-live="polite" style="font-size:0.75rem;color:#94a3b8"></output>
  <a href="showcase.html" style="margin-left:auto;color:#38bdf8;font-size:0.8rem">Static Report</a>
</header>
<div class="controls">
  <label>TDG Floor <input id="tdg-slider" type="range" min="65" max="70" value="70"><span id="tdg-val">F</span></label>
  <label>Min PageRank <input id="pr-slider" type="range" min="0" max="100" value="0"><span id="pr-val">0.000</span></label>
  <button id="btn-reset" type="button">Reset 3D Camera</button>
  <button id="btn-logs" type="button">Log Drawer</button>
  <button id="btn-export-logs" type="button">Export JSON Log</button>
  <span style="color:#94a3b8">Drag: 3D Orbit · Shift+Drag: Pan · Wheel: Zoom · Click: Inspect Node</span>
</div>
<div id="stage">
  <div id="poster-wrap">{svg_poster}</div>
  <div id="canvas-host"><canvas id="graph-3d" width="1280" height="720"></canvas></div>
</div>
<footer>
  <div id="inspector">Click any 3D node to inspect (file:line, TDG grade, PageRank, community)</div>
</footer>
<pre id="log-drawer"></pre>
<script type="module" src="./boot.js"></script>
</body>
</html>
"##
    )
}

const BOOT_JS: &str = r#"import init, { ShowcaseExplorer3d } from './pmat_showcase_wasm.js';

const COLORS = ['#38bdf8', '#34d399', '#f59e0b', '#a78bfa', '#f472b6', '#fb7185'];

async function boot() {
  if (location.protocol === 'file:') return;
  const statusEl = document.getElementById('sr-status');
  const tierEl = document.getElementById('tier-badge');
  const statsEl = document.getElementById('stats-badge');
  const fpsEl = document.getElementById('fps-badge');
  const inspEl = document.getElementById('inspector');
  const drawerEl = document.getElementById('log-drawer');
  const host = document.getElementById('canvas-host');
  let canvas = document.getElementById('graph-3d');

  try {
    await init('./pmat_showcase_wasm_bg.wasm');
    const resp = await fetch('./graph.pmat-graph.bin');
    if (!resp.ok) throw new Error('HTTP ' + resp.status);
    const bin = new Uint8Array(await resp.arrayBuffer());

    let gpuState = null;
    const force2d = new URLSearchParams(location.search).get('tier') === 'canvas2d';
    if (!force2d && navigator.gpu) {
      try {
        const adapter = await navigator.gpu.requestAdapter();
        if (adapter) {
          const device = await adapter.requestDevice();
          const ctx = canvas.getContext('webgpu');
          const fmt = navigator.gpu.getPreferredCanvasFormat();
          ctx.configure({ device, format: fmt, alphaMode: 'opaque' });
          gpuState = initWebGpu(device, ctx, fmt, bin);
        }
      } catch (_) { gpuState = null; }
    }

    const initialTier = gpuState ? 'webgpu' : 'canvas2d';
    const explorer = new ShowcaseExplorer3d(initialTier);
    explorer.load_graph_bin(bin, BigInt(Date.now()));
    document.getElementById('poster-wrap').style.display = 'none';
    tierEl.textContent = 'tier: ' + explorer.active_tier();
    statusEl.textContent = '3D explorer active (' + explorer.active_tier() + ')';

    let ctx2d = gpuState ? null : canvas.getContext('2d');
    if (gpuState) {
      gpuState.device.lost.then((info) => {
        explorer.on_device_lost(BigInt(Date.now()), info.message || 'lost');
        gpuState = null;
        const fresh = document.createElement('canvas');
        fresh.id = 'graph-3d';
        host.replaceChildren(fresh);
        canvas = fresh;
        ctx2d = canvas.getContext('2d');
        bindPointer(canvas, explorer, inspEl, render);
        tierEl.textContent = 'tier: ' + explorer.active_tier();
        statusEl.textContent = 'Fallback to Canvas2D after WebGPU device.lost';
        render();
      });
    }

    function resize() {
      const rect = host.getBoundingClientRect();
      const dpr = Math.min(window.devicePixelRatio || 1, 2);
      canvas.width = Math.max(1, Math.floor(rect.width * dpr));
      canvas.height = Math.max(1, Math.floor(rect.height * dpr));
      if (gpuState) gpuState.depth = null;
      render();
    }

    let minPr = 0.0, maxTdg = 70, selIdx = -1;
    function render() {
      const t0 = performance.now();
      const w = canvas.width, h = canvas.height;
      if (gpuState) {
        drawWebGpu(gpuState, explorer, w, h, minPr, maxTdg, selIdx);
      } else if (ctx2d) {
        drawCanvas2d(ctx2d, explorer, w, h);
      }
      const ms = (performance.now() - t0).toFixed(2);
      fpsEl.textContent = 'cpu: ' + ms + ' ms';
      statsEl.textContent = 'nodes: ' + explorer.visible_node_count();
    }

    bindPointer(canvas, explorer, inspEl, (picked) => {
      if (typeof picked === 'number') selIdx = picked;
      render();
    });

    const tdgSlider = document.getElementById('tdg-slider');
    const tdgVal = document.getElementById('tdg-val');
    tdgSlider.addEventListener('input', () => {
      maxTdg = Number(tdgSlider.value);
      tdgVal.textContent = String.fromCharCode(maxTdg);
      explorer.set_min_tdg_grade(maxTdg, BigInt(Date.now()));
      render();
    });

    const prSlider = document.getElementById('pr-slider');
    const prVal = document.getElementById('pr-val');
    prSlider.addEventListener('input', () => {
      minPr = Number(prSlider.value) / 1000.0;
      prVal.textContent = minPr.toFixed(3);
      explorer.set_min_pagerank(minPr, BigInt(Date.now()));
      render();
    });

    document.getElementById('btn-reset').addEventListener('click', () => {
      explorer.reset_camera(BigInt(Date.now()));
      render();
    });
    document.getElementById('btn-logs').addEventListener('click', () => {
      const open = drawerEl.style.display === 'block';
      drawerEl.style.display = open ? 'none' : 'block';
      if (!open) drawerEl.textContent = explorer.export_logs_json();
    });
    document.getElementById('btn-export-logs').addEventListener('click', () => {
      const blob = new Blob([explorer.export_logs_json()], { type: 'application/json' });
      const a = document.createElement('a');
      a.href = URL.createObjectURL(blob);
      a.download = 'pmat-showcase-logs.json';
      a.click();
    });

    window.addEventListener('resize', resize);
    resize();
  } catch (err) {
    statusEl.textContent = 'Fallback to static SVG poster: ' + err;
  }
}

function bindPointer(canvas, explorer, inspEl, onUpdate) {
  let dragging = false, moved = false, lx = 0, ly = 0;
  canvas.addEventListener('pointerdown', (e) => {
    dragging = true; moved = false; lx = e.clientX; ly = e.clientY;
    canvas.setPointerCapture(e.pointerId);
  });
  canvas.addEventListener('pointermove', (e) => {
    if (!dragging) return;
    const dx = e.clientX - lx, dy = e.clientY - ly;
    lx = e.clientX; ly = e.clientY;
    if (Math.abs(dx) + Math.abs(dy) > 1) moved = true;
    if (e.shiftKey || e.buttons === 2) {
      explorer.pan(-dx * 0.005, dy * 0.005, BigInt(Date.now()));
    } else {
      explorer.orbit(-dx * 0.008, dy * 0.008, BigInt(Date.now()));
    }
    onUpdate();
  });
  canvas.addEventListener('pointerup', (e) => {
    dragging = false;
    if (!moved) {
      const rect = canvas.getBoundingClientRect();
      const dpr = canvas.width / Math.max(1, rect.width);
      const sx = (e.clientX - rect.left) * dpr;
      const sy = (e.clientY - rect.top) * dpr;
      const idx = explorer.pick_node(sx, sy, canvas.width, canvas.height, BigInt(Date.now()));
      inspEl.textContent = idx >= 0 ? explorer.node_summary(idx) : 'No node selected';
      onUpdate(idx);
    }
  });
  canvas.addEventListener('wheel', (e) => {
    e.preventDefault();
    explorer.zoom(e.deltaY > 0 ? 1.1 : 0.91, BigInt(Date.now()));
    onUpdate();
  }, { passive: false });
}

function drawCanvas2d(ctx, explorer, w, h) {
  ctx.fillStyle = '#020617';
  ctx.fillRect(0, 0, w, h);
  const edges = explorer.project_edges_2d(w, h);
  ctx.strokeStyle = 'rgba(56, 189, 248, 0.28)';
  ctx.lineWidth = 1.25;
  ctx.beginPath();
  for (let i = 0; i < edges.length; i += 4) {
    ctx.moveTo(edges[i], edges[i + 1]);
    ctx.lineTo(edges[i + 2], edges[i + 3]);
  }
  ctx.stroke();

  const nodes = explorer.project_nodes_2d(w, h);
  for (let i = 0; i < nodes.length; i += 7) {
    const sx = nodes[i], sy = nodes[i + 1], r = nodes[i + 3], cid = nodes[i + 4] | 0, sel = nodes[i + 5] > 0.5;
    ctx.beginPath();
    ctx.arc(sx, sy, sel ? r * 1.35 : r, 0, Math.PI * 2);
    ctx.fillStyle = sel ? '#fde047' : COLORS[cid % COLORS.length];
    ctx.fill();
    if (sel) {
      ctx.strokeStyle = '#ffffff';
      ctx.lineWidth = 2;
      ctx.stroke();
    }
  }
}

function initWebGpu(device, ctx, format, bin) {
  const dv = new DataView(bin.buffer, bin.byteOffset, bin.byteLength);
  const nodeCount = dv.getUint32(44, true);
  const edgeCount = dv.getUint32(48, true);
  const nodesBytes = bin.subarray(60, 60 + nodeCount * 32);
  const edgesBytes = bin.subarray(60 + nodeCount * 32, 60 + nodeCount * 32 + edgeCount * 8);

  const uniformBuf = device.createBuffer({ size: 112, usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST });
  const nodeBuf = device.createBuffer({ size: Math.max(32, nodesBytes.byteLength), usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST });
  device.queue.writeBuffer(nodeBuf, 0, nodesBytes);
  const edgeBuf = device.createBuffer({ size: Math.max(8, edgesBytes.byteLength), usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST });
  if (edgesBytes.byteLength > 0) device.queue.writeBuffer(edgeBuf, 0, edgesBytes);

  const sphereMod = device.createShaderModule({ code: ShowcaseExplorer3d.wgsl_sphere_shader() });
  const edgeMod = device.createShaderModule({ code: ShowcaseExplorer3d.wgsl_edge_shader() });

  const spherePipe = device.createRenderPipeline({
    layout: 'auto',
    vertex: { module: sphereMod, entryPoint: 'vs_main' },
    fragment: { module: sphereMod, entryPoint: 'fs_main', targets: [{ format }] },
    primitive: { topology: 'triangle-list' },
    depthStencil: { format: 'depth24plus', depthWriteEnabled: true, depthCompare: 'less' },
  });
  const edgePipe = device.createRenderPipeline({
    layout: 'auto',
    vertex: { module: edgeMod, entryPoint: 'vs_edge' },
    fragment: { module: edgeMod, entryPoint: 'fs_edge', targets: [{ format }] },
    primitive: { topology: 'line-list' },
    depthStencil: { format: 'depth24plus', depthWriteEnabled: false, depthCompare: 'less' },
  });

  const sphereBG = device.createBindGroup({
    layout: spherePipe.getBindGroupLayout(0),
    entries: [{ binding: 0, resource: { buffer: uniformBuf } }, { binding: 1, resource: { buffer: nodeBuf } }],
  });
  const edgeBG = device.createBindGroup({
    layout: edgePipe.getBindGroupLayout(0),
    entries: [
      { binding: 0, resource: { buffer: uniformBuf } },
      { binding: 1, resource: { buffer: nodeBuf } },
      { binding: 2, resource: { buffer: edgeBuf } },
    ],
  });

  return { device, ctx, uniformBuf, spherePipe, edgePipe, sphereBG, edgeBG, nodeCount, edgeCount, depth: null };
}

function drawWebGpu(g, explorer, w, h, minPr, maxTdg, selIdx) {
  if (!g.depth || g.depth.width !== w || g.depth.height !== h) {
    if (g.depth) g.depth.destroy();
    g.depth = g.device.createTexture({ size: [w, h], format: 'depth24plus', usage: GPUTextureUsage.RENDER_ATTACHMENT });
  }
  const u = new Float32Array(28);
  u.set(explorer.view_proj_flat(w / Math.max(1, h)), 0);
  const ru = explorer.camera_right_up();
  u.set([ru[0], ru[1], ru[2], 0], 16);
  u.set([ru[3], ru[4], ru[5], 0], 20);
  u.set([minPr, maxTdg, 0.14, selIdx], 24);
  g.device.queue.writeBuffer(g.uniformBuf, 0, u);

  const enc = g.device.createCommandEncoder();
  const pass = enc.beginRenderPass({
    colorAttachments: [{ view: g.ctx.getCurrentTexture().createView(), loadOp: 'clear', clearValue: { r: 0.008, g: 0.024, b: 0.09, a: 1 }, storeOp: 'store' }],
    depthStencilAttachment: { view: g.depth.createView(), depthClearValue: 1.0, depthLoadOp: 'clear', depthStoreOp: 'store' },
  });
  if (g.edgeCount > 0) {
    pass.setPipeline(g.edgePipe);
    pass.setBindGroup(0, g.edgeBG);
    pass.draw(2, g.edgeCount);
  }
  if (g.nodeCount > 0) {
    pass.setPipeline(g.spherePipe);
    pass.setBindGroup(0, g.sphereBG);
    pass.draw(6, g.nodeCount);
  }
  pass.end();
  g.device.queue.submit([enc.finish()]);
}

boot();
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_embedded_wasm_gunzip_valid_magic_and_size() {
        let bytes = gunzip_showcase_wasm().expect("gunzip embedded showcase wasm");
        assert!(bytes.len() > 1024, "decompressed wasm must be non-trivial");
        assert_eq!(&bytes[..4], b"\0asm", "must start with WebAssembly magic");
        assert!(
            EMBEDDED_WASM_GZ.len() <= 64 * 1024,
            "gzipped wasm must stay <= 64 KB, got {}",
            EMBEDDED_WASM_GZ.len()
        );
    }
}
