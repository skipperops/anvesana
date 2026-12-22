#!/usr/bin/env node
/* X10 baseline: 30 Worker kill/respawn samples for the selected TA artifact in Chromium and Firefox. */
const http = require('node:http');
const fs = require('node:fs');
const path = require('node:path');
const { chromium, firefox } = require('playwright');
const root = path.resolve(__dirname, '..');
const types = { '.html': 'text/html', '.js': 'text/javascript', '.mjs': 'text/javascript', '.css': 'text/css', '.wasm': 'application/wasm', '.json': 'application/json' };
function serve() {
  return new Promise(resolve => {
    const server = http.createServer((req, res) => {
      const urlPath = decodeURIComponent(new URL(req.url, 'http://localhost').pathname);
      const rel = urlPath === '/' ? 'index.html' : urlPath.replace(/^\/+/, '');
      const file = path.resolve(root, rel);
      if (!file.startsWith(root) || !fs.existsSync(file) || fs.statSync(file).isDirectory()) { res.writeHead(404); res.end('not found'); return; }
      res.writeHead(200, { 'Content-Type': types[path.extname(file)] || 'application/octet-stream' });
      fs.createReadStream(file).pipe(res);
    });
    server.listen(0, '127.0.0.1', () => resolve(server));
  });
}
async function runBrowser(name, browserType) {
  const browser = await browserType.launch({ headless: true });
  const page = await browser.newPage();
  await page.goto(url + '/index.html', { waitUntil: 'domcontentloaded' });
  const samples = await page.evaluate(async () => {
    async function makeWorker() {
      const worker = new Worker('./worker.js');
      let seq = 0; const pending = new Map();
      const ready = new Promise((resolve, reject) => {
        worker.onmessage = (event) => {
          const msg = event.data || {};
          if (msg.type === 'ready') { resolve(msg); return; }
          if (msg.type === 'fatal') {
            if (msg.id !== undefined && pending.has(msg.id)) { const p = pending.get(msg.id); pending.delete(msg.id); p.reject(new Error(msg.error)); }
            else reject(new Error(msg.error));
            return;
          }
          if (msg.type === 'response' && pending.has(msg.id)) { const p = pending.get(msg.id); pending.delete(msg.id); p.resolve(msg.response); }
        };
        worker.onerror = e => reject(new Error('worker error: ' + e.message));
      });
      worker.postMessage({ type: 'boot', wasmUrl: './engine.wasm' });
      return { worker, ready, request(msg) { return new Promise((resolve, reject) => { const id = ++seq; pending.set(id, { resolve, reject }); worker.postMessage(Object.assign({}, msg, { id })); }); } };
    }
    const out = [];
    for (let i = 0; i < 30; i++) {
      const t0 = performance.now();
      const w = await makeWorker();
      await w.ready;
      const bootMs = performance.now() - t0;
      const r = await w.request({ type: 'init', mode: 'workspace', fixtures: { 'f.txt': 'one\ntwo\n' } });
      const readyMs = performance.now() - t0;
      await w.request({ type: 'exec', cmdline: 'cat f.txt | wc -l' });
      w.worker.terminate();
      out.push({ boot_ms: bootMs, ready_ms: readyMs, init_ok: r.ok === true });
    }
    return out;
  });
  await browser.close();
  const summarize = (field) => {
    const xs = samples.map(x => x[field]).sort((a, b) => a - b);
    return { n: xs.length, median_ms: xs[Math.floor(xs.length / 2)], p95_ms: xs[Math.min(xs.length - 1, Math.floor(xs.length * 0.95))], min_ms: xs[0], max_ms: xs[xs.length - 1] };
  };
  return { browser: name, boot: summarize('boot_ms'), readyAfterInit: summarize('ready_ms'), allInitOk: samples.every(x => x.init_ok) };
}
let url;
(async () => {
  const server = await serve();
  url = `http://127.0.0.1:${server.address().port}`;
  const out = { schema: 'anvesana.respawn-measurements.v1', target: 'TA', runs: [] };
  for (const [name, type] of [['chromium', chromium], ['firefox', firefox]]) {
    out.runs.push(await runBrowser(name, type));
  }
  server.close();
  const outPath = process.argv[2] || path.join(root, 'tests', 'respawn-result.json');
  fs.writeFileSync(outPath, JSON.stringify(out, null, 2));
  console.log(JSON.stringify(out, null, 2));
})();
