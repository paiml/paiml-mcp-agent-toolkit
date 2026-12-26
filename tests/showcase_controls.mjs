// Operates every control of the page of `pmat showcase --webgpu` in headless Chrome and
// fails if one of them changes nothing that a user can see (GH-2758).
//
//   node tests/showcase_controls.mjs PMAT FOLDER [SCREENSHOT.png]
//
// FOLDER is what `pmat showcase --webgpu --out FOLDER` wrote. Needs Node 22 and Chrome (CHROME=path).
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const [pmat, folder, screenshot] = process.argv.slice(2);
const scratch = mkdtempSync(join(tmpdir(), 'showcase-'));
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const freePort = () => new Promise((done) => {
  const server = createServer().listen(0, '127.0.0.1', () => {
    const { port } = server.address();
    server.close(() => done(port));
  });
});
async function retry(what, act) {
  for (let i = 0; i < 100; i++) {
    try { const result = await act(); if (result) return result; } catch { /* not ready yet */ }
    await sleep(100);
  }
  throw new Error(`${what} did not start`);
}

/** One Chrome with the page open. */
async function open(url) {
  const port = await freePort(), profile = mkdtempSync(join(scratch, 'chrome-'));
  const chrome = spawn(process.env.CHROME ?? 'google-chrome', ['--headless=new', `--remote-debugging-port=${port}`,
    `--user-data-dir=${profile}`, '--no-first-run', '--enable-unsafe-swiftshader', '--window-size=1600,1000', 'about:blank'], { stdio: 'ignore' });
  const tab = await retry('Chrome', async () => (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((t) => t.type === 'page'));
  const socket = new WebSocket(tab.webSocketDebuggerUrl);
  await new Promise((done) => { socket.onopen = done; });
  const waiting = new Map(), errors = [], requests = [], downloads = [];
  let last = 0;
  socket.onmessage = ({ data }) => {
    const { id, method, params, result, error } = JSON.parse(data);
    if (id) { waiting.get(id)(error ? { error } : result); waiting.delete(id); }
    if (method === 'Runtime.exceptionThrown') errors.push(params.exceptionDetails.exception?.description ?? params.exceptionDetails.text);
    if (method === 'Network.requestWillBeSent') requests.push(new URL(params.request.url).pathname);
    if (method === 'Network.responseReceived' && params.response.status >= 400) errors.push(`${params.response.status} ${params.response.url}`);
    if (method === 'Page.downloadWillBegin') downloads.push(params.suggestedFilename);
  };
  const send = (method, params = {}) => new Promise((done) => { waiting.set(++last, done); socket.send(JSON.stringify({ id: last, method, params })); });
  const js = async (expression) => {
    const { result, exceptionDetails } = await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
    if (exceptionDetails) throw new Error(`${expression.slice(0, 90)}: ${exceptionDetails.exception?.description}`);
    return result.value;
  };
  for (const domain of ['Runtime', 'Network', 'Page']) await send(`${domain}.enable`);
  await send('Page.setDownloadBehavior', { behavior: 'allow', downloadPath: profile });
  await send('Page.navigate', { url });
  await retry('The page', () => js(`document.querySelectorAll('#action-queue .card').length > 0`));
  const key = async (selector, name, code) => {
    await js(`document.querySelector('${selector}').focus()`);
    for (const type of ['rawKeyDown', 'keyUp']) await send('Input.dispatchKeyEvent', { type, key: name, code: name, windowsVirtualKeyCode: code });
  };
  const close = () => new Promise((done) => { chrome.once('exit', done); socket.close(); chrome.kill(); });
  return { send, js, key, errors, requests, downloads, close };
}

/** What a user sees: the picture of the graph, the texts (without the time per frame) and the sizes. */
async function look({ send, js }) {
  const { clip, ...rest } = JSON.parse(await js(`(() => {
    const stage = document.getElementById('stage').getBoundingClientRect(), text = document.body.innerText;
    const { width, height } = document.getElementById('graph-3d');
    return JSON.stringify({ clip: { x: stage.x, y: stage.y, width: stage.width, height: stage.height, scale: 1 },
      text: text.replace(document.getElementById('fps-badge').innerText, ''), size: stage.width + 'x' + stage.height,
      stretched: Math.abs(width - stage.width) > 1 || Math.abs(height - stage.height) > 1 });
  })()`));
  const { data } = await send('Page.captureScreenshot', { format: 'png', clip });
  return { graph: createHash('sha1').update(data).digest('hex'), ...rest };
}

const input = (id, value) => `(() => { const e = document.getElementById('${id}'); e.value = '${value}';
  for (const type of ['input', 'change']) e.dispatchEvent(new Event(type, { bubbles: true })); })()`;
const click = (selector) => `document.querySelector('${selector}').click()`;

/** The groups run side by side, each in its own Chrome. */
const groups = {
  async filters(page, step) {
    for (const mode of ['community', 'churn', 'satd', 'dup', 'loc', 'complexity', 'proof']) {
      await step(`colour ${mode}`, () => page.js(input('color-mode', mode)));
      await step(`colour ${mode} and back`, () => page.js(input('color-mode', 'tdg')));
    }
    for (const filter of ['contract', 'lean']) {
      await step(`contract filter ${filter}`, () => page.js(input('proof-filter', filter)));
      await step(`contract filter ${filter} and back`, () => page.js(input('proof-filter', 'all')));
    }
  },
  async sliders(page, step) {
    for (const [name, value] of Object.entries({ tdg: 4, churn: 10, satd: 2, dup: 50, loc: 300, cyc: 30, pr: 90 })) {
      await step(`slider ${name}`, () => page.js(input(`${name}-slider`, value)));
      await step(`clear filters after ${name}`, () => page.js(click('#btn-clear-filters')));
    }
    await step('typing in the search field', () => page.js(input('search-node', 'big')), '/api/query');
    await step('clear filters after the search', () => page.js(click('#btn-clear-filters')));
    await page.js(`document.getElementById('search-node').value = 'small'`);
    await step('Enter in the search field', () => page.key('#search-node', 'Enter', 13), '/api/query');
    await page.js(click('#btn-clear-filters'));
    for (const hops of [0, 1, 2]) {
      await page.js(`document.getElementById('search-node').value = 'small'`);
      await step(`query with ${hops} hops`, () => page.js(input('rag-hops', hops)), '/api/query');
      await page.js(click('#btn-clear-filters'));
    }
    await page.js(`document.getElementById('search-node').value = 'small'`);
    await step('button Query', () => page.js(click('#btn-rag-query')), '/api/query');
    await page.js(click('#btn-clear-filters'));
    for (const preset of ['satd', 'complexity', 'lean', 'contract', 'cli', 'tdg']) {
      await step(`example ${preset}`, () => page.js(click(`[data-rag-preset="${preset}"]`)), '/api/query');
      await page.js(click('#btn-clear-filters'));
    }
  },
  async graph(page, step) {
    const box = JSON.parse(await page.js(`JSON.stringify(document.getElementById('graph-3d').getBoundingClientRect())`));
    const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
    const mouse = (type, px, py, more = {}) => page.send('Input.dispatchMouseEvent', { type, x: px, y: py, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1, ...more });
    const { key } = page;
    const title = () => page.js(`document.querySelector('#inspector .card-title').textContent`);
    await step('click on a ball', async () => {
      const before = await title();
      for (let i = 0; i < 400 && await title() === before; i++) {
        const at = [box.x + box.width * (0.05 + 0.9 * (i % 20) / 19), box.y + box.height * (0.05 + 0.9 * Math.floor(i / 20) / 19)];
        await mouse('mousePressed', ...at);
        await mouse('mouseReleased', ...at);
      }
      if (await title() === before) throw new Error('no ball was hit');
    });
    await step('drag', async () => {
      await mouse('mousePressed', x, y);
      for (let i = 1; i < 9; i++) await mouse('mouseMoved', x + i * 20, y + i * 8);
      await mouse('mouseReleased', x + 160, y + 64);
    });
    await step('wheel', () => mouse('mouseWheel', x, y, { deltaX: 0, deltaY: -400, button: 'none', buttons: 0 }));
    for (const [name, code] of [['ArrowLeft', 37], ['ArrowUp', 38], ['ArrowRight', 39], ['ArrowDown', 40]]) await step(name, () => key('#graph-3d', name, code));
    await step('button Reset Camera', () => page.js(click('#btn-reset')));
    await step('file in the list', () => page.js(click('#action-queue .card:not(.active)')));
    await step('file in the list, Enter', () => key('#action-queue .card:not(.active)', 'Enter', 13));
    await step('neighbour of the file', () => page.js(`document.querySelector('#inspector [data-file]')?.click()`));
    await step('other window size', () => page.send('Emulation.setDeviceMetricsOverride', { width: 1300, height: 800, deviceScaleFactor: 1, mobile: false }));
  },
  async buttons(page, step) {
    await step('button Logs', () => page.js(click('#btn-logs')));
    await step('button Logs again', () => page.js(click('#btn-logs')));
    await step('button Export JSON Log', () => page.js(click('#btn-export-logs')), undefined, 'pmat-showcase-logs.json');
    await step('button Tour', () => page.js(click('#btn-tour')));
    await step('the tour goes on', () => sleep(300));
    await step('button Tour again', () => page.js(click('#btn-tour')));
    await step('button Export MP4', () => page.js(click('#btn-export-mp4')), '/api/export-mp4');
    await step('button Cancel', () => page.js(click('#btn-cancel-mp4')));
  },
};

const port = await freePort(), url = `http://127.0.0.1:${port}/`;
const server = spawn(pmat, ['showcase', '--serve', folder, '--port', String(port)], { stdio: 'ignore' });
let dead = 0, count = 0;
async function run(name, group) {
  const page = await open(url), lines = [];
  const step = async (what, act, request, download) => {
    const before = await look(page), from = page.requests.length;
    const changes = (after) => Object.keys(before).filter((k) => before[k] !== after[k]);
    let changed = [], error = '';
    try { await act(); } catch (e) { error = e.message; }
    const seen = () => changed.length > 0 && (!request || page.requests.slice(from).includes(request)) || (download && page.downloads.includes(download));
    for (let i = 0; i < 10 && !seen(); i++) { changed = changes(await look(page)); if (!seen()) await sleep(100); }
    count++;
    if ((await look(page)).stretched) error ||= 'the graph is stretched';
    if (!seen() || error) dead++;
    lines.push(`${seen() && !error ? 'ok     ' : 'NOTHING'} ${what.padEnd(34)} ${changed.join(', ')} ${request ?? ''} ${error}`.trimEnd());
  };
  try {
    const quiet = await look(page);
    await sleep(300);
    if (JSON.stringify(await look(page)) !== JSON.stringify(quiet)) { dead++; lines.push('The page changes by itself, so nothing can be measured.'); }
    if (screenshot && name === 'graph') writeFileSync(screenshot, Buffer.from((await page.send('Page.captureScreenshot')).data, 'base64'));
    await group(page, step);
  } finally { await page.close(); }
  if (page.errors.length) { dead++; lines.push(`errors in the page: ${page.errors.join(' ; ')}`); }
  console.log(`== ${name}\n${lines.join('\n')}`);
}
try {
  await retry('pmat', async () => (await fetch(url)).ok);
  const results = await Promise.allSettled(Object.entries(groups).map(([name, group]) => run(name, group)));
  for (const { reason } of results.filter((r) => r.status === 'rejected')) { dead++; console.log(String(reason)); }
} finally {
  server.kill();
  await sleep(300);
  try { rmSync(scratch, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }); } catch { console.log(`left over: ${scratch}`); }
}
console.log(`${count} steps, ${dead} without effect or with an error`);
process.exitCode = dead ? 1 : 0;
