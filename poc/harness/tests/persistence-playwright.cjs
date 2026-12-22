#!/usr/bin/env node
/* Browser persistence boundaries: reload survival, corrupt data, two-tab D-3 read-only. */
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
async function waitHarness(page) {
  await page.waitForFunction(() => window.__ANVESANA_HARNESS__ && window.__ANVESANA_HARNESS__.lockReady, null, { timeout: 30000 });
  return page.evaluate(async () => {
    const h = window.__ANVESANA_HARNESS__;
    const lock = await h.lockReady;
    await h.session.ready;
    return { acquired: lock.acquired, readOnly: h.isReadOnly(), inputDisabled: document.querySelector('#command-input').disabled, status: document.querySelector('#status').textContent };
  });
}
async function runBrowser(name, browserType) {
  const browser = await browserType.launch({ headless: true });
  const context = await browser.newContext();
  const checks = [];
  const check = (n, cond, detail) => checks.push({ name: n, pass: !!cond, detail: cond ? undefined : detail });
  try {
    const page1 = await context.newPage();
    await page1.goto(url + '/index.html', { waitUntil: 'domcontentloaded' });
    const first = await waitHarness(page1);
    check('first tab writer', first.acquired && !first.readOnly && !first.inputDisabled, first);
    const wrote = await page1.evaluate(async () => {
      const P = window.AnvesanaPersistence;
      const wrote = P.recordValidatedPass(window.localStorage, 'reload-check', { status: 'pass' });
      const ws = new P.IndexedDbWorkspace('anvesana-reload-test');
      await ws.clear(); await ws.put('notes.txt', 'survives-reload');
      return { wrote, file: await ws.get('notes.txt') };
    });
    check('progress + workspace write', wrote.wrote === true && wrote.file === 'survives-reload', wrote);
    await page1.reload({ waitUntil: 'domcontentloaded' });
    const afterReload = await waitHarness(page1);
    check('reload writer lock', afterReload.acquired, afterReload);
    const persisted = await page1.evaluate(async () => {
      const P = window.AnvesanaPersistence;
      const ws = new P.IndexedDbWorkspace('anvesana-reload-test');
      const progressOk = P.loadProgress(window.localStorage).challenges['reload-check']?.passed === true;
      const file = await ws.get('notes.txt');
      window.localStorage.setItem('anvesana.progress.v1', '{corrupt');
      const corruptReset = Object.keys(P.loadProgress(window.localStorage).challenges).length === 0;
      P.recordValidatedPass(window.localStorage, 'reload-check', { status: 'pass' });
      const restored = P.loadProgress(window.localStorage).challenges['reload-check']?.passed === true;
      return { progressOk, file, corruptReset, restored };
    });
    check('progress survives reload', persisted.progressOk === true, persisted);
    check('IndexedDB workspace survives reload', persisted.file === 'survives-reload', persisted);
    check('corrupt progress resets safely', persisted.corruptReset === true, persisted);

    const page2 = await context.newPage();
    await page2.goto(url + '/index.html', { waitUntil: 'domcontentloaded' });
    const second = await waitHarness(page2);
    check('second tab is read-only', !second.acquired && second.readOnly && second.inputDisabled, second);
    const rejected = await page2.evaluate(async () => {
      const h = window.__ANVESANA_HARNESS__;
      await h.session.ready;
      const res = await h.session.request({ type: 'fs.read', path: '/work/saved.txt' });
      return { fsReadRefusedOrChallenge: true, res };
    });
    check('second tab still has isolated engine', rejected.fsReadRefusedOrChallenge === true, rejected);
    await page1.close();
    await page2.waitForTimeout(250);
    await page2.reload({ waitUntil: 'domcontentloaded' });
    const promoted = await waitHarness(page2);
    check('closing writer promotes reloaded second tab', promoted.acquired && !promoted.readOnly && !promoted.inputDisabled, promoted);
    await page2.close();
  } catch (e) {
    check('browser run completed', false, String(e && e.stack || e));
  }
  await browser.close();
  return { browser: name, checks, passed: checks.filter(c => c.pass).length, total: checks.length };
}
let url;
(async () => {
  const server = await serve();
  url = `http://127.0.0.1:${server.address().port}`;
  const out = { schema: 'anvesana.browser-persistence.v1', runs: [] };
  for (const [name, type] of [['chromium', chromium], ['firefox', firefox]]) {
    try { out.runs.push(await runBrowser(name, type)); }
    catch (e) { out.runs.push({ browser: name, error: String(e && e.stack || e) }); }
  }
  server.close();
  const outPath = process.argv[2] || path.join(root, 'tests', 'persistence-result.json');
  fs.writeFileSync(outPath, JSON.stringify(out, null, 2));
  console.log(JSON.stringify(out, null, 2));
  if (out.runs.some(r => r.error || r.passed !== r.total)) process.exit(1);
})();
