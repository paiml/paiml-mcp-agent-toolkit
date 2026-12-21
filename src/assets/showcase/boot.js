/**
 * Minimal ES module bootstrap for the pure-Rust `pmat-showcase-wasm` 3D cockpit
 * powered by `aprender-present-{scene3d,core,widgets}` (#2663).
 * @module boot
 */
import init, { mount_showcase } from './pmat_showcase_wasm.js';

/** Boot the WASM cockpit when served over HTTP(S). */
async function boot() {
  if (location.protocol === 'file:') return;
  try {
    await init('./pmat_showcase_wasm_bg.wasm');
    await mount_showcase();
  } catch (err) {
    const el = document.getElementById('sr-status');
    if (el) el.textContent = 'Fallback to static SVG poster: ' + err;
  }
}

boot();
