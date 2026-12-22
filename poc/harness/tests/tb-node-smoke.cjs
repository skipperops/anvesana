#!/usr/bin/env node
/* TB (wasm32-wasip1 reactor under Node WASI) walking-skeleton + contract evidence (T06).
 * The module imports only the six permitted wasi_snapshot_preview1 functions and
 * all file/command access still goes through the Rust VFS.
 */
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const { WASI } = require('node:wasi');
const repo = path.resolve(__dirname, '../../..');
const wasmPath = process.argv[3] || path.join(repo, 'poc/engine/target/wasm32-wasip1/release/anvesana_wasm.wasm');
const outPath = process.argv[2];
const bytes = fs.readFileSync(wasmPath);
const results = [];
function check(name, cond, detail) { results.push({ name, pass: !!cond, detail: cond ? undefined : detail }); }
async function fresh() {
  const wasi = new WASI({ version: 'preview1', args: ['anvesana'], env: {}, returnOnExit: true });
  const mod = await WebAssembly.compile(bytes);
  const inst = await WebAssembly.instantiate(mod, { wasi_snapshot_preview1: wasi.wasiImport });
  wasi.initialize(inst);
  const ex = inst.exports;
  return (msg) => {
    const buf = Buffer.from(JSON.stringify(msg), 'utf8');
    const ptr = ex.anv_alloc(buf.length);
    new Uint8Array(ex.memory.buffer, ptr, buf.length).set(buf);
    ex.anv_dispatch(ptr, buf.length);
    ex.anv_free(ptr, buf.length);
    return JSON.parse(Buffer.from(new Uint8Array(ex.memory.buffer, ex.anv_output_ptr(), ex.anv_output_len())).toString('utf8'));
  };
}
(async () => {
  const beforeHash = crypto.createHash('sha256').update(bytes).digest('hex');
  const send = await fresh();
  let r = send({ type: 'init', mode: 'workspace', fixtures: { 'hello.txt': 'hello vfs\n', 'f.txt': 'one\ntwo\n' } });
  check('TB init workspace', r.ok === true && r.mode === 'workspace', r);
  const scripts = [
    ['echo hi', 'hi\n', 0],
    ['cat hello.txt', 'hello vfs\n', 0],
    ['echo a > f; echo b >> f; cat f', 'a\nb\n', 0],
    ['cat < hello.txt', 'hello vfs\n', 0],
    ['echo a | cat', 'a\n', 0],
    ['f() { echo "fn:$1"; }; f ok', 'fn:ok\n', 0],
    ['for x in a b c; do echo $x; done', 'a\nb\nc\n', 0],
    ['echo $(echo sub)', 'sub\n', 0],
    ["cat <<'EOF'\nline1\nline2\nEOF", 'line1\nline2\n', 0],
    ["awk 'BEGIN { print 6 * 7 }'", '42\n', 0],
    ['printf "x\\ny\\n" | grep y', 'y\n', 0],
    ['cat f.txt | grep t | wc -l', '1\n', 0]
  ];
  send({ type: 'init', mode: 'challenge', fixtures: { 'hello.txt': 'hello vfs\n', 'f.txt': 'one\ntwo\n' } });
  for (const [script, expected, status] of scripts) {
    r = send({ type: 'exec', cmdline: script });
    check('TB exec ' + script.split('\n')[0].slice(0, 40), r.stdout === expected && r.exitStatus === status, r);
  }
  r = send({ type: 'fs.read', path: '/work/hello.txt' });
  check('TB challenge refuses fs.read', r.ok === false, r);
  r = send({ type: 'parse', script: 'echo a > /work/x | cat' });
  check('TB parse-only tree returned', r.ok === true && r.executed === false && typeof r.ast === 'string' && r.ast.includes('Pipeline'), r);
  send({ type: 'init', mode: 'workspace', fixtures: { 'notes.txt': 'ws\n' } });
  r = send({ type: 'fs.write', path: '/work/persist.txt', content: 'saved\n' });
  check('TB workspace fs.write', r.ok === true, r);
  const snap = send({ type: 'snapshot' });
  send({ type: 'exec', cmdline: 'echo temp > temp.txt' });
  r = send({ type: 'restore', base64: snap.base64 });
  check('TB restore byte-identical hash', r.ok === true && r.hash === snap.hash, r);
  // 100 fresh instances for TB isolation analogue.
  let clean = true;
  for (let i = 0; i < 100; i++) {
    const s = await fresh();
    const init = s({ type: 'init', mode: 'challenge', fixtures: { 'a.txt': 'ok\n' } });
    const o = s({ type: 'exec', cmdline: 'cat a.txt; echo leaked > x' });
    const c = s({ type: 'exec', cmdline: 'test -e x || echo clean' });
    if (!init.ok || o.stdout !== 'ok\n' || c.stdout !== 'clean\n') { clean = false; break; }
  }
  check('TB 100 fresh instances clean', clean);
  const afterHash = crypto.createHash('sha256').update(bytes).digest('hex');
  check('TB artifact unchanged', beforeHash === afterHash);
  const summary = { schema: 'anvesana.tb-node-smoke.v1', wasm: wasmPath, sha256: beforeHash, total: results.length, passed: results.filter(x => x.pass).length, results };
  const s = JSON.stringify(summary, null, 2);
  if (outPath) fs.writeFileSync(outPath, s);
  console.log(JSON.stringify({ passed: summary.passed, total: summary.total }));
  if (summary.passed !== summary.total) process.exit(1);
})();
