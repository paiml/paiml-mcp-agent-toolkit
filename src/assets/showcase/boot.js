import init, { ShowcaseExplorer3d } from './pmat_showcase_wasm.js';

const COMM_COLORS = ['#38bdf8', '#34d399', '#f59e0b', '#a78bfa', '#f472b6', '#fb7185'];
const TDG_COLORS = { A: '#34d399', B: '#38bdf8', C: '#f59e0b', D: '#f97316', F: '#ef4444' };
const TDG_RANK = { A: 0, B: 1, C: 2, D: 3, F: 4 };
const TDG_STEPS = [
  { label: 'All (A-F)', minRank: 0 },
  { label: 'B-F', minRank: 1 },
  { label: 'C-F', minRank: 2 },
  { label: 'D-F', minRank: 3 },
  { label: 'F Only', minRank: 4 },
];
const CHAPTER_NAMES = [
  '1/6 Overview & TDG Risk Map',
  '2/6 Top Risk Hotspot Fly-To',
  '3/6 Blast Radius & Callers',
  '4/6 TDG Quality Floor Sweep',
  '5/6 Architectural Spine',
  '6/6 Action Queue & Receipt',
];

function getDomElements() {
  const hud = document.getElementById('hud-overlay');
  return {
    statusEl: document.getElementById('sr-status'),
    tierEl: document.getElementById('tier-badge'),
    statsEl: document.getElementById('stats-badge'),
    debtEl: document.getElementById('debt-badge'),
    proofEl: document.getElementById('proof-badge'),
    fpsEl: document.getElementById('fps-badge'),
    inspEl: document.getElementById('inspector'),
    queueEl: document.getElementById('action-queue'),
    drawerEl: document.getElementById('log-drawer'),
    searchEl: document.getElementById('search-node'),
    colorSel: document.getElementById('color-mode'),
    proofSel: document.getElementById('proof-filter'),
    hopsSel: document.getElementById('rag-hops'),
    host: document.getElementById('canvas-host'),
    canvas: document.getElementById('graph-3d'),
    hud,
    hudCtx: hud.getContext('2d'),
  };
}

function buildAdjacency(bin) {
  const dv = new DataView(bin.buffer, bin.byteOffset, bin.byteLength);
  const nodeCount = dv.getUint32(44, true);
  const edgeCount = dv.getUint32(48, true);
  const callersOf = Array.from({ length: nodeCount }, () => []);
  const calleesOf = Array.from({ length: nodeCount }, () => []);
  const edgesBase = 60 + nodeCount * 32;
  for (let i = 0; i < edgeCount; i++) {
    const src = dv.getUint32(edgesBase + i * 8, true);
    const dst = dv.getUint32(edgesBase + i * 8 + 4, true);
    if (src < nodeCount && dst < nodeCount) {
      calleesOf[src].push(dst);
      callersOf[dst].push(src);
    }
  }
  return { nodeCount, edgeCount, callersOf, calleesOf };
}

async function tryInitWebGpu(canvas, bin, gpuErrors) {
  if (!navigator.gpu) return { gpuState: null, reason: 'navigator.gpu unavailable in this browser' };
  try {
    const adapter = await navigator.gpu.requestAdapter();
    if (!adapter) return { gpuState: null, reason: 'navigator.gpu.requestAdapter() returned null' };
    const device = await adapter.requestDevice();
    device.addEventListener('uncapturederror', (e) => gpuErrors.push(String(e.error?.message || e)));
    const ctx = canvas.getContext('webgpu');
    if (!ctx) return { gpuState: null, reason: 'canvas.getContext("webgpu") returned null' };
    const fmt = navigator.gpu.getPreferredCanvasFormat();
    ctx.configure({ device, format: fmt, alphaMode: 'opaque' });
    return { gpuState: initWebGpu(device, ctx, fmt, bin), reason: null };
  } catch (err) {
    const msg = String(err?.message || err || 'unknown WebGPU init error');
    gpuErrors.push('webgpu-init: ' + msg);
    return { gpuState: null, reason: 'WebGPU init error: ' + msg };
  }
}

function tryInitWebGl2(canvas, gpuErrors, prevReason) {
  try {
    const gl = canvas.getContext('webgl2', { antialias: true, preserveDrawingBuffer: true });
    if (gl) return { glState: initWebGl2(gl), reason: prevReason };
    const suffix = 'webgl2 context unavailable';
    return { glState: null, reason: prevReason ? (prevReason + '; ' + suffix) : suffix };
  } catch (err) {
    const msg = String(err?.message || err || 'unknown WebGL2 init error');
    gpuErrors.push('webgl2-init: ' + msg);
    const note = 'WebGL2 init error: ' + msg;
    return { glState: null, reason: prevReason ? (prevReason + '; ' + note) : note };
  }
}

async function initRendererTier(canvas, bin, gpuErrors) {
  const tierParam = new URLSearchParams(location.search).get('tier');
  if (tierParam === 'canvas2d') {
    return { gpuState: null, glState: null, reason: 'forced via ?tier=canvas2d' };
  }
  let gpuState = null;
  let reason = tierParam === 'webgl2' ? 'forced via ?tier=webgl2' : null;
  if (tierParam !== 'webgl2') {
    const res = await tryInitWebGpu(canvas, bin, gpuErrors);
    gpuState = res.gpuState;
    reason = res.reason;
  }
  if (gpuState) return { gpuState, glState: null, reason: null };
  const glRes = tryInitWebGl2(canvas, gpuErrors, reason);
  return { gpuState: null, glState: glRes.glState, reason: glRes.reason };
}

function tierColorByThresholds(val, high, mid, low) {
  if (val >= high) return '#ef4444';
  if (val >= mid) return '#f59e0b';
  return val > low ? '#38bdf8' : '#34d399';
}

const COLOR_HANDLERS = {
  community: (app, ins, cid) => COMM_COLORS[(cid ?? ins.community ?? 0) % COMM_COLORS.length],
  proof: (_app, ins) => (ins.lean_proven ? '#fde047' : (ins.contract_bound ? '#34d399' : '#475569')),
  churn: (app, ins) => tierColorByThresholds((ins.churn || 0) / app.maxRepoChurn, 0.6, 0.3, 0),
  satd: (_app, ins) => tierColorByThresholds(ins.satd || 0, 5, 2, 0),
  dup: (_app, ins) => tierColorByThresholds(ins.dup_pct || 0, 25, 10, 0),
  loc: (_app, ins) => tierColorByThresholds(ins.loc || 0, 500, 250, 99),
  complexity: (_app, ins) => tierColorByThresholds(ins.complexity || 0, 40, 20, 9),
};

function metricColorHex(app, ins, cid) {
  if (!ins) return '#38bdf8';
  const fn = COLOR_HANDLERS[app.colorMode];
  return fn ? fn(app, ins, cid) : (TDG_COLORS[ins.tdg_grade] || '#38bdf8');
}

function metricBucketAscii(app, ins) {
  if (!ins) return 65;
  if (app.colorMode === 'tdg') return ins.tdg_ascii || 65;
  const map = { '#ef4444': 70, '#f59e0b': 67, '#38bdf8': 66 };
  return map[metricColorHex(app, ins, ins.community)] || 65;
}

function matchesProofFilter(proofFilter, ins) {
  if (proofFilter === 'contract') return Boolean(ins.contract_bound);
  if (proofFilter === 'lean') return Boolean(ins.lean_proven);
  if (proofFilter === 'unproven') return !ins.contract_bound && !ins.lean_proven;
  return true;
}

const NUMERIC_FILTER_SPECS = [
  ['pagerank', 'minPr'],
  ['churn', 'minChurn'],
  ['satd', 'minSatd'],
  ['dup_pct', 'minDup'],
  ['loc', 'minLoc'],
  ['complexity', 'minCyc'],
];

function passesNumericThresholds(app, ins) {
  const rank = TDG_RANK[ins.tdg_grade] ?? 0;
  if (rank < app.minDebtRank) return false;
  return NUMERIC_FILTER_SPECS.every(([field, minKey]) => Number(ins[field] || 0) >= app[minKey]);
}

function isNodeVisible(app, idx) {
  const ins = app.insights.nodes_insights?.[idx];
  if (!ins) return true;
  if (app.ragSubgraphSet !== null && !app.ragSubgraphSet.has(idx)) return false;
  return matchesProofFilter(app.proofFilter, ins) && passesNumericThresholds(app, ins);
}

function hasActiveFilters(app) {
  const nums = [app.minDebtRank, app.minChurn, app.minSatd, app.minDup, app.minLoc, app.minCyc, app.minPr];
  return nums.some((v) => v > 0) || app.proofFilter !== 'all' || app.ragSubgraphSet !== null;
}

function recordEvent(app, kind, detail) {
  app.sessionEvents.push({ ts: Date.now(), kind, detail });
  if (app.sessionEvents.length > 512) app.sessionEvents.splice(1, app.sessionEvents.length - 512);
}

function buildMergedLogsJson(app) {
  let wasmLogs = [];
  try { wasmLogs = JSON.parse(app.explorer.export_logs_json()); } catch (_) {}
  return JSON.stringify({
    tier: app.explorer.active_tier(),
    node_count: app.nodeCount,
    edge_count: app.edgeCount,
    session_events: app.sessionEvents,
    recent_wasm_events: Array.isArray(wasmLogs) ? wasmLogs.slice(-64) : [],
  }, null, 2);
}

function proofBadgeTag(ins) {
  if (ins.lean_proven) return ' [LEAN PROVEN]';
  return ins.contract_bound ? ' [CONTRACT]' : '';
}

function buildCmdBox(ins) {
  const cmdBox = document.createElement('div');
  cmdBox.className = 'cmd-box';
  const code = document.createElement('code');
  code.tabIndex = 0;
  code.textContent = ins.action_cmd;
  const copyBtn = document.createElement('button');
  copyBtn.type = 'button';
  copyBtn.textContent = 'Copy';
  copyBtn.addEventListener('click', () => {
    navigator.clipboard?.writeText(ins.action_cmd).catch(() => {});
    copyBtn.textContent = 'Copied';
    setTimeout(() => { copyBtn.textContent = 'Copy'; }, 1200);
  });
  cmdBox.append(code, copyBtn);
  return cmdBox;
}

function appendCallerChips(app, callers) {
  if (callers.length === 0) return;
  const lbl = document.createElement('div');
  lbl.className = 'card-meta';
  lbl.textContent = 'Blast Radius — Direct Callers (' + callers.length + '):';
  const chips = document.createElement('div');
  chips.className = 'chip-list';
  for (const cid of callers.slice(0, 8)) {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'chip';
    b.textContent = app.insights.nodes_insights[cid]?.short_name || ('#' + cid);
    b.addEventListener('click', () => selectNode(app, cid));
    chips.appendChild(b);
  }
  app.dom.inspEl.append(lbl, chips);
}

function renderInspector(app) {
  const ins = app.insights.nodes_insights?.[app.selIdx];
  const inspEl = app.dom.inspEl;
  inspEl.replaceChildren();
  if (!ins) {
    const t = document.createElement('div');
    t.className = 'card-title';
    t.textContent = 'No node selected';
    inspEl.appendChild(t);
    return;
  }
  inspEl.className = 'card grade-' + ins.tdg_grade;
  const title = document.createElement('div');
  title.className = 'card-title';
  const hiddenNote = isNodeVisible(app, app.selIdx) ? '' : '  (hidden by filter)';
  title.textContent = ins.path + '  [TDG ' + ins.tdg_grade + ']' + proofBadgeTag(ins) + hiddenNote;
  const meta = document.createElement('div');
  meta.className = 'card-meta';
  const contractsNote = (ins.contracts?.length > 0) ? (' · Contracts: ' + ins.contracts.join(', ')) : ' · Contracts: none (unproven)';
  meta.textContent = 'LOC: ' + ins.loc + ' · Cyc: ' + ins.complexity + ' · Churn: ' + (ins.churn || 0)
    + ' · SATD: ' + ins.satd + ' · Dup: ' + (ins.dup_pct || 0).toFixed(1) + '% · Callers: ' + ins.fan_in + ' · Comm: ' + ins.community + contractsNote;
  const act = document.createElement('div');
  act.className = 'card-action';
  act.textContent = 'Action: ' + ins.action_title;
  inspEl.append(title, meta, act, buildCmdBox(ins));
  appendCallerChips(app, app.callersOf[app.selIdx] || []);
}

function makeQueueCard(app, ins, titleText, metaText) {
  const card = document.createElement('div');
  card.className = 'card grade-' + ins.tdg_grade + (ins.id === app.selIdx ? ' active' : '');
  card.tabIndex = 0;
  const t = document.createElement('div');
  t.className = 'card-title';
  t.textContent = titleText;
  const m = document.createElement('div');
  m.className = 'card-meta';
  m.textContent = metaText;
  const a = document.createElement('div');
  a.className = 'card-action';
  a.textContent = ins.action_title;
  card.append(t, m, a);
  card.addEventListener('click', () => selectNode(app, ins.id));
  card.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); selectNode(app, ins.id); }
  });
  return card;
}

function renderRagQueue(app) {
  for (const m of app.ragMatches) {
    const ins = app.insights.nodes_insights?.[m.id];
    if (!ins || !isNodeVisible(app, ins.id)) continue;
    const title = '[RAG ' + m.score.toFixed(2) + ' · ' + ins.tdg_grade + '] ' + ins.short_name + proofBadgeTag(ins);
    const syms = (m.matched_symbols?.length > 0) ? ('syms: ' + m.matched_symbols.join(', ') + ' · ') : '';
    const meta = syms + ins.loc + ' LOC · cyc ' + ins.complexity + ' · ' + ins.fan_in + ' callers';
    app.dom.queueEl.appendChild(makeQueueCard(app, ins, title, meta));
  }
}

function filterQueueList(app, q) {
  const visibleAll = (app.insights.nodes_insights || []).filter((n) => isNodeVisible(app, n.id));
  if (!q) return visibleAll.slice().sort((a, b) => b.risk_score - a.risk_score).slice(0, 20);
  return visibleAll
    .filter((n) => n.path.toLowerCase().includes(q) || (n.symbols || []).some((s) => s.toLowerCase().includes(q)))
    .slice(0, 25);
}

function renderActionQueue(app, filterText) {
  const queueEl = app.dom.queueEl;
  queueEl.replaceChildren();
  if (app.ragMatches?.length > 0) { renderRagQueue(app); return; }
  const list = filterQueueList(app, (filterText || '').trim().toLowerCase());
  if (list.length === 0) {
    const empty = document.createElement('div');
    empty.className = 'card';
    empty.textContent = 'No files match the current filter criteria. Adjust sliders or click Clear Filters.';
    queueEl.appendChild(empty);
    return;
  }
  for (const ins of list) {
    const title = '[' + ins.tdg_grade + '] ' + ins.short_name + proofBadgeTag(ins);
    const meta = ins.loc + ' LOC · cyc ' + ins.complexity + ' · churn ' + (ins.churn || 0)
      + ' · SATD ' + ins.satd + ' · dup ' + (ins.dup_pct || 0).toFixed(0) + '% · ' + ins.fan_in + ' callers';
    queueEl.appendChild(makeQueueCard(app, ins, title, meta));
  }
}

function selectNode(app, idx) {
  if (idx < 0 || idx >= app.nodeCount) return;
  app.selIdx = idx;
  recordEvent(app, 'select', app.insights.nodes_insights?.[idx]?.path || ('#' + idx));
  renderInspector(app);
  renderActionQueue(app, app.dom.searchEl.value);
  renderFrame(app);
}

function syncGpuNodeBuffer(app) {
  if (!app.gpuState?.baseNodesBytes) return;
  const copy = new Uint8Array(app.gpuState.baseNodesBytes);
  const view = new DataView(copy.buffer, copy.byteOffset, copy.byteLength);
  for (let i = 0; i < app.nodeCount; i++) {
    const off = i * 32;
    if (!isNodeVisible(app, i)) view.setFloat32(off + 12, -1.0, true);
    const ins = app.insights.nodes_insights?.[i];
    if (ins) {
      const ascii = metricBucketAscii(app, ins);
      const comm = app.colorMode === 'community' ? (ins.community || 0) : 0;
      view.setUint32(off + 16, (ascii & 0xff) | ((comm & 0xffff) << 8), true);
    }
  }
  app.gpuState.device.queue.writeBuffer(app.gpuState.nodeBuf, 0, copy);
}

function rectsOverlap(a, b) {
  return a.x < b.x + b.w + 4 && a.x + a.w + 4 > b.x && a.y < b.y + b.h + 2 && a.y + a.h + 2 > b.y;
}

function tryPlaceHudLabel(app, hudCtx, w, h, sx, sy, r, idx, placed) {
  const ins = app.insights.nodes_insights?.[idx];
  if (!ins) return;
  const txt = '[' + ins.tdg_grade + '] ' + ins.short_name;
  const tw = hudCtx.measureText(txt).width + 10;
  const lx = Math.max(4, Math.min(w - tw - 4, sx + r + 5));
  const ly = Math.max(4, Math.min(h - 22, sy - 9));
  const box = { x: lx, y: ly, w: tw, h: 18 };
  if (placed.some((p) => rectsOverlap(box, p))) return;
  placed.push(box);
  hudCtx.fillStyle = idx === app.selIdx ? 'rgba(253,224,71,0.92)' : 'rgba(15,23,42,0.84)';
  hudCtx.fillRect(box.x, box.y, box.w, box.h);
  hudCtx.fillStyle = idx === app.selIdx ? '#020617' : metricColorHex(app, ins, ins.community);
  hudCtx.fillText(txt, box.x + 5, box.y + 13);
  app.lastHudLabels.push({ idx, text: txt, x: box.x, y: box.y, w: box.w, h: box.h });
}

function drawHudLabels(app, w, h) {
  const hudCtx = app.dom.hudCtx;
  hudCtx.clearRect(0, 0, w, h);
  app.lastHudLabels = [];
  app.lastScreenCoords = new Map();
  const rect = app.dom.canvas.getBoundingClientRect();
  const dprX = w / Math.max(1, rect.width);
  const dprY = h / Math.max(1, rect.height);
  const nodes = app.explorer.project_nodes_2d(w, h);
  const focusSet = new Set([
    app.selIdx,
    ...(app.insights.top_actions || []).slice(0, 10),
    ...(app.callersOf[app.selIdx] || []),
    ...(app.calleesOf[app.selIdx] || []),
  ]);
  const placed = [];
  hudCtx.font = 'bold 12px ui-monospace, SFMono-Regular, Menlo, monospace';
  for (let i = 0; i < nodes.length; i += 7) {
    const idx = nodes[i + 6] | 0;
    if (!isNodeVisible(app, idx)) continue;
    app.lastScreenCoords.set(idx, { x: rect.left + nodes[i] / dprX, y: rect.top + nodes[i + 1] / dprY });
    if (focusSet.has(idx)) tryPlaceHudLabel(app, hudCtx, w, h, nodes[i], nodes[i + 1], nodes[i + 3], idx, placed);
  }
}

function renderActiveTier(app, w, h) {
  const colorFn = (ins, cid) => metricColorHex(app, ins, cid);
  const visFn = (idx) => isNodeVisible(app, idx);
  if (app.gpuState) {
    syncGpuNodeBuffer(app);
    drawWebGpu(app.gpuState, app.explorer, w, h, app.minPr, app.maxTdg, app.selIdx);
  } else if (app.glState) {
    drawWebGl2(app.glState, app.explorer, app.insights, w, h, colorFn, app.selIdx, visFn);
  } else if (app.ctx2d) {
    drawCanvas2d(app.ctx2d, app.explorer, app.insights, w, h, colorFn, app.selIdx, visFn);
  }
}

function renderFrame(app) {
  const t0 = performance.now();
  const w = app.dom.canvas.width, h = app.dom.canvas.height;
  const visibleCount = (app.insights.nodes_insights || []).filter((n) => isNodeVisible(app, n.id)).length;
  renderActiveTier(app, w, h);
  drawHudLabels(app, w, h);
  app.dom.fpsEl.textContent = 'cpu: ' + (performance.now() - t0).toFixed(2) + ' ms';
  const totalRepo = app.insights.total_repo_files || app.nodeCount;
  app.dom.statsEl.textContent = totalRepo > app.nodeCount
    ? ('files: ' + visibleCount + '/' + app.nodeCount + ' (top ' + app.nodeCount + ' of ' + totalRepo + ')')
    : ('files: ' + visibleCount + '/' + app.nodeCount);
}

function resizeCanvas(app) {
  const rect = app.dom.canvas.getBoundingClientRect();
  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  const w = Math.max(1, Math.round(rect.width * dpr));
  const h = Math.max(1, Math.round(rect.height * dpr));
  app.dom.canvas.width = w; app.dom.canvas.height = h;
  app.dom.hud.width = w; app.dom.hud.height = h;
  if (app.gpuState) app.gpuState.depth = null;
  renderFrame(app);
}

function onFilterChanged(app) {
  renderInspector(app);
  renderActionQueue(app, app.dom.searchEl.value);
  renderFrame(app);
  const vis = (app.insights.nodes_insights || []).filter((n) => isNodeVisible(app, n.id)).length;
  const active = hasActiveFilters(app);
  recordEvent(app, 'filter', { visible: vis, active, proof: app.proofFilter });
  app.dom.statusEl.textContent = active
    ? ('Filtered view: ' + vis + '/' + app.nodeCount + ' files visible')
    : ('3D audit cockpit active (' + app.explorer.active_tier() + ') — all ' + app.nodeCount + ' files visible');
}

function applyRagResult(app, q, hops, data) {
  app.ragMatches = data.matches || [];
  app.ragSubgraphSet = new Set(data.subgraph_nodes || []);
  if (app.ragMatches.length > 0) app.selIdx = app.ragMatches[0].id;
  recordEvent(app, 'query', { q, hops, hits: app.ragMatches.length, subgraph: app.ragSubgraphSet.size });
  onFilterChanged(app);
  app.dom.statusEl.textContent = 'pmat query "' + q + '" (' + hops + '-hop): ' + app.ragMatches.length + ' hits, ' + app.ragSubgraphSet.size + ' subgraph nodes';
  return data;
}

async function runRagQuery(app, rawQuery) {
  const q = (rawQuery || '').trim();
  if (!q) {
    app.dom.searchEl.value = ''; app.ragSubgraphSet = null; app.ragMatches = null;
    onFilterChanged(app);
    return { matches: [], subgraph_nodes: [] };
  }
  const hops = app.dom.hopsSel ? app.dom.hopsSel.value : '1';
  app.dom.statusEl.textContent = 'Running pmat query (' + hops + '-hop): ' + q + '...';
  try {
    const resp = await fetch('./api/query?q=' + encodeURIComponent(q) + '&hops=' + encodeURIComponent(hops));
    if (!resp.ok) throw new Error('HTTP ' + resp.status);
    return applyRagResult(app, q, hops, await resp.json());
  } catch (err) {
    app.appErrors.push(String(err));
    app.dom.statusEl.textContent = 'RAG query error: ' + err;
    return { matches: [], subgraph_nodes: [] };
  }
}

function bindMetricSlider(app, sid, vid, prop, maxVal, fmt) {
  const sl = document.getElementById(sid), vl = document.getElementById(vid);
  sl.max = maxVal;
  sl.addEventListener('input', () => {
    const v = Number(sl.value);
    app[prop] = v;
    const [txt, aria] = fmt(v);
    vl.textContent = txt;
    sl.setAttribute('aria-valuetext', aria);
    onFilterChanged(app);
  });
}

function bindTdgAndPrSliders(app) {
  const tdgSl = document.getElementById('tdg-slider'), tdgVl = document.getElementById('tdg-val');
  tdgSl.addEventListener('input', () => {
    const step = TDG_STEPS[Number(tdgSl.value)] || TDG_STEPS[0];
    app.minDebtRank = step.minRank;
    tdgVl.textContent = step.label;
    tdgSl.setAttribute('aria-valuetext', step.label);
    onFilterChanged(app);
  });
  const prSl = document.getElementById('pr-slider'), prVl = document.getElementById('pr-val');
  prSl.addEventListener('input', () => {
    app.minPr = Number(prSl.value) / 100.0;
    prVl.textContent = app.minPr.toFixed(3);
    prSl.setAttribute('aria-valuetext', app.minPr.toFixed(3));
    app.explorer.set_min_pagerank(app.minPr, BigInt(Date.now()));
    onFilterChanged(app);
  });
}

function maxNodeMetric(nodes, key, floor) {
  return Math.max(floor, ...nodes.map((n) => n[key] || 0));
}

function setupSliders(app) {
  const nodes = app.insights.nodes_insights || [];
  app.maxRepoChurn = maxNodeMetric(nodes, 'churn', 10);
  const maxSatd = String(maxNodeMetric(nodes, 'satd', 5));
  const maxLoc = String(Math.ceil(maxNodeMetric(nodes, 'loc', 500) / 25) * 25);
  const maxCyc = String(maxNodeMetric(nodes, 'complexity', 20));
  bindMetricSlider(app, 'churn-slider', 'churn-val', 'minChurn', String(app.maxRepoChurn), (v) => [String(v), v + ' commits']);
  bindMetricSlider(app, 'satd-slider', 'satd-val', 'minSatd', maxSatd, (v) => [String(v), String(v)]);
  bindMetricSlider(app, 'dup-slider', 'dup-val', 'minDup', '100', (v) => [v + '%', v + '%']);
  bindMetricSlider(app, 'loc-slider', 'loc-val', 'minLoc', maxLoc, (v) => [String(v), v + ' LOC']);
  bindMetricSlider(app, 'cyc-slider', 'cyc-val', 'minCyc', maxCyc, (v) => [String(v), String(v)]);
  bindTdgAndPrSliders(app);
}

function onSearchInput(app, timerBox) {
  clearTimeout(timerBox.id);
  const q = app.dom.searchEl.value.trim();
  if (!q) { app.ragSubgraphSet = null; app.ragMatches = null; onFilterChanged(app); return; }
  app.ragMatches = null;
  renderActionQueue(app, q);
  timerBox.id = setTimeout(() => runRagQuery(app, q), 220);
}

function bindRagPresets(app) {
  for (const btn of document.querySelectorAll('[data-rag-preset]')) {
    btn.addEventListener('click', () => {
      const q = btn.getAttribute('data-rag-preset') || '';
      app.dom.searchEl.value = q;
      runRagQuery(app, q);
    });
  }
}

function setupSearchControls(app) {
  const { hopsSel, searchEl } = app.dom;
  const timerBox = { id: null };
  hopsSel?.addEventListener('change', () => { if (searchEl.value.trim()) runRagQuery(app, searchEl.value); });
  searchEl.addEventListener('input', () => onSearchInput(app, timerBox));
  searchEl.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') { e.preventDefault(); clearTimeout(timerBox.id); runRagQuery(app, searchEl.value); }
  });
  document.getElementById('btn-rag-query').addEventListener('click', () => { clearTimeout(timerBox.id); runRagQuery(app, searchEl.value); });
  bindRagPresets(app);
}

function setupActionButtons(app) {
  const { drawerEl } = app.dom;
  document.getElementById('btn-clear-filters').addEventListener('click', () => resetAllFilters(app));
  document.getElementById('btn-reset').addEventListener('click', () => { app.explorer.reset_camera(BigInt(Date.now())); renderFrame(app); });
  document.getElementById('btn-logs').addEventListener('click', () => {
    const open = drawerEl.style.display === 'block';
    drawerEl.style.display = open ? 'none' : 'block';
    if (!open) drawerEl.textContent = buildMergedLogsJson(app);
  });
  document.getElementById('btn-export-logs').addEventListener('click', () => {
    const blob = new Blob([buildMergedLogsJson(app)], { type: 'application/json' });
    const a = document.createElement('a');
    a.href = URL.createObjectURL(blob); a.download = 'pmat-showcase-logs.json'; a.click();
  });
}

function setupControls(app) {
  const { canvas, colorSel, proofSel } = app.dom;
  canvas.addEventListener('keydown', (e) => {
    const map = { ArrowLeft: [-0.14, 0], ArrowRight: [0.14, 0], ArrowUp: [0, -0.14], ArrowDown: [0, 0.14] };
    const d = map[e.key];
    if (!d) return;
    e.preventDefault();
    app.explorer.orbit(d[0], d[1], BigInt(Date.now()));
    renderFrame(app);
  });
  colorSel.addEventListener('change', () => { app.colorMode = colorSel.value; renderFrame(app); });
  proofSel.addEventListener('change', () => { app.proofFilter = proofSel.value; onFilterChanged(app); });
  setupSearchControls(app);
  setupActionButtons(app);
}

function resetAllFilters(app) {
  app.minDebtRank = 0; app.minChurn = 0; app.minSatd = 0; app.minDup = 0; app.minLoc = 0; app.minCyc = 0; app.minPr = 0.0;
  app.proofFilter = 'all'; app.dom.proofSel.value = 'all';
  app.ragSubgraphSet = null; app.ragMatches = null; app.dom.searchEl.value = '';
  const defaults = [
    ['tdg-slider', 'tdg-val', 'All (A-F)', 'All (A-F)'],
    ['churn-slider', 'churn-val', '0', '0 commits'],
    ['satd-slider', 'satd-val', '0', '0'],
    ['dup-slider', 'dup-val', '0%', '0%'],
    ['loc-slider', 'loc-val', '0', '0 LOC'],
    ['cyc-slider', 'cyc-val', '0', '0'],
    ['pr-slider', 'pr-val', '0.000', '0.000'],
  ];
  for (const [sid, vid, txt, aria] of defaults) {
    const sl = document.getElementById(sid);
    sl.value = '0';
    sl.setAttribute('aria-valuetext', aria);
    document.getElementById(vid).textContent = txt;
  }
  app.explorer.set_min_pagerank(0.0, BigInt(Date.now()));
  onFilterChanged(app);
  app.dom.statusEl.textContent = 'All filters cleared';
}

function advanceTourChapter(app, st, elapsed) {
  const ch = Math.min(5, Math.floor(elapsed / 10.0));
  if (ch === st.lastCh) return;
  st.lastCh = ch;
  app.selIdx = app.tourChapters[ch].node_idx;
  renderInspector(app);
  renderActionQueue(app, app.dom.searchEl.value);
  app.dom.statusEl.textContent = 'Tour chapter ' + CHAPTER_NAMES[ch];
}

function stopTourState(app, st, tourBtn, msg) {
  if (st.raf !== null) cancelAnimationFrame(st.raf);
  st.raf = null; st.lastCh = -1;
  tourBtn.textContent = 'Play 60s 3D Tour';
  app.dom.statusEl.textContent = msg;
}

function stepTourFrame(app, st, tourBtn) {
  const elapsed = (performance.now() - st.start) / 1000.0;
  if (elapsed >= 60.0) { stopTourState(app, st, tourBtn, '60s 3D tour complete'); return; }
  app.explorer.orbit(0.012, 0.0, BigInt(Date.now()));
  advanceTourChapter(app, st, elapsed);
  renderFrame(app);
  st.raf = requestAnimationFrame(() => stepTourFrame(app, st, tourBtn));
}

function setupTour(app) {
  const top = app.insights.top_actions || [];
  app.tourChapters = CHAPTER_NAMES.map((title, idx) => ({
    start_s: idx * 10, node_idx: top.length > 0 ? top[idx % top.length] : 0, title,
  }));
  const st = { raf: null, start: 0, lastCh: -1 };
  const tourBtn = document.getElementById('btn-tour');
  tourBtn.addEventListener('click', () => {
    if (st.raf !== null) { stopTourState(app, st, tourBtn, '3D tour stopped'); return; }
    st.start = performance.now(); st.lastCh = -1;
    tourBtn.textContent = 'Stop 3D Tour';
    app.dom.statusEl.textContent = 'Tour chapter ' + CHAPTER_NAMES[0];
    recordEvent(app, 'tour_start', CHAPTER_NAMES[0]);
    st.raf = requestAnimationFrame(() => stepTourFrame(app, st, tourBtn));
  });
}

function concatChunks(chunks, total) {
  const combined = new Uint8Array(total);
  let off = 0;
  for (const c of chunks) { combined.set(c, off); off += c.byteLength; }
  return combined.buffer;
}

async function readResponseBuffer(resp, progEl, exportState) {
  const totalBytes = Number(resp.headers.get('Content-Length') || 0);
  if (totalBytes > 0) { progEl.max = totalBytes; progEl.setAttribute('aria-valuemax', String(totalBytes)); }
  if (!resp.body?.getReader) return resp.arrayBuffer();
  const reader = resp.body.getReader();
  const chunks = [];
  let received = 0;
  while (true) {
    const { done, value } = await reader.read();
    if (done) break;
    chunks.push(value);
    received += value.byteLength;
    exportState.sizeBytes = received;
    if (totalBytes > 0) { progEl.value = received; progEl.setAttribute('aria-valuenow', String(received)); }
  }
  return concatChunks(chunks, received);
}

async function runMp4Download(app, progEl, exportState, signal, lastUrlBox) {
  const resp = await fetch('./api/export-mp4', { signal });
  if (!resp.ok) throw new Error('HTTP ' + resp.status);
  const buf = await readResponseBuffer(resp, progEl, exportState);
  const hashBuf = await crypto.subtle.digest('SHA-256', buf);
  const sha = Array.from(new Uint8Array(hashBuf)).map((b) => b.toString(16).padStart(2, '0')).join('');
  const blob = new Blob([buf], { type: 'video/mp4' });
  Object.assign(exportState, { status: 'done', frame: 3600, blob, sha256: sha, sizeBytes: buf.byteLength });
  if (lastUrlBox.url) URL.revokeObjectURL(lastUrlBox.url);
  lastUrlBox.url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = lastUrlBox.url;
  a.download = (app.insights.target_name || 'repo').replace(/[^a-zA-Z0-9_-]/g, '-') + '-tour-1080p60.mp4';
  a.click();
  app.dom.statusEl.textContent = 'Exported 1080p60 MP4 (' + (buf.byteLength / 1048576).toFixed(1) + ' MB, sha256 ' + sha.slice(0, 12) + ')';
}

async function onExportClick(app, ui, exportState, abortBox, lastUrlBox) {
  if (exportState.status === 'running') return;
  Object.assign(exportState, { status: 'running', frame: 0, blob: null });
  abortBox.ctrl = new AbortController();
  ui.mp4Btn.disabled = true; ui.mp4Btn.textContent = 'Rendering 1080p60 MP4...';
  ui.cancelBtn.style.display = 'inline-block'; ui.progEl.style.display = 'inline-block';
  ui.progEl.removeAttribute('value'); ui.progEl.setAttribute('aria-valuenow', '0');
  app.dom.statusEl.textContent = 'Rendering 1920x1080 60fps 60s MP4 repo tour...';
  try {
    await runMp4Download(app, ui.progEl, exportState, abortBox.ctrl.signal, lastUrlBox);
  } catch (err) {
    const cancelled = err.name === 'AbortError';
    exportState.status = cancelled ? 'cancelled' : 'error';
    if (!cancelled) app.appErrors.push(String(err));
    app.dom.statusEl.textContent = cancelled ? 'MP4 export cancelled' : ('MP4 export error: ' + err);
  } finally {
    ui.mp4Btn.disabled = false; ui.mp4Btn.textContent = 'Export 1080p60 MP4';
    ui.cancelBtn.style.display = 'none'; ui.progEl.style.display = 'none'; abortBox.ctrl = null;
  }
}

function setupExport(app) {
  const ui = {
    mp4Btn: document.getElementById('btn-export-mp4'),
    cancelBtn: document.getElementById('btn-cancel-mp4'),
    progEl: document.getElementById('mp4-progress'),
  };
  const exportState = { status: 'idle', frame: 0, blob: null, sha256: null, sizeBytes: 0, cancelMs: null };
  app.exportState = exportState;
  const lastUrlBox = { url: null }, abortBox = { ctrl: null };
  ui.mp4Btn.addEventListener('click', () => onExportClick(app, ui, exportState, abortBox, lastUrlBox));
  ui.cancelBtn.addEventListener('click', () => {
    if (!abortBox.ctrl) return;
    const t0 = performance.now();
    abortBox.ctrl.abort();
    exportState.cancelMs = Math.round(performance.now() - t0);
  });
}

function getVisibleNodes(app) {
  return (app.insights.nodes_insights || []).filter((n) => isNodeVisible(app, n.id));
}

function getAllPositions(app) {
  return (app.insights.nodes_insights || []).map((n) => n.pos);
}

function exposeQaHooks(app) {
  window.__pmatShowcase = {
    get tier() { return app.explorer.active_tier(); },
    get selected() { return app.selIdx; },
    get visibleIds() { return getVisibleNodes(app).map((n) => n.id); },
    get visibleCount() { return getVisibleNodes(app).length; },
    get edges() { return app.insights.edges || []; },
    get positions() { return getAllPositions(app); },
    get palette() { return { ...TDG_COLORS }; },
    get tourChapters() { return app.tourChapters; },
    get hudLabels() { return app.lastHudLabels.slice(); },
    get gpuErrors() { return app.gpuErrors.slice(); },
    get errors() { return app.appErrors.slice(); },
    screenPos(idx) { return app.lastScreenCoords.get(idx) || null; },
    orbit(dx, dy) { app.explorer.orbit(dx, dy, BigInt(Date.now())); renderFrame(app); },
    ragQuery: (q) => runRagQuery(app, q),
    exportState: app.exportState,
    selectNode: (idx) => selectNode(app, idx),
    insights: app.insights,
  };
}

function createAppState(dom, insights, explorer, tierInfo, adj, gpuErrors) {
  const { gpuState, glState, reason } = tierInfo;
  dom.tierEl.textContent = 'tier: ' + explorer.active_tier();
  dom.tierEl.title = reason ? ('Fallback: ' + reason) : 'Hardware WebGPU 3D renderer active';
  dom.debtEl.textContent = 'debt hotspots: ' + (insights.debt_hotspot_count ?? 0);
  dom.proofEl.textContent = 'proven: ' + (insights.contract_bound_count ?? 0) + ' contracts · ' + (insights.lean_proven_count ?? 0) + ' lean';
  dom.statusEl.textContent = '3D audit cockpit active (' + explorer.active_tier() + ')';
  return {
    dom, insights, explorer, gpuState, glState, gpuErrors,
    ctx2d: (gpuState || glState) ? null : dom.canvas.getContext('2d'),
    ...adj,
    minPr: 0.0, maxTdg: 70, minDebtRank: 0, minChurn: 0, minSatd: 0, minDup: 0, minLoc: 0, minCyc: 0,
    proofFilter: 'all', ragSubgraphSet: null, ragMatches: null, colorMode: 'tdg', maxRepoChurn: 10,
    selIdx: insights.top_actions?.length > 0 ? insights.top_actions[0] : -1,
    appErrors: [], lastHudLabels: [], lastScreenCoords: new Map(), tourChapters: [],
    sessionEvents: [{ ts: Date.now(), kind: 'boot', tier: explorer.active_tier(), webgpu_fallback_reason: reason, nodes: adj.nodeCount, edges: adj.edgeCount }],
  };
}

function wireApp(app) {
  setupSliders(app); setupControls(app); setupTour(app); setupExport(app); exposeQaHooks(app);
  bindPointer(app.dom.canvas, app.explorer, (picked) => {
    if (typeof picked === 'number') selectNode(app, picked); else renderFrame(app);
  });
  renderInspector(app); renderActionQueue(app, '');
  window.addEventListener('resize', () => resizeCanvas(app));
  resizeCanvas(app);
  performance.mark('first-frame');
}

async function boot() {
  if (location.protocol === 'file:') return;
  const dom = getDomElements();
  try {
    await init('./pmat_showcase_wasm_bg.wasm');
    const [binResp, insResp] = await Promise.all([fetch('./graph.pmat-graph.bin'), fetch('./showcase-insights.json')]);
    if (!binResp.ok) throw new Error('HTTP ' + binResp.status);
    const bin = new Uint8Array(await binResp.arrayBuffer());
    const insights = insResp.ok ? await insResp.json() : { nodes_insights: [], top_actions: [], debt_hotspot_count: 0 };
    const gpuErrors = [];
    const tierInfo = await initRendererTier(dom.canvas, bin, gpuErrors);
    const activeTierName = tierInfo.gpuState ? 'webgpu' : (tierInfo.glState ? 'webgl2' : 'canvas2d');
    const explorer = new ShowcaseExplorer3d(activeTierName);
    explorer.load_graph_bin(bin, BigInt(Date.now()));
    document.getElementById('poster-wrap').style.display = 'none';
    wireApp(createAppState(dom, insights, explorer, tierInfo, buildAdjacency(bin), gpuErrors));
  } catch (err) {
    dom.statusEl.textContent = 'Fallback to static SVG poster: ' + err;
  }
}

function handlePointerDrag(e, st, explorer, onUpdate) {
  if (!st.dragging) return;
  const dx = e.clientX - st.lx, dy = e.clientY - st.ly;
  st.lx = e.clientX; st.ly = e.clientY;
  if (Math.abs(dx) + Math.abs(dy) > 1) st.moved = true;
  if (e.shiftKey || e.buttons === 2) explorer.pan(-dx * 0.005, dy * 0.005, BigInt(Date.now()));
  else explorer.orbit(-dx * 0.008, dy * 0.008, BigInt(Date.now()));
  onUpdate();
}

function handlePointerPick(e, st, canvas, explorer, onUpdate) {
  st.dragging = false;
  if (st.moved) return;
  const rect = canvas.getBoundingClientRect();
  const dpr = canvas.width / Math.max(1, rect.width);
  const idx = explorer.pick_node((e.clientX - rect.left) * dpr, (e.clientY - rect.top) * dpr, canvas.width, canvas.height, BigInt(Date.now()));
  onUpdate(idx);
}

function onCanvasWheel(e, explorer, onUpdate) {
  e.preventDefault();
  explorer.zoom(e.deltaY > 0 ? 1.1 : 0.91, BigInt(Date.now()));
  onUpdate();
}

function bindPointer(canvas, explorer, onUpdate) {
  const st = { dragging: false, moved: false, lx: 0, ly: 0 };
  canvas.addEventListener('contextmenu', (e) => e.preventDefault());
  canvas.addEventListener('pointerdown', (e) => { st.dragging = true; st.moved = false; st.lx = e.clientX; st.ly = e.clientY; canvas.setPointerCapture(e.pointerId); });
  canvas.addEventListener('pointermove', (e) => handlePointerDrag(e, st, explorer, onUpdate));
  canvas.addEventListener('pointerup', (e) => handlePointerPick(e, st, canvas, explorer, onUpdate));
  canvas.addEventListener('pointercancel', () => { st.dragging = false; });
  canvas.addEventListener('wheel', (e) => onCanvasWheel(e, explorer, onUpdate), { passive: false });
}

function drawCanvas2d(ctx, explorer, insights, w, h, colorFn, selIdx, visFn) {
  ctx.fillStyle = '#020617';
  ctx.fillRect(0, 0, w, h);
  const edges = explorer.project_edges_2d(w, h);
  ctx.strokeStyle = 'rgba(56, 189, 248, 0.32)';
  ctx.lineWidth = 1.25;
  ctx.beginPath();
  for (let i = 0; i < edges.length; i += 4) { ctx.moveTo(edges[i], edges[i + 1]); ctx.lineTo(edges[i + 2], edges[i + 3]); }
  ctx.stroke();
  const nodes = explorer.project_nodes_2d(w, h);
  for (let i = 0; i < nodes.length; i += 7) {
    const idx = nodes[i + 6] | 0;
    if (!visFn(idx)) continue;
    const isSel = idx === selIdx;
    ctx.beginPath();
    ctx.arc(nodes[i], nodes[i + 1], isSel ? nodes[i + 3] * 1.4 : nodes[i + 3], 0, Math.PI * 2);
    ctx.fillStyle = isSel ? '#fde047' : colorFn(insights.nodes_insights?.[idx], nodes[i + 4] | 0);
    ctx.fill();
    if (isSel) { ctx.strokeStyle = '#ffffff'; ctx.lineWidth = 2.5; ctx.stroke(); }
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
    layout: 'auto', vertex: { module: sphereMod, entryPoint: 'vs_main' },
    fragment: { module: sphereMod, entryPoint: 'fs_main', targets: [{ format }] },
    primitive: { topology: 'triangle-list' },
    depthStencil: { format: 'depth24plus', depthWriteEnabled: true, depthCompare: 'less' },
  });
  const edgePipe = device.createRenderPipeline({
    layout: 'auto', vertex: { module: edgeMod, entryPoint: 'vs_edge' },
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
    entries: [{ binding: 0, resource: { buffer: uniformBuf } }, { binding: 1, resource: { buffer: nodeBuf } }, { binding: 2, resource: { buffer: edgeBuf } }],
  });
  return { device, ctx, uniformBuf, nodeBuf, baseNodesBytes: new Uint8Array(nodesBytes), spherePipe, edgePipe, sphereBG, edgeBG, nodeCount, edgeCount, depth: null };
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
  if (g.edgeCount > 0) { pass.setPipeline(g.edgePipe); pass.setBindGroup(0, g.edgeBG); pass.draw(2, g.edgeCount); }
  if (g.nodeCount > 0) { pass.setPipeline(g.spherePipe); pass.setBindGroup(0, g.sphereBG); pass.draw(6, g.nodeCount); }
  pass.end();
  g.device.queue.submit([enc.finish()]);
}

function compileGlShader(gl, type, src) {
  const sh = gl.createShader(type);
  gl.shaderSource(sh, src);
  gl.compileShader(sh);
  if (gl.getShaderParameter(sh, gl.COMPILE_STATUS)) return sh;
  const info = gl.getShaderInfoLog(sh) || 'shader compile failed';
  gl.deleteShader(sh);
  throw new Error(info);
}

function linkGlProgram(gl, vsSrc, fsSrc) {
  const prog = gl.createProgram();
  gl.attachShader(prog, compileGlShader(gl, gl.VERTEX_SHADER, vsSrc));
  gl.attachShader(prog, compileGlShader(gl, gl.FRAGMENT_SHADER, fsSrc));
  gl.linkProgram(prog);
  if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(prog) || 'program link failed');
  return prog;
}

const GL_NODE_VS = `#version 300 es
in vec2 a_pos; in float a_size; in vec3 a_color; in float a_sel;
uniform vec2 u_res; out vec3 v_color; out float v_sel;
void main() {
  vec2 ndc = (a_pos / u_res) * 2.0 - 1.0;
  gl_Position = vec4(ndc.x, -ndc.y, 0.0, 1.0);
  gl_PointSize = max(4.0, a_size * 2.4);
  v_color = a_color; v_sel = a_sel;
}`;
const GL_NODE_FS = `#version 300 es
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
}`;
const GL_EDGE_VS = `#version 300 es
in vec2 a_pos; uniform vec2 u_res;
void main() { vec2 ndc = (a_pos / u_res) * 2.0 - 1.0; gl_Position = vec4(ndc.x, -ndc.y, 0.0, 1.0); }`;
const GL_EDGE_FS = `#version 300 es
precision mediump float; out vec4 fragColor;
void main() { fragColor = vec4(0.35, 0.62, 0.88, 0.26); }`;

function initWebGl2(gl) {
  return {
    gl,
    nodeProg: linkGlProgram(gl, GL_NODE_VS, GL_NODE_FS),
    edgeProg: linkGlProgram(gl, GL_EDGE_VS, GL_EDGE_FS),
    nodeBuf: gl.createBuffer(),
    edgeBuf: gl.createBuffer(),
  };
}

function hexToRgb01(hex) {
  const h = (hex || '#38bdf8').replace('#', '');
  const v = parseInt(h.length === 6 ? h : '38bdf8', 16);
  return [((v >> 16) & 255) / 255, ((v >> 8) & 255) / 255, (v & 255) / 255];
}

function drawWebGl2Edges(g, edges, w, h) {
  if (edges.length < 4) return;
  const gl = g.gl;
  gl.useProgram(g.edgeProg);
  gl.uniform2f(gl.getUniformLocation(g.edgeProg, 'u_res'), w, h);
  gl.bindBuffer(gl.ARRAY_BUFFER, g.edgeBuf);
  gl.bufferData(gl.ARRAY_BUFFER, edges, gl.DYNAMIC_DRAW);
  const loc = gl.getAttribLocation(g.edgeProg, 'a_pos');
  gl.enableVertexAttribArray(loc);
  gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0);
  gl.drawArrays(gl.LINES, 0, edges.length / 2);
}

function drawWebGl2Nodes(g, packed, w, h) {
  if (packed.length === 0) return;
  const gl = g.gl;
  gl.useProgram(g.nodeProg);
  gl.uniform2f(gl.getUniformLocation(g.nodeProg, 'u_res'), w, h);
  gl.bindBuffer(gl.ARRAY_BUFFER, g.nodeBuf);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(packed), gl.DYNAMIC_DRAW);
  const attrs = [['a_pos', 2, 0], ['a_size', 1, 2], ['a_color', 3, 3], ['a_sel', 1, 6]];
  for (const [name, size, off] of attrs) {
    const loc = gl.getAttribLocation(g.nodeProg, name);
    if (loc >= 0) { gl.enableVertexAttribArray(loc); gl.vertexAttribPointer(loc, size, gl.FLOAT, false, 28, off * 4); }
  }
  gl.drawArrays(gl.POINTS, 0, packed.length / 7);
}

function drawWebGl2(g, explorer, insights, w, h, colorFn, selIdx, visFn) {
  const gl = g.gl;
  gl.viewport(0, 0, w, h);
  gl.clearColor(0.008, 0.024, 0.09, 1.0);
  gl.clear(gl.COLOR_BUFFER_BIT);
  gl.enable(gl.BLEND);
  gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
  drawWebGl2Edges(g, explorer.project_edges_2d(w, h), w, h);
  const nodes = explorer.project_nodes_2d(w, h);
  const packed = [];
  for (let i = 0; i < nodes.length; i += 7) {
    const idx = nodes[i + 6] | 0;
    if (!visFn(idx)) continue;
    const [r, gr, b] = hexToRgb01(colorFn(insights.nodes_insights?.[idx], nodes[i + 4]));
    const isSel = idx === selIdx ? 1.0 : 0.0;
    packed.push(nodes[i], nodes[i + 1], nodes[i + 3] * (isSel ? 1.35 : 1.0), r, gr, b, isSel);
  }
  drawWebGl2Nodes(g, packed, w, h);
}

boot();
