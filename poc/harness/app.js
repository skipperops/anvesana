/* Browser harness: Worker + WASM engine + xterm.js terminal + persistence checks.
 * Challenge sessions are memory-only; the workspace bridge is never passed to the worker.
 */
(function () {
  'use strict';
  const statusEl = document.getElementById('status');
  const termEl = document.getElementById('terminal');
  const resultEl = document.getElementById('test-result');
  const form = document.getElementById('command-form');
  const input = document.getElementById('command-input');
  const selftestBtn = document.getElementById('selftest');

  const term = new Terminal({ convertEol: true, fontSize: 13, theme: { background: '#0b0f13' }, cols: 100, rows: 18 });
  term.open(termEl);
  term.writeln('Anvesana engine harness ready.');

  function makeWorker() {
    const worker = new Worker('./worker.js');
    let seq = 0;
    const pending = new Map();
    let readyResolve, readyReject;
    const ready = new Promise((resolve, reject) => { readyResolve = resolve; readyReject = reject; });
    worker.onmessage = (event) => {
      const msg = event.data || {};
      if (msg.type === 'ready') { readyResolve(msg); return; }
      if (msg.type === 'fatal') {
        if (msg.id !== undefined && pending.has(msg.id)) {
          const p = pending.get(msg.id); pending.delete(msg.id); p.reject(new Error(msg.error));
        } else { readyReject(new Error(msg.error)); }
        return;
      }
      if (msg.type === 'response' && pending.has(msg.id)) {
        const p = pending.get(msg.id); pending.delete(msg.id); p.resolve(msg.response);
      }
    };
    worker.onerror = (e) => { readyReject(new Error('worker error: ' + e.message)); };
    worker.postMessage({ type: 'boot', wasmUrl: './engine.wasm' });
    return {
      ready,
      worker,
      request(msg) {
        return new Promise((resolve, reject) => {
          const id = ++seq;
          pending.set(id, { resolve, reject });
          worker.postMessage(Object.assign({}, msg, { id }));
        });
      },
      terminate() { worker.terminate(); }
    };
  }

  let readOnly = false;
  const P0 = window.AnvesanaPersistence;
  const lockReady = (P0 && P0.acquireWriterLock
    ? P0.acquireWriterLock('anvesana-workspace-writer')
    : Promise.resolve({ acquired: true, release: async () => {} })
  ).then((lock) => {
    if (!lock.acquired) {
      readOnly = true;
      input.disabled = true;
      const submit = form.querySelector('button[type=submit]');
      if (submit) submit.disabled = true;
      statusEl.textContent = 'read-only (another tab owns the workspace)';
      term.writeln('Read-only: another tab is the workspace writer.');
    }
    return lock;
  });

  const session = makeWorker();
  const ready = session.ready.then((msg) => {
    if (!readOnly) statusEl.textContent = 'ready (ABI ' + msg.abi + ')';
    return msg;
  }).catch((e) => {
    statusEl.textContent = 'fatal: ' + e.message;
    term.writeln('FATAL: ' + e.message);
    throw e;
  });

  async function runCommand(cmdline) {
    term.write('$ ' + cmdline + '\r\n');
    const res = await session.request({ type: 'exec', cmdline });
    if (res.stdout) term.write(res.stdout.replace(/\n/g, '\r\n'));
    if (res.stderr) term.write('\x1b[31m' + res.stderr.replace(/\n/g, '\r\n') + '\x1b[0m');
    if (res.limitHit) term.writeln('[limit-hit]');
    if (res.exitStatus !== 0) term.writeln('[exit ' + res.exitStatus + ']');
    return res;
  }

  form.addEventListener('submit', (e) => {
    e.preventDefault();
    if (readOnly) {
      term.writeln('Read-only: another tab is the workspace writer.');
      return;
    }
    const cmd = input.value;
    if (!cmd.trim()) return;
    input.value = '';
    ready.then(() => runCommand(cmd)).catch(err => term.writeln('ERROR: ' + err.message));
  });

  function check(results, name, cond, detail) {
    results.push({ name, pass: !!cond, detail: cond ? undefined : detail });
    if (!cond) term.writeln('FAIL ' + name + ': ' + JSON.stringify(detail));
  }

  async function selftest() {
    const results = [];
    await ready;
    await session.request({ type: 'init', mode: 'challenge', fixtures: { 'hello.txt': 'hello vfs\n', 'data.txt': 'a:1\nb:2\na:3\n' } });
    const smoke = [
      ['echo hi', 'hi\n'],
      ['cat hello.txt', 'hello vfs\n'],
      ['echo a > f; echo b >> f; cat < f', 'a\nb\n'],
      ['echo a | cat', 'a\n'],
      ['printf "x\\ny\\n" | grep y', 'y\n'],
      ['f() { echo "fn:$1"; }; f ok', 'fn:ok\n'],
      ['for x in a b c; do echo $x; done', 'a\nb\nc\n'],
      ['echo $(echo sub)', 'sub\n'],
      ["cat <<'EOF'\nline1\nline2\nEOF", 'line1\nline2\n'],
      ['cat data.txt | awk -F: \'{ s += $2 } END { print s }\'', '6\n']
    ];
    for (const [cmd, expected] of smoke) {
      const res = await session.request({ type: 'exec', cmdline: cmd });
      check(results, 'smoke: ' + cmd, res.stdout === expected && res.exitStatus === 0, res);
    }
    const fsr = await session.request({ type: 'fs.read', path: '/workspace/notes.txt' });
    check(results, 'challenge refuses fs.read', fsr.ok === false, fsr);
    const replay = await session.request({ type: 'exec', mode: 'workspace', cmd: 'cat notes.txt' });
    check(results, 'challenge refuses replayed workspace message', replay.ok === false, replay);

    await session.request({ type: 'init', mode: 'workspace', fixtures: { 'note.txt': 'keep\n' } });
    const w = await session.request({ type: 'fs.write', path: '/work/saved.txt', content: 'persist\n' });
    check(results, 'workspace fs.write', w.ok === true, w);
    const snap = await session.request({ type: 'snapshot' });
    check(results, 'snapshot hash', typeof snap.hash === 'string' && snap.hash.length === 64, snap);
    await session.request({ type: 'exec', cmdline: 'echo junk > /work/saved.txt' });
    const restored = await session.request({ type: 'restore', base64: snap.base64 });
    check(results, 'snapshot restore hash', restored.ok === true && restored.hash === snap.hash, restored);
    const readBack = await session.request({ type: 'fs.read', path: '/work/saved.txt' });
    check(results, 'restore byte-identical', readBack.content === 'persist\n', readBack);
    const reset = await session.request({ type: 'reset' });
    check(results, 'reset message', reset.ok === true, reset);

    const r = await session.request({ type: 'interrupt' });
    check(results, 'interrupt message', r.ok === true && r.type === 'interrupted', r);

    // Persistence boundaries: Local Storage progress only on validated pass; IndexedDB workspace.
    const P = window.AnvesanaPersistence;
    const mem = new Map();
    const storage = { getItem: k => mem.has(k) ? mem.get(k) : null, setItem: (k, v) => mem.set(k, String(v)) };
    check(results, 'progress rejects unvalidated write', P.recordValidatedPass(storage, 'c1', { status: 'fail' }) === false);
    check(results, 'progress writes on pass', P.recordValidatedPass(storage, 'c1', { status: 'pass' }) === true && P.loadProgress(storage).challenges.c1.passed === true);
    check(results, 'malformed import rejected', P.parseImportJSON('{bad', 'workspace').ok === false);
    check(results, 'traversal import rejected', P.parseImportJSON(JSON.stringify({ schema: P.WORKSPACE_SCHEMA, files: { '../evil': 'x' } }), 'workspace').ok === false);
    check(results, 'oversized import rejected', P.parseImportJSON('x'.repeat(P.MAX_IMPORT_BYTES + 1), 'progress').ok === false);
    const preview = P.parseImportJSON(JSON.stringify({ schema: P.WORKSPACE_SCHEMA, files: { 'notes.txt': 'hello' } }), 'workspace');
    check(results, 'safe import preview', preview.ok === true && preview.preview.files === 1, preview);
    if (window.indexedDB) {
      const ws = new P.IndexedDbWorkspace('anvesana-harness-test');
      await ws.clear();
      await ws.put('notes.txt', 'idb-persisted');
      const got = await ws.get('notes.txt');
      check(results, 'IndexedDB workspace roundtrip', got === 'idb-persisted', got);
      const exp = await ws.exportAll();
      check(results, 'IndexedDB workspace export schema', P.validateWorkspace(exp).ok === true, exp);
      await ws.clear();
    } else {
      check(results, 'IndexedDB available', false, 'missing');
    }

    // X9: 100 Worker kill/respawn cycles restore a clean session.
    let clean = true;
    for (let i = 0; i < 100; i++) {
      const w2 = makeWorker();
      try {
        await w2.ready;
        await w2.request({ type: 'init', mode: 'challenge', fixtures: { 'a.txt': 'ok\n' } });
        const out = await w2.request({ type: 'exec', cmdline: 'cat a.txt; echo leak > x' });
        const cleanCheck = await w2.request({ type: 'exec', cmdline: 'test -e x || echo clean' });
        if (out.stdout !== 'ok\n' || cleanCheck.stdout !== 'clean\n') { clean = false; w2.terminate(); break; }
      } catch (e) { clean = false; w2.terminate(); break; }
      w2.terminate();
    }
    check(results, '100 worker kill/respawn clean', clean);

    const summary = { schema: 'anvesana.browser-harness.v1', total: results.length, passed: results.filter(x => x.pass).length, results };
    window.__ANVESANA_TEST_RESULT__ = summary;
    resultEl.style.display = 'block';
    resultEl.textContent = JSON.stringify(summary, null, 2);
    statusEl.textContent = `selftest ${summary.passed}/${summary.total}`;
    return summary;
  }

  selftestBtn.addEventListener('click', () => selftest().catch(e => {
    resultEl.style.display = 'block';
    resultEl.textContent = 'selftest error: ' + (e && e.stack || e);
    window.__ANVESANA_TEST_RESULT__ = { error: String(e) };
  }));

  if (new URLSearchParams(location.search).has('selftest')) {
    ready.then(() => selftest()).catch(e => {
      window.__ANVESANA_TEST_RESULT__ = { error: String(e) };
      resultEl.style.display = 'block';
      resultEl.textContent = String(e);
    });
  }
  window.__ANVESANA_HARNESS__ = { session, selftest, lockReady, isReadOnly: () => readOnly };
})();
