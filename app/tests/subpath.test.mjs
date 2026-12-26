#!/usr/bin/env node
// End-to-end subpath build + production preview test. Builds into a temporary
// directory under the app root with ANVESANA_BASE_PATH=/sub, verifies prefixed
// routes/assets/worker/WASM URLs over HTTP, and runs a real Chromium lab smoke
// to prove the base-aware worker/WASM URLs load and execute.
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { startStaticServer } from '../scripts/static-server.mjs';

const appRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const tmpRoot = path.join(appRoot, '.tmp');
const outRelative = path.join('.tmp', `subpath-dist-${process.pid}`);
const outDir = path.join(appRoot, outRelative);
const checks = [];
function check(name, cond, detail) {
  checks.push({ name, pass: !!cond, detail: cond ? undefined : detail });
  if (!cond) console.error('FAIL', name, detail === undefined ? '' : JSON.stringify(detail));
}

fs.rmSync(outDir, { recursive: true, force: true });
fs.mkdirSync(tmpRoot, { recursive: true });

let preview = null;
let browser = null;
try {
  const build = spawnSync('npm', ['run', 'build'], {
    cwd: appRoot,
    env: { ...process.env, ANVESANA_BASE_PATH: '/sub', ANVESANA_OUT_DIR: `./${outRelative}` },
    encoding: 'utf8',
    timeout: 120000,
  });
  check('subpath build completes', build.status === 0, { status: build.status, signal: build.signal, stderr: build.stderr?.slice(-2000), stdout: build.stdout?.slice(-1000) });

  const indexFile = path.join(outDir, 'index.html');
  const challengeFile = path.join(outDir, 'challenges', 'count-errors', 'index.html');
  if (!fs.existsSync(indexFile) || !fs.existsSync(challengeFile)) {
    check('subpath output contains pages', false, { index: fs.existsSync(indexFile), challenge: fs.existsSync(challengeFile) });
  } else {
    const htmlFiles = fs
      .readdirSync(outDir, { recursive: true })
      .filter((entry) => String(entry).endsWith('.html'));
    check('subpath build emits 24 pages', htmlFiles.length === 24, htmlFiles.length);
    check('subpath build emits _headers and 404', fs.existsSync(path.join(outDir, '_headers')) && fs.existsSync(path.join(outDir, '404.html')));

    const indexHtml = fs.readFileSync(indexFile, 'utf8');
    const assetRefs = (text) =>
      [...text.matchAll(/(?:href|src)=["']([^"']+)["']/g)]
        .map((match) => match[1])
        .filter((value) => value.startsWith('/') && !value.startsWith('//'));
    const indexRefs = assetRefs(indexHtml);
    check(
      'subpath home emits prefixed internal links and assets',
      indexRefs.length > 0 && indexRefs.every((ref) => ref === '/sub/' || ref.startsWith('/sub/')),
      indexRefs.filter((ref) => ref !== '/sub/' && !ref.startsWith('/sub/')),
    );
    check(
      'subpath home references prefixed CSS and script bundles',
      indexRefs.some((ref) => /^\/sub\/_astro\/.+\.css$/.test(ref)) &&
        indexRefs.some((ref) => /^\/sub\/_astro\/.+\.js$/.test(ref)),
      indexRefs,
    );
    check(
      'subpath home has no unprefixed site navigation',
      !/href="\/lessons\//.test(indexHtml) && !/href="\/challenges\//.test(indexHtml) && !/href="\/terminal\//.test(indexHtml),
    );

    const challengeHtml = fs.readFileSync(challengeFile, 'utf8');
    const challengeRefs = assetRefs(challengeHtml);
    check(
      'subpath challenge page references prefixed assets only',
      challengeRefs.length > 0 && challengeRefs.every((ref) => ref.startsWith('/sub/')),
      challengeRefs,
    );
    const challengeScriptRef = challengeRefs.find((ref) => /\/_astro\/.+\.js$/.test(ref));
    check('subpath challenge page has a hashed script entry', !!challengeScriptRef, challengeRefs);
    const generatedBundleTexts = fs
      .readdirSync(path.join(outDir, '_astro'))
      .filter((name) => name.endsWith('.js'))
      .map((name) => fs.readFileSync(path.join(outDir, '_astro', name), 'utf8'));
    check(
      'compiled client code embeds the /sub/ base for runtime worker/WASM URLs',
      generatedBundleTexts.some(
        (text) =>
          /BASE_URL\s*:\s*['"`]\/sub\/['"`]/.test(text) &&
          text.includes('/engine/worker.js') &&
          text.includes('/engine/engine.wasm'),
      ),
    );

    preview = await startStaticServer({ root: outDir, port: 0, base: '/sub' });
    const base = preview.url;
    const get = (route, options = {}) => fetch(base + route, { redirect: 'manual', ...options });

    const home = await get('/sub/');
    const homeBody = await home.text();
    check('subpath preview serves /sub/ with 200', home.status === 200, home.status);
    check('subpath preview home renders prefixed links', homeBody.includes('/sub/lessons/') && homeBody.includes('/sub/_astro/'));
    check(
      'subpath preview applies CSP/security headers to prefixed responses',
      (home.headers.get('content-security-policy') || '').includes("default-src 'self'") &&
        home.headers.get('x-content-type-options') === 'nosniff' &&
        home.headers.get('x-frame-options') === 'DENY',
    );

    for (const route of [
      '/sub/lessons/',
      '/sub/lessons/reading-logs-with-grep/',
      '/sub/challenges/',
      '/sub/challenges/count-errors/',
      '/sub/terminal/',
    ]) {
      const response = await get(route);
      check(`subpath preview serves ${route}`, response.status === 200, response.status);
      await response.text();
    }

    const redirect = await get('/sub/lessons');
    check('subpath preview redirects directory without slash under base', redirect.status === 308 && redirect.headers.get('location') === '/sub/lessons/', {
      status: redirect.status,
      location: redirect.headers.get('location'),
    });
    await redirect.text();

    const outsideBase = await get('/lessons/');
    check('subpath preview does not serve root paths outside base', outsideBase.status === 404, outsideBase.status);
    await outsideBase.text();

    const missing = await get('/sub/missing-page/');
    const missingBody = await missing.text();
    check('subpath preview returns prefixed custom 404', missing.status === 404 && missingBody.includes('data-not-found'), missing.status);

    const headersLeak = await get('/sub/_headers');
    check('subpath preview does not expose _headers', headersLeak.status === 404, headersLeak.status);
    await headersLeak.text();

    for (const [route, expectedType, label] of [
      ['/sub/engine/worker.js', 'javascript', 'worker'],
      ['/sub/engine/engine.js', 'javascript', 'engine JS'],
      ['/sub/engine/engine.wasm', 'application/wasm', 'WASM'],
      ['/sub/vendor/xterm/xterm.js', 'javascript', 'xterm JS'],
      ['/sub/vendor/xterm/xterm.css', 'text/css', 'xterm CSS'],
    ]) {
      const response = await get(route);
      check(`subpath asset served: ${label}`, response.status === 200 && (response.headers.get('content-type') || '').includes(expectedType), {
        status: response.status,
        contentType: response.headers.get('content-type'),
      });
      await response.arrayBuffer();
    }

    const assetDir = path.join(outDir, '_astro');
    const astroAssets = fs.readdirSync(assetDir).filter((name) => name !== '_headers');
    let allAssetsOk = true;
    const failedAssets = [];
    for (const name of astroAssets) {
      const response = await get(`/sub/_astro/${name}`);
      if (response.status !== 200) {
        allAssetsOk = false;
        failedAssets.push({ name, status: response.status });
      }
      await response.arrayBuffer();
    }
    check('subpath preview serves every hashed _astro asset', allAssetsOk && astroAssets.length > 0, failedAssets);

    // Real browser smoke through the prefixed preview: engine reaches ready and
    // the interactive challenge terminal executes a command end-to-end.
    const { chromium } = await import('playwright');
    browser = await chromium.launch({ headless: true });
    const context = await browser.newContext();
    await context.addInitScript(() => {
      window.__cspViolations = [];
      document.addEventListener('securitypolicyviolation', (event) => {
        window.__cspViolations.push(`${event.effectiveDirective} ${event.blockedURI}`);
      });
    });
    const page = await context.newPage();
    const consoleErrors = [];
    const failedResponses = [];
    const seenPaths = new Set();
    page.on('pageerror', (error) => consoleErrors.push(String(error)));
    page.on('console', (message) => {
      if (message.type() === 'error') consoleErrors.push(message.text());
    });
    page.on('response', (response) => {
      try {
        const url = new URL(response.url());
        if (url.origin === new URL(base).origin) {
          seenPaths.add(url.pathname);
          if (response.status() >= 400) failedResponses.push({ path: url.pathname, status: response.status() });
        }
      } catch {
        /* ignore data/blob URLs */
      }
    });
    await page.goto(`${base}/sub/challenges/count-errors/`, { waitUntil: 'load' });
    await page.waitForSelector('#challenge-root[data-engine-state="ready"]', { timeout: 30000 });
    check('subpath lab reaches engine ready in Chromium', true);
    const cspViolations = await page.evaluate(() => window.__cspViolations);
    check('subpath lab has no CSP violations', cspViolations.length === 0, cspViolations);
    await page.locator('#challenge-terminal').click({ position: { x: 80, y: 70 } });
    await page.keyboard.type('grep -c ERROR app.log');
    await page.keyboard.press('Enter');
    await page.waitForFunction(
      () => {
        const host = document.querySelector('#challenge-terminal');
        return (
          !!host &&
          host.dataset.shellState === 'idle' &&
          Number(host.dataset.shellCommandCount || 0) >= 1 &&
          (host.innerText || host.textContent || '').includes('3')
        );
      },
      null,
      { timeout: 30000 },
    );
    check('subpath lab shell executes command through prefixed worker/WASM', true);
    const rootRequests = [...seenPaths].filter((pathname) => !pathname.startsWith('/sub/'));
    check('subpath browser made no unprefixed same-origin requests', rootRequests.length === 0, rootRequests);
    check('subpath browser loaded prefixed worker asset', seenPaths.has('/sub/engine/worker.js'), [...seenPaths].filter((p) => p.includes('engine')));
    check('subpath browser loaded prefixed WASM asset', seenPaths.has('/sub/engine/engine.wasm'), [...seenPaths].filter((p) => p.includes('engine')));
    check('subpath browser had no failed responses', failedResponses.length === 0, failedResponses);
    check('subpath browser had no console/page errors', consoleErrors.length === 0, consoleErrors);
    await context.close();
  }
} catch (error) {
  check('subpath test completed', false, String((error && error.stack) || error));
} finally {
  if (browser) await browser.close().catch(() => {});
  if (preview) await preview.close().catch(() => {});
  fs.rmSync(outDir, { recursive: true, force: true });
  try {
    if (fs.existsSync(tmpRoot) && fs.readdirSync(tmpRoot).length === 0) fs.rmdirSync(tmpRoot);
  } catch {
    /* ignore */
  }
}

const summary = {
  schema: 'anvesana.app-subpath.v1',
  total: checks.length,
  passed: checks.filter((entry) => entry.pass).length,
  checks,
};
console.log(JSON.stringify(summary, null, 2));
if (summary.passed !== summary.total) process.exit(1);
