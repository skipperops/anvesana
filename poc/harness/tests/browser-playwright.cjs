#!/usr/bin/env node
/* Chromium + Firefox end-to-end harness test (X3, X5, persistence boundaries). */
const http = require('node:http');
const fs = require('node:fs');
const path = require('node:path');
const { chromium, firefox } = require('playwright');

const root = path.resolve(__dirname, '..');
const types = { '.html': 'text/html', '.js': 'text/javascript', '.mjs': 'text/javascript', '.css': 'text/css', '.wasm': 'application/wasm', '.json': 'application/json' };
function serve() {
  return new Promise((resolve) => {
    const server = http.createServer((req, res) => {
      const urlPath = decodeURIComponent(new URL(req.url, 'http://localhost').pathname);
      const rel = urlPath === '/' ? 'index.html' : urlPath.replace(/^\/+/, '');
      const file = path.resolve(root, rel);
      if (!file.startsWith(root) || !fs.existsSync(file) || fs.statSync(file).isDirectory()) {
        res.writeHead(404); res.end('not found'); return;
      }
      res.writeHead(200, { 'Content-Type': types[path.extname(file)] || 'application/octet-stream' });
      fs.createReadStream(file).pipe(res);
    });
    server.listen(0, '127.0.0.1', () => resolve(server));
  });
}

async function runBrowser(name, browserType) {
  const browser = await browserType.launch({ headless: true });
  const page = await browser.newPage();
  const consoleErrors = [];
  page.on('pageerror', e => consoleErrors.push(String(e)));
  page.on('console', m => { if (m.type() === 'error') consoleErrors.push(m.text()); });
  const started = Date.now();
  await page.goto(url + '/index.html?selftest=1', { waitUntil: 'domcontentloaded' });
  const result = await page.waitForFunction(() => window.__ANVESANA_TEST_RESULT__, null, { timeout: 180000 })
    .then(h => h.jsonValue());
  const elapsed = Date.now() - started;
  // Also exercise the xterm input path once.
  await page.fill('#command-input', 'echo browser-xterm-ok');
  await page.click('button[type=submit]');
  await page.waitForFunction(() => document.querySelector('#terminal') && document.querySelector('#terminal').textContent.includes('browser-xterm-ok'), null, { timeout: 10000 }).catch(() => {});
  const termText = await page.locator('#terminal').innerText();
  await page.screenshot({ path: path.join(root, 'tests', `harness-${name}.png`), fullPage: true }).catch(() => {});
  await browser.close();
  return { browser: name, elapsed_ms: elapsed, result, consoleErrors, xtermRendered: termText.includes('browser-xterm-ok') };
}

let url;
(async () => {
  const server = await serve();
  url = `http://127.0.0.1:${server.address().port}`;
  const out = { schema: 'anvesana.browser-harness-run.v1', runs: [] };
  for (const [name, type] of [['chromium', chromium], ['firefox', firefox]]) {
    try {
      const run = await runBrowser(name, type);
      out.runs.push(run);
    } catch (e) {
      out.runs.push({ browser: name, error: String(e && e.stack || e) });
    }
  }
  server.close();
  fs.writeFileSync(process.argv[2] || path.join(root, 'tests', 'browser-result.json'), JSON.stringify(out, null, 2));
  console.log(JSON.stringify(out, null, 2));
  const failed = out.runs.some(r => r.error || !r.result || r.result.passed !== r.result.total || r.consoleErrors.length > 0);
  if (failed) process.exit(1);
})();
