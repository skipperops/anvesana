#!/usr/bin/env node
/* Chromium + Firefox end-to-end smoke for the Phase 3 MVP foundation. */
const http = require('node:http');
const fs = require('node:fs');
const path = require('node:path');
const { chromium, firefox } = require('playwright');

const appRoot = path.resolve(__dirname, '..');
const distRoot = path.join(appRoot, 'dist');
const types = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.wasm': 'application/wasm',
  '.json': 'application/json',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
};

function serve() {
  return new Promise((resolve) => {
    const server = http.createServer((req, res) => {
      const urlPath = decodeURIComponent(new URL(req.url, 'http://localhost').pathname);
      let rel = urlPath.replace(/^\/+/, '');
      let file = path.resolve(distRoot, rel);
      if (!file.startsWith(distRoot)) {
        res.writeHead(403);
        res.end('forbidden');
        return;
      }
      if (fs.existsSync(file) && fs.statSync(file).isDirectory()) file = path.join(file, 'index.html');
      if (!fs.existsSync(file) && !path.extname(file)) file = path.join(distRoot, rel, 'index.html');
      if (!fs.existsSync(file) || !fs.statSync(file).isFile()) {
        res.writeHead(404);
        res.end('not found');
        return;
      }
      res.writeHead(200, { 'Content-Type': types[path.extname(file)] || 'application/octet-stream' });
      fs.createReadStream(file).pipe(res);
    });
    server.listen(0, '127.0.0.1', () => resolve(server));
  });
}

async function waitState(page, selector, state, timeout = 30000) {
  await page.waitForSelector(`${selector}[data-engine-state="${state}"]`, { timeout });
}

async function waitTerminal(page, selector, text, timeout = 15000) {
  await page.waitForFunction(
    ([sel, needle]) => {
      const el = document.querySelector(sel);
      return !!el && (el.innerText || el.textContent || '').includes(needle);
    },
    [selector, text],
    { timeout },
  );
}

async function runCommand(page, inputSel, buttonSel, command) {
  await page.fill(inputSel, command);
  await page.click(buttonSel);
}

async function checkTerminalIdle(page) {
  await page.waitForFunction(() => {
    const input = document.querySelector('#terminal-input');
    const status = document.querySelector('#terminal-status');
    return input && !input.disabled && status && status.textContent.startsWith('ready');
  });
}

async function runBrowser(name, browserType, url) {
  const browser = await browserType.launch({ headless: true });
  const context = await browser.newContext();
  const checks = [];
  const errors = [];
  const check = (name, cond, detail) => {
    checks.push({ name, pass: !!cond, detail: cond ? undefined : detail });
    if (!cond) console.error(`[${name}] FAIL`, JSON.stringify(detail));
  };
  const watch = (page) => {
    page.on('pageerror', (e) => errors.push(String(e)));
    page.on('console', (msg) => {
      if (msg.type() === 'error') errors.push(msg.text());
    });
  };

  try {
    let page = await context.newPage();
    watch(page);

    // Home
    await page.goto(url + '/', { waitUntil: 'load' });
    check('home title', (await page.title()).includes('Anvesana'), await page.title());
    check('home hero heading', await page.locator('h1').first().isVisible());
    check('home shows 0/5 progress', (await page.locator('[data-progress-summary]').first().innerText()).includes('0 / 5'));
    check('home featured challenge links', (await page.locator('.challenge-card a').count()) >= 3);

    // Challenge list + export control
    await page.goto(url + '/challenges/', { waitUntil: 'load' });
    check('challenge list has five challenges', (await page.locator('.challenge-card').count()) === 5);
    check('challenge list progress', (await page.locator('[data-progress-summary]').innerText()).includes('0 / 5'));
    check('challenge list export control', await page.locator('#export-progress').isVisible());

    // Challenge lab: run, reject hard-coded visible answer, accept valid answer, persist.
    await page.goto(url + '/challenges/count-errors/', { waitUntil: 'load' });
    await waitState(page, '#challenge-root', 'ready');
    check('challenge visible fixture shown', (await page.locator('.fixture-file pre').first().innerText()).includes('ERROR disk full'));

    await runCommand(page, '#challenge-input', '#run-command', 'grep -c ERROR app.log');
    await waitTerminal(page, '#challenge-terminal', '3');
    check('challenge run renders stdout in xterm', true);
    const beforeCheck = await page.evaluate(() => JSON.parse(localStorage.getItem('anvesana.progress.v1') || '{"challenges":{}}'));
    check('running alone does not record progress', !beforeCheck.challenges['count-errors']);

    await runCommand(page, '#challenge-input', '#check-command', 'echo 3');
    await page.waitForSelector('#validation-result[data-status="fail"]');
    const failText = await page.locator('#validation-result').innerText();
    check('hard-coded answer rejected with classification', failText.includes('hard_coded_output'), failText);
    const afterFail = await page.evaluate(() => JSON.parse(localStorage.getItem('anvesana.progress.v1') || '{"challenges":{}}'));
    check('failed check does not record progress', !afterFail.challenges['count-errors']);

    await runCommand(page, '#challenge-input', '#check-command', 'grep -c ERROR app.log');
    await page.waitForSelector('#validation-result[data-status="pass"]');
    const passText = await page.locator('#validation-result').innerText();
    check('correct answer accepted', passText.includes('Passed'), passText);
    check('progress badge updated', (await page.locator('#challenge-progress').innerText()) === 'Completed');
    const afterPass = await page.evaluate(() => JSON.parse(localStorage.getItem('anvesana.progress.v1') || '{"challenges":{}}'));
    check('progress written in localStorage on pass', afterPass.challenges['count-errors']?.passed === true);

    await page.reload({ waitUntil: 'load' });
    await waitState(page, '#challenge-root', 'ready');
    check('progress survives reload', (await page.locator('#challenge-progress').innerText()) === 'Completed');

    // Full Terminal: IndexedDB persistence and two-tab writer lock.
    await page.goto(url + '/terminal/', { waitUntil: 'load' });
    await waitState(page, '#terminal-root', 'ready');
    await runCommand(page, '#terminal-input', '#terminal-run', 'echo persisted-value > notes.txt; cat notes.txt');
    await waitTerminal(page, '#terminal-host', 'persisted-value');
    await checkTerminalIdle(page);

    await page.reload({ waitUntil: 'load' });
    await waitState(page, '#terminal-root', 'ready');
    await runCommand(page, '#terminal-input', '#terminal-run', 'cat notes.txt');
    await waitTerminal(page, '#terminal-host', 'persisted-value');
    check('workspace survives reload via IndexedDB', true);

    const page2 = await context.newPage();
    watch(page2);
    await page2.goto(url + '/terminal/', { waitUntil: 'load' });
    await waitState(page2, '#terminal-root', 'readonly');
    check('second tab read-only input disabled', await page2.locator('#terminal-input').isDisabled());
    check('second tab shows read-only notice', await page2.locator('#terminal-notice').isVisible());

    await page.close();
    await page2.waitForTimeout(400);
    await page2.reload({ waitUntil: 'load' });
    await waitState(page2, '#terminal-root', 'ready');
    check('closing writer promotes reloaded second tab', !(await page2.locator('#terminal-input').isDisabled()));
    await runCommand(page2, '#terminal-input', '#terminal-run', 'cat notes.txt');
    await waitTerminal(page2, '#terminal-host', 'persisted-value');
    check('promoted tab can still read persisted workspace', true);
    await page2.close();

    // Mobile content readability and no horizontal overflow.
    const mobile = await context.newPage();
    watch(mobile);
    await mobile.setViewportSize({ width: 390, height: 844 });
    for (const route of ['/', '/challenges/', '/challenges/count-errors/']) {
      await mobile.goto(url + route, { waitUntil: 'load' });
      if (route.startsWith('/challenges/count-errors')) await waitState(mobile, '#challenge-root', 'ready');
      const overflow = await mobile.evaluate(() => document.documentElement.scrollWidth > window.innerWidth + 1);
      check(`mobile no horizontal overflow ${route}`, !overflow, await mobile.evaluate(() => ({
        scrollWidth: document.documentElement.scrollWidth,
        innerWidth: window.innerWidth,
      })));
    }
    await mobile.close();
  } catch (e) {
    check('browser run completed', false, String((e && e.stack) || e));
  }

  await browser.close();
  return {
    browser: name,
    checks,
    passed: checks.filter((c) => c.pass).length,
    total: checks.length,
    consoleErrors: errors,
  };
}

(async () => {
  if (!fs.existsSync(distRoot)) {
    console.error('dist/ missing; run `npm run build` first');
    process.exit(1);
  }
  const server = await serve();
  const url = `http://127.0.0.1:${server.address().port}`;
  const out = { schema: 'anvesana.app-browser.v1', runs: [] };
  for (const [name, type] of [['chromium', chromium], ['firefox', firefox]]) {
    try {
      out.runs.push(await runBrowser(name, type, url));
    } catch (e) {
      out.runs.push({ browser: name, error: String((e && e.stack) || e) });
    }
  }
  server.close();
  const outPath = process.argv[2] || path.join(appRoot, 'tests', 'mvp-result.json');
  fs.writeFileSync(outPath, JSON.stringify(out, null, 2));
  console.log(JSON.stringify(out, null, 2));
  const failed = out.runs.some(
    (r) => r.error || r.passed !== r.total || (r.consoleErrors && r.consoleErrors.length > 0),
  );
  if (failed) process.exit(1);
})();
