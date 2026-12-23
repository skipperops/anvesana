#!/usr/bin/env node
/* Browser Worker pipeline/cancellation evidence (S-B4 kill backstop, S-B10 interrupt latency). */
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
  let measurements;
  const browser = await browserType.launch({ headless: true });
  const context = await browser.newContext();
  const page = await context.newPage();
  const checks = [];
  const check = (n, cond, detail) => checks.push({ name: n, pass: !!cond, detail: cond ? undefined : detail });
  try {
    await page.goto(url + '/index.html', { waitUntil: 'domcontentloaded' });
    await page.waitForFunction(() => window.__ANVESANA_HARNESS__ && window.__ANVESANA_HARNESS__.lockReady, null, { timeout: 30000 });
    measurements = await page.evaluate(async () => {
      const h = window.__ANVESANA_HARNESS__;
      await h.lockReady; await h.session.ready;
      await h.session.request({ type: 'init', mode: 'workspace', fixtures: { 'keep.txt': 'keep\n' } });
      // S-B10: exec runs synchronously inside the nested engine Worker while the
      // supervisor Worker stays responsive and handles interrupt during execution.
      const cmd = "echo dirty > /tmp/leak.txt; awk 'BEGIN { while (1) {} }'";
      const t0 = performance.now();
      const execP = h.session.request({ type: 'exec', cmdline: cmd })
        .then(r => ({ at: performance.now() - t0, r }));
      await new Promise(r => setTimeout(r, 20));
      const interruptStart = performance.now();
      const interruptDispatchAt = interruptStart - t0;
      const intP = h.session.request({ type: 'interrupt' })
        .then(r => ({ at: performance.now() - t0, r }));
      const mainThreadTick = performance.now() - interruptStart;
      const [execRes, intRes] = await Promise.all([execP, intP]);
      const usable = await h.session.request({ type: 'exec', cmdline: 'echo alive' });
      const leakCheck = await h.session.request({ type: 'exec', cmdline: 'test -e /tmp/leak.txt || echo clean' });
      const keep = await h.session.request({ type: 'fs.read', path: '/work/keep.txt' });
      await h.session.request({ type: 'reset' });
      const resettable = await h.session.request({ type: 'exec', cmdline: 'echo reset-ok' });
      return {
        interrupt: {
          execDurationMs: execRes.at, interruptResponseAtMs: intRes.at,
          interruptDispatchAtMs: interruptDispatchAt,
          interruptLatencyAfterDispatchMs: intRes.at - interruptDispatchAt,
          observedDuringExec: intRes.at < execRes.at && execRes.r.interrupted === true,
          execLimitHit: execRes.r.limitHit, execStatus: execRes.r.exitStatus,
          execInterrupted: execRes.r.interrupted === true,
          interruptKilled: intRes.r.killed === true,
          sessionUsableAfterInterrupt: usable.stdout === 'alive\n' && usable.exitStatus === 0
            && leakCheck.stdout === 'clean\n' && keep.content === 'keep\n'
            && resettable.stdout === 'reset-ok\n' && resettable.exitStatus === 0,
          mainThreadTimerTickDuringExecMs: mainThreadTick
        }
      };
    });
    check('S-B10 interrupt latency raw recorded', typeof measurements.interrupt.execDurationMs === 'number' && typeof measurements.interrupt.interruptLatencyAfterDispatchMs === 'number', measurements);
    check('S-B10 interrupt observed during exec', measurements.interrupt.observedDuringExec === true, measurements.interrupt);
    check('S-B10 interrupted exec ends with limit/status 124', measurements.interrupt.execLimitHit === true && measurements.interrupt.execStatus === 124 && measurements.interrupt.execInterrupted === true, measurements.interrupt);
    check('session usable and clean after interrupt/reset', measurements.interrupt.sessionUsableAfterInterrupt === true, measurements.interrupt);
    check('main thread stays responsive while Worker executes', measurements.interrupt.mainThreadTimerTickDuringExecMs < 100, measurements.interrupt);

    // S-B4 hard kill during an active long command, then respawn and restore snapshot.
    const kill = await page.evaluate(async () => {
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
        return {
          worker, ready,
          request(msg) {
            return new Promise((resolve, reject) => {
              const id = ++seq; pending.set(id, { resolve, reject });
              worker.postMessage(Object.assign({}, msg, { id }));
            });
          },
          terminate() { worker.terminate(); }
        };
      }
      const w1 = await makeWorker();
      await w1.ready;
      await w1.request({ type: 'init', mode: 'workspace', fixtures: { 'keep.txt': 'keep\n' }, limits: { max_output_bytes: 1048576, max_steps: 500000000, max_pipe_bytes: 1048576, max_depth: 32 } });
      const snap = await w1.request({ type: 'snapshot' });
      let gotResponse = false;
      w1.request({ type: 'exec', cmdline: "echo dirty > leak.txt; awk 'BEGIN { while (1) {} }'" }).then(() => { gotResponse = true; }).catch(() => {});
      await new Promise(r => setTimeout(r, 30));
      const killStart = performance.now();
      w1.terminate();
      const w2 = await makeWorker();
      await w2.ready;
      const respawnMs = performance.now() - killStart;
      await w2.request({ type: 'init', mode: 'workspace' });
      const restored = await w2.request({ type: 'restore', base64: snap.base64 });
      const list = await w2.request({ type: 'fs.list', path: '/work' });
      const names = (list.entries || []).map(e => e.name).sort();
      const note = await w2.request({ type: 'fs.read', path: '/work/keep.txt' });
      await w2.terminateForTest?.();
      w2.worker.terminate();
      return { killedResponseSeen: gotResponse, respawnMs, restoredOk: restored.ok, restoredHashMatches: restored.hash === snap.hash,
        workspaceNames: names, dirtyLeakAbsent: !names.includes('leak.txt'), keepPresent: names.includes('keep.txt'), keepContent: note.content };
    });
    check('S-B4 kill during active command ends Worker', kill.killedResponseSeen === false, kill);
    check('S-B4 respawn + snapshot restore clean', kill.restoredOk && kill.restoredHashMatches && kill.dirtyLeakAbsent && kill.keepPresent && kill.keepContent === 'keep\n', kill);
    check('S-B4 respawn under provisional 1s target', kill.respawnMs <= 1000, kill.respawnMs);
    measurements.kill = kill;
    await page.close();
  } catch (e) {
    check('browser pipeline run completed', false, String(e && e.stack || e));
    measurements = { error: String(e && e.stack || e) };
  }
  await browser.close();
  return { browser: name, checks, passed: checks.filter(c => c.pass).length, total: checks.length, measurements };
}
let url;
(async () => {
  const server = await serve();
  url = `http://127.0.0.1:${server.address().port}`;
  const out = { schema: 'anvesana.browser-pipeline.v1', runs: [] };
  for (const [name, type] of [['chromium', chromium], ['firefox', firefox]]) {
    try { out.runs.push(await runBrowser(name, type)); }
    catch (e) { out.runs.push({ browser: name, error: String(e && e.stack || e) }); }
  }
  server.close();
  const outPath = process.argv[2] || path.join(root, 'tests', 'pipeline-result.json');
  fs.writeFileSync(outPath, JSON.stringify(out, null, 2));
  console.log(JSON.stringify(out, null, 2));
  if (out.runs.some(r => r.error || r.passed !== r.total)) process.exit(1);
})();
