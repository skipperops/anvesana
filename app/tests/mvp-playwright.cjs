#!/usr/bin/env node
/* Chromium + Firefox end-to-end smoke for the Phase 3 MVP foundation. */
const fs = require('node:fs');
const path = require('node:path');
const { chromium, firefox } = require('playwright');

const appRoot = path.resolve(__dirname, '..');
const distRoot = path.join(appRoot, 'dist');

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

async function typeTerminalCommand(page, hostSel, command) {
  const before = Number((await page.locator(hostSel).getAttribute('data-shell-command-count')) || 0);
  await page.locator(hostSel).click({ position: { x: 80, y: 70 } });
  await page.keyboard.type(command);
  await page.keyboard.press('Enter');
  await page.waitForFunction(
    ([sel, prev]) => {
      const el = document.querySelector(sel);
      return (
        !!el &&
        Number(el.dataset.shellCommandCount || 0) > prev &&
        el.dataset.shellState === 'idle'
      );
    },
    [hostSel, before],
    { timeout: 30000 },
  );
}

async function pasteTerminal(page, hostSel, text) {
  await page.locator(hostSel).click({ position: { x: 80, y: 70 } });
  await page.evaluate(
    ([sel, payload]) => {
      const textarea = document.querySelector(`${sel} .xterm-helper-textarea`);
      if (!textarea) throw new Error('xterm textarea missing');
      textarea.focus();
      const event = new Event('paste', { bubbles: true, cancelable: true });
      Object.defineProperty(event, 'clipboardData', {
        value: {
          getData: (type) => (type === 'text/plain' ? payload : ''),
        },
      });
      textarea.dispatchEvent(event);
    },
    [hostSel, text],
  );
}

async function runContinuation(page, hostSel, name) {
  const before = Number((await page.locator(hostSel).getAttribute('data-shell-command-count')) || 0);
  await page.locator(hostSel).click({ position: { x: 80, y: 70 } });
  await page.keyboard.type('for item in alpha beta');
  await page.keyboard.press('Enter');
  await page.waitForFunction(
    ([sel, prev]) => {
      const el = document.querySelector(sel);
      return (
        !!el &&
        el.dataset.shellContinuation === 'true' &&
        Number(el.dataset.shellCommandCount || 0) === prev &&
        el.dataset.shellState === 'idle'
      );
    },
    [hostSel, before],
    { timeout: 5000 },
  );
  await waitTerminal(page, hostSel, '> ');
  const promptText = await page.locator(hostSel).innerText();
  await page.keyboard.type('do');
  await page.keyboard.press('Enter');
  await page.waitForFunction(
    ([sel]) => document.querySelector(sel)?.dataset.shellContinuation === 'true',
    [hostSel],
    { timeout: 5000 },
  );
  await page.keyboard.type(`echo "${name}:$item" | tr a-z A-Z`);
  await page.keyboard.press('Enter');
  await page.waitForFunction(
    ([sel]) => document.querySelector(sel)?.dataset.shellContinuation === 'true',
    [hostSel],
    { timeout: 5000 },
  );
  await page.keyboard.type('done');
  await page.keyboard.press('Enter');
  await page.waitForFunction(
    ([sel, prev]) => {
      const el = document.querySelector(sel);
      return (
        !!el &&
        Number(el.dataset.shellCommandCount || 0) > prev &&
        el.dataset.shellState === 'idle' &&
        el.dataset.shellContinuation !== 'true'
      );
    },
    [hostSel, before],
    { timeout: 30000 },
  );
  await waitTerminal(page, hostSel, `${name.toUpperCase()}:ALPHA`);
  const after = Number((await page.locator(hostSel).getAttribute('data-shell-command-count')) || 0);
  return { before, after, promptText };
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
    await context.addInitScript(() => {
      window.__cspViolations = [];
      document.addEventListener('securitypolicyviolation', (event) => {
        window.__cspViolations.push(`${event.effectiveDirective} ${event.blockedURI}`);
      });
    });

    let page = await context.newPage();
    watch(page);

    // Home
    const homeResponse = await page.goto(url + '/', { waitUntil: 'load' });
    const homeHeaders = homeResponse ? homeResponse.headers() : {};
    check('production home returns 200', homeResponse && homeResponse.status() === 200, homeResponse && homeResponse.status());
    check(
      'production CSP header received by browser',
      (homeHeaders['content-security-policy'] || '').includes("default-src 'self'") &&
        (homeHeaders['content-security-policy'] || '').includes("'wasm-unsafe-eval'") &&
        (homeHeaders['content-security-policy'] || '').includes("frame-ancestors 'none'"),
      homeHeaders['content-security-policy'],
    );
    check(
      'production security headers received by browser',
      homeHeaders['x-content-type-options'] === 'nosniff' &&
        homeHeaders['x-frame-options'] === 'DENY' &&
        homeHeaders['referrer-policy'] === 'strict-origin-when-cross-origin' &&
        (homeHeaders['strict-transport-security'] || '').includes('max-age='),
      {
        nosniff: homeHeaders['x-content-type-options'],
        frame: homeHeaders['x-frame-options'],
        referrer: homeHeaders['referrer-policy'],
        hsts: homeHeaders['strict-transport-security'],
      },
    );
    check('no CSP violations on home', (await page.evaluate(() => window.__cspViolations.length)) === 0, await page.evaluate(() => window.__cspViolations));
    check('home title', (await page.title()).includes('Anvesana'), await page.title());
    check('home hero heading', await page.locator('h1').first().isVisible());
    check('home shows 0/5 progress', (await page.locator('[data-progress-summary]').first().innerText()).includes('0 / 14'));
    check('home lists lessons and labs', (await page.locator('.curriculum-row').count()) >= 10);
    check(
      'home has linked lessons and challenges',
      (await page.locator('.curriculum-row[href^="/lessons/"]').count()) >= 5 &&
        (await page.locator('.curriculum-row[href^="/challenges/"]').count()) >= 5,
    );

    const notFoundPage = await context.newPage();
    const notFoundResponse = await notFoundPage.goto(url + '/missing-page/', { waitUntil: 'load' });
    check('404 page returns 404 status', notFoundResponse && notFoundResponse.status() === 404, notFoundResponse && notFoundResponse.status());
    check(
      '404 page renders recovery links',
      (await notFoundPage.locator('[data-not-found]').innerText()).includes('not in this workspace') &&
        (await notFoundPage.locator('[data-not-found] a[href="/"]').count()) === 1,
    );
    check(
      'no CSP violations on 404 page',
      (await notFoundPage.evaluate(() => window.__cspViolations.length)) === 0,
      await notFoundPage.evaluate(() => window.__cspViolations),
    );
    await notFoundPage.close();

    // Lessons index + reader + local lesson completion persistence.
    await page.goto(url + '/lessons/', { waitUntil: 'load' });
    check('lessons index lists fourteen lessons', (await page.locator('[data-lesson-progress]').count()) === 14);
    check('lessons index progress summary', (await page.locator('[data-progress-summary]').innerText()).includes('0 / 14'));

    await page.goto(url + '/lessons/reading-logs-with-grep/', { waitUntil: 'load' });
    check('lesson page title', (await page.locator('h1').innerText()).includes('Incident log search with grep'));
    check('lesson objectives rendered', (await page.locator('.lesson-objectives li').count()) >= 3);
    const lessonExamples = await page.locator('.example-command code').allInnerTexts();
    check('lesson example rendered', lessonExamples.some((text) => text.includes('grep')), lessonExamples);
    check('lesson links practice lab', (await page.locator('.practice-link[href="/challenges/count-errors/"]').count()) === 1);
    await page.click('#lesson-complete');
    check(
      'lesson badge marks read',
      (await page.locator('#lesson-status-badge').innerText()).trim().toLowerCase() === 'read',
    );
    const lessonSaved = await page.evaluate(() =>
      JSON.parse(localStorage.getItem('anvesana.progress.v1') || '{"challenges":{}}'),
    );
    check('lesson progress in localStorage', lessonSaved.lessons?.['reading-logs-with-grep']?.completed === true);
    await page.reload({ waitUntil: 'load' });
    check(
      'lesson completion survives reload',
      (await page.locator('#lesson-status-badge').innerText()).trim().toLowerCase() === 'read',
    );
    await page.goto(url + '/', { waitUntil: 'load' });
    check('home reflects lesson progress', (await page.locator('[data-progress-summary]').first().innerText()).includes('1 / 14 lessons'));

    // Lesson persistence failure is surfaced and does not flip local state.
    await page.goto(url + '/lessons/reading-logs-with-grep/', { waitUntil: 'load' });
    await page.evaluate(() => {
      window.__origSetItem = Storage.prototype.setItem;
      Storage.prototype.setItem = function (key, value) {
        if (key === 'anvesana.progress.v1') throw new Error('simulated quota failure');
        return window.__origSetItem.call(this, key, value);
      };
    });
    await page.click('#lesson-complete');
    const lessonFailNote = await page.locator('#lesson-complete-note').innerText();
    check('lesson progress save failure is surfaced', lessonFailNote.includes('Could not save progress'), lessonFailNote);
    check(
      'failed lesson save leaves completion unchanged',
      (await page.locator('#lesson-status-badge').innerText()).trim().toLowerCase() === 'read',
    );
    await page.evaluate(() => {
      Storage.prototype.setItem = window.__origSetItem;
    });

    // Challenge list + export control
    await page.goto(url + '/challenges/', { waitUntil: 'load' });
    check('challenge list has five challenges', (await page.locator('.challenge-card').count()) === 5);
    check('challenge list progress', (await page.locator('[data-progress-summary]').innerText()).includes('0 / 5'));
    check('challenge list export control', await page.locator('#export-progress').isVisible());

    // Challenge lab: run, reject hard-coded visible answer, accept valid answer, persist.
    await page.goto(url + '/challenges/count-errors/', { waitUntil: 'load' });
    await waitState(page, '#challenge-root', 'ready');
    check('no CSP violations in challenge lab', (await page.evaluate(() => window.__cspViolations.length)) === 0, await page.evaluate(() => window.__cspViolations));
    check('challenge nearly-fullscreen lab layout', await page.locator('.lab-shell .lab-workspace').isVisible());
    check('challenge brief pane present', await page.locator('.lab-brief .brief-section').first().isVisible());
    check('challenge split divider visible on desktop', await page.locator('#lab-divider').isVisible());
    check('challenge related lesson linked', (await page.locator('.related-lesson[href="/lessons/reading-logs-with-grep/"]').count()) === 1);
    await page.focus('#lab-divider');
    await page.keyboard.press('ArrowRight');
    check(
      'challenge divider resizes via keyboard',
      Number(await page.locator('#lab-divider').getAttribute('aria-valuenow')) > 400,
    );
    check('challenge visible fixture shown', (await page.locator('.fixture-file pre').first().innerText()).includes('ERROR disk full'));

    await typeTerminalCommand(page, '#challenge-terminal', 'grep -c ERROR app.log');
    await waitTerminal(page, '#challenge-terminal', '3');
    check('challenge run renders stdout in xterm', true);
    check(
      'terminal command auto-fills check answer box',
      (await page.locator('#challenge-input').inputValue()) === 'grep -c ERROR app.log',
    );
    const beforeCheck = await page.evaluate(() => JSON.parse(localStorage.getItem('anvesana.progress.v1') || '{"challenges":{}}'));
    check('running alone does not record progress', !beforeCheck.challenges['count-errors']);

    await page.fill('#challenge-input', 'echo 3');
    await page.click('#check-command');
    await page.waitForSelector('#validation-result[data-status="fail"]');
    const failText = await page.locator('#validation-result').innerText();
    check('hard-coded answer rejected with classification', failText.includes('hard_coded_output'), failText);
    const afterFail = await page.evaluate(() => JSON.parse(localStorage.getItem('anvesana.progress.v1') || '{"challenges":{}}'));
    check('failed check does not record progress', !afterFail.challenges['count-errors']);

    await typeTerminalCommand(page, '#challenge-terminal', 'grep -c ERROR app.log');
    check(
      'check box refreshed from terminal after failed check',
      (await page.locator('#challenge-input').inputValue()) === 'grep -c ERROR app.log',
    );
    await page.click('#check-command');
    await page.waitForSelector('#validation-result[data-status="pass"]');
    const passText = await page.locator('#validation-result').innerText();
    check('correct answer accepted', passText.includes('Passed'), passText);
    check(
      'progress badge updated',
      (await page.locator('#challenge-progress').innerText()).trim().toLowerCase() === 'completed',
    );
    const afterPass = await page.evaluate(() => JSON.parse(localStorage.getItem('anvesana.progress.v1') || '{"challenges":{}}'));
    check('progress written in localStorage on pass', afterPass.challenges['count-errors']?.passed === true);

    await page.reload({ waitUntil: 'load' });
    await waitState(page, '#challenge-root', 'ready');
    check(
      'progress survives reload',
      (await page.locator('#challenge-progress').innerText()).trim().toLowerCase() === 'completed',
    );

    // Challenge persistence failure is surfaced while still reporting the pass.
    await page.evaluate(() => {
      window.__origSetItem = Storage.prototype.setItem;
      Storage.prototype.setItem = function (key, value) {
        if (key === 'anvesana.progress.v1') throw new Error('simulated quota failure');
        return window.__origSetItem.call(this, key, value);
      };
    });
    await typeTerminalCommand(page, '#challenge-terminal', 'grep -c ERROR app.log');
    await page.click('#check-command');
    await page.waitForSelector('#validation-result[data-status="pass"]');
    const challengeFailText = await page.locator('#validation-result').innerText();
    check(
      'challenge progress save failure is surfaced',
      challengeFailText.includes('Passed') && challengeFailText.includes('could not be saved'),
      challengeFailText,
    );
    await page.evaluate(() => {
      Storage.prototype.setItem = window.__origSetItem;
    });

    const challengeLoop = await runContinuation(page, '#challenge-terminal', 'challenge');
    check(
      'challenge terminal shows continuation prompt for incomplete command',
      challengeLoop.promptText.includes('> '),
      challengeLoop.promptText.slice(-200),
    );
    check(
      'challenge terminal submits completed multiline command once',
      challengeLoop.after === challengeLoop.before + 1,
      challengeLoop,
    );
    const challengePasteBefore = Number(
      (await page.locator('#challenge-terminal').getAttribute('data-shell-command-count')) || 0,
    );
    await pasteTerminal(
      page,
      '#challenge-terminal',
      'echo paste-one | tr a-z A-Z\necho paste-two | tr a-z A-Z\n',
    );
    await page.waitForFunction(
      (prev) => {
        const el = document.querySelector('#challenge-terminal');
        return (
          !!el &&
          Number(el.dataset.shellCommandCount || 0) >= prev + 2 &&
          el.dataset.shellState === 'idle' &&
          el.dataset.shellContinuation !== 'true'
        );
      },
      challengePasteBefore,
      { timeout: 30000 },
    );
    await waitTerminal(page, '#challenge-terminal', 'PASTE-ONE');
    await waitTerminal(page, '#challenge-terminal', 'PASTE-TWO');
    check('challenge terminal multi-line paste runs every line', true);

    // Full Terminal: IndexedDB persistence and two-tab writer lock.
    await page.goto(url + '/terminal/', { waitUntil: 'load' });
    await waitState(page, '#terminal-root', 'ready');
    check('no CSP violations in Full Terminal', (await page.evaluate(() => window.__cspViolations.length)) === 0, await page.evaluate(() => window.__cspViolations));
    await typeTerminalCommand(page, '#terminal-host', 'echo persisted-value > notes.txt; cat notes.txt');
    await waitTerminal(page, '#terminal-host', 'persisted-value');
    check('terminal accepts direct shell input', true);

    await page.reload({ waitUntil: 'load' });
    await waitState(page, '#terminal-root', 'ready');
    await typeTerminalCommand(page, '#terminal-host', 'cat notes.txt');
    await waitTerminal(page, '#terminal-host', 'persisted-value');
    check('workspace survives reload via IndexedDB', true);

    // A command that mutates the workspace but exits non-zero must still sync.
    await typeTerminalCommand(page, '#terminal-host', 'echo failed-sync-value > failed.txt; false');
    await page.reload({ waitUntil: 'load' });
    await waitState(page, '#terminal-root', 'ready');
    await typeTerminalCommand(page, '#terminal-host', 'cat failed.txt');
    await waitTerminal(page, '#terminal-host', 'failed-sync-value');
    check('failed command still syncs workspace changes to IndexedDB', true);

    const [download] = await Promise.all([
      page.waitForEvent('download'),
      page.click('#export-workspace'),
    ]);
    const downloadPath = await download.path();
    const exported = JSON.parse(fs.readFileSync(downloadPath, 'utf8'));
    check(
      'workspace export downloads validated JSON',
      download.suggestedFilename() === 'anvesana-workspace.json' &&
        exported.schema === 'anvesana.workspace.v1' &&
        exported.files['notes.txt'] === 'persisted-value\n',
      { filename: download.suggestedFilename(), exported },
    );

    await page.setInputFiles('#import-workspace-file', {
      name: 'bad.json',
      mimeType: 'application/json',
      buffer: Buffer.from(JSON.stringify({ schema: 'anvesana.workspace.v1', files: { '../evil.txt': 'x' } })),
    });
    await page.waitForSelector('#workspace-import-preview.fail');
    const badImportText = await page.locator('#workspace-import-preview').innerText();
    check(
      'unsafe workspace import rejected',
      badImportText.includes('Import rejected') && badImportText.includes('unsafe path'),
      badImportText,
    );

    await page.setInputFiles('#import-workspace-file', {
      name: 'backup.json',
      mimeType: 'application/json',
      buffer: Buffer.from(
        JSON.stringify({
          schema: 'anvesana.workspace.v1',
          files: { 'notes.txt': 'persisted-value\n', 'imported.txt': 'restored-value\n' },
        }),
      ),
    });
    await page.waitForSelector('#workspace-import-preview.warning');
    const importPreviewText = await page.locator('#workspace-import-preview').innerText();
    check(
      'workspace import shows preview before applying',
      importPreviewText.includes('Import preview') && importPreviewText.includes('2 file(s)'),
      importPreviewText,
    );
    await page.click('#confirm-workspace-import');
    await page.waitForSelector('#workspace-import-preview.success');
    await waitState(page, '#terminal-root', 'ready');
    await waitTerminal(page, '#terminal-host', 'Imported 2 file(s) into /work.');
    await typeTerminalCommand(page, '#terminal-host', 'cat imported.txt');
    await waitTerminal(page, '#terminal-host', 'restored-value');
    check('workspace import replaces engine workspace', true);

    await page.reload({ waitUntil: 'load' });
    await waitState(page, '#terminal-root', 'ready');
    await typeTerminalCommand(page, '#terminal-host', 'cat imported.txt');
    await waitTerminal(page, '#terminal-host', 'restored-value');
    check('imported workspace survives reload', true);

    await typeTerminalCommand(page, '#terminal-host', 'echo history-line');
    const historyCountBefore = Number(
      await page.locator('#terminal-host').getAttribute('data-shell-command-count'),
    );
    await page.locator('#terminal-host').click({ position: { x: 80, y: 70 } });
    await page.keyboard.press('ArrowUp');
    await page.keyboard.press('Enter');
    await page.waitForFunction(
      (prev) => {
        const el = document.querySelector('#terminal-host');
        return (
          !!el &&
          Number(el.dataset.shellCommandCount || 0) > prev &&
          el.dataset.shellState === 'idle'
        );
      },
      historyCountBefore,
      { timeout: 15000 },
    );
    check('terminal history recalls previous command', true);

    const storedHistory = await page.evaluate(() =>
      JSON.parse(localStorage.getItem('anvesana.command-history.v1') || '[]'),
    );
    check('command history persisted to local storage', storedHistory.includes('echo history-line'), storedHistory.slice(-4));

    await page.reload({ waitUntil: 'load' });
    await waitState(page, '#terminal-root', 'ready');
    const reloadedHistoryCount = Number(
      await page.locator('#terminal-host').getAttribute('data-shell-command-count'),
    );
    await page.locator('#terminal-host').click({ position: { x: 80, y: 70 } });
    await page.keyboard.press('ArrowUp');
    await waitTerminal(page, '#terminal-host', 'echo history-line');
    check('command history restored after reload', true);
    await page.keyboard.press('Enter');
    await page.waitForFunction(
      (prev) => {
        const el = document.querySelector('#terminal-host');
        return (
          !!el &&
          Number(el.dataset.shellCommandCount || 0) > prev &&
          el.dataset.shellState === 'idle'
        );
      },
      reloadedHistoryCount,
      { timeout: 15000 },
    );
    check('restored history entry can be executed after reload', true);

    const terminalLoop = await runContinuation(page, '#terminal-host', 'terminal');
    check(
      'full terminal shows continuation prompt for incomplete command',
      terminalLoop.promptText.includes('> '),
      terminalLoop.promptText.slice(-200),
    );
    check(
      'full terminal submits completed multiline command once',
      terminalLoop.after === terminalLoop.before + 1,
      terminalLoop,
    );
    const terminalPasteBefore = Number(
      (await page.locator('#terminal-host').getAttribute('data-shell-command-count')) || 0,
    );
    await pasteTerminal(
      page,
      '#terminal-host',
      'echo paste-one | tr a-z A-Z\necho paste-two | tr a-z A-Z\n',
    );
    await page.waitForFunction(
      (prev) => {
        const el = document.querySelector('#terminal-host');
        return (
          !!el &&
          Number(el.dataset.shellCommandCount || 0) >= prev + 2 &&
          el.dataset.shellState === 'idle' &&
          el.dataset.shellContinuation !== 'true'
        );
      },
      terminalPasteBefore,
      { timeout: 30000 },
    );
    await waitTerminal(page, '#terminal-host', 'PASTE-ONE');
    await waitTerminal(page, '#terminal-host', 'PASTE-TWO');
    check('full terminal multi-line paste runs every line', true);

    // Simulated persistence failure: command runs, save error is visible, retry clears it.
    await page.evaluate(() => {
      window.__origIdbPut = IDBObjectStore.prototype.put;
      IDBObjectStore.prototype.put = function () {
        throw new Error('simulated IndexedDB failure');
      };
    });
    await typeTerminalCommand(page, '#terminal-host', 'echo retry-value > retry.txt');
    await page.waitForSelector('#terminal-notice:not([hidden])');
    const saveFailNotice = await page.locator('#terminal-notice').innerText();
    check('workspace save failure is surfaced in terminal', saveFailNotice.includes('Workspace save failed'), saveFailNotice);
    await page.evaluate(() => {
      IDBObjectStore.prototype.put = window.__origIdbPut;
    });
    await typeTerminalCommand(page, '#terminal-host', 'cat retry.txt');
    await waitTerminal(page, '#terminal-host', 'retry-value');
    check(
      'workspace sync retries and clears failure notice after recovery',
      (await page.locator('#terminal-notice').getAttribute('hidden')) !== null,
    );

    const page2 = await context.newPage();
    watch(page2);
    await page2.goto(url + '/terminal/', { waitUntil: 'load' });
    await waitState(page2, '#terminal-root', 'readonly');
    check(
      'second tab terminal shell disabled',
      (await page2.locator('#terminal-host').getAttribute('data-shell-enabled')) === 'false',
    );
    check('second tab shows read-only notice', await page2.locator('#terminal-notice').isVisible());
    check('second tab import disabled', await page2.locator('#import-workspace').isDisabled());
    const readonlyBefore = await page2.locator('#terminal-host').getAttribute('data-shell-command-count');
    await page2.locator('#terminal-host').click({ position: { x: 80, y: 70 } });
    await page2.keyboard.type('echo should-not-run');
    await page2.keyboard.press('Enter');
    await page2.waitForTimeout(150);
    check(
      'second tab ignores typed shell input',
      (await page2.locator('#terminal-host').getAttribute('data-shell-command-count')) === readonlyBefore,
    );

    await page.close();
    await page2.waitForTimeout(400);
    await page2.reload({ waitUntil: 'load' });
    await waitState(page2, '#terminal-root', 'ready');
    check(
      'closing writer promotes reloaded second tab',
      (await page2.locator('#terminal-host').getAttribute('data-shell-enabled')) === 'true',
    );
    await typeTerminalCommand(page2, '#terminal-host', 'cat notes.txt');
    await waitTerminal(page2, '#terminal-host', 'persisted-value');
    check('promoted tab can still read persisted workspace', true);
    await page2.close();

    // Mobile content readability and no horizontal overflow.
    const mobile = await context.newPage();
    watch(mobile);
    await mobile.setViewportSize({ width: 390, height: 844 });
    for (const route of ['/', '/lessons/', '/lessons/reading-logs-with-grep/', '/challenges/', '/challenges/count-errors/']) {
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
  const { startStaticServer } = await import('../scripts/static-server.mjs');
  const preview = await startStaticServer({ root: distRoot, port: 0 });
  const url = preview.url;
  const out = { schema: 'anvesana.app-browser.v1', runs: [] };
  for (const [name, type] of [['chromium', chromium], ['firefox', firefox]]) {
    try {
      out.runs.push(await runBrowser(name, type, url));
    } catch (e) {
      out.runs.push({ browser: name, error: String((e && e.stack) || e) });
    }
  }
  await preview.close();
  const outPath = process.argv[2] || path.join(appRoot, 'tests', 'mvp-result.json');
  fs.writeFileSync(outPath, JSON.stringify(out, null, 2));
  console.log(JSON.stringify(out, null, 2));
  const failed = out.runs.some(
    (r) => r.error || r.passed !== r.total || (r.consoleErrors && r.consoleErrors.length > 0),
  );
  if (failed) process.exit(1);
})();
