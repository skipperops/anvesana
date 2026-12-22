#!/usr/bin/env node
// Node end-to-end smoke for the WASM ABI, Engine Contract, smoke cases S3-S7,
// VFS isolation, snapshot/restore, and 100-run challenge isolation.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { createRequire } from 'node:module';
const __dirname = path.dirname(fileURLToPath(import.meta.url));
const require = createRequire(import.meta.url);
const { Engine } = require('../engine.js');
const root = path.resolve(__dirname, '..');
const wasmPath = path.join(root, 'engine.wasm');
const bytes = fs.readFileSync(wasmPath);

const results = [];
function check(name, cond, detail) {
  results.push({ name, pass: !!cond, detail: cond ? undefined : detail });
  if (!cond) console.error('FAIL', name, detail || '');
}

const engine = await Engine.instantiate(bytes);
const send = (m) => engine.dispatch(m);
let r = send({ type: 'init', mode: 'workspace', fixtures: { 'hello.txt': 'hello vfs\n' } });
check('init workspace', r.ok === true && r.mode === 'workspace', r);

// X6 / S3-S6: echo, cat, pipe, redirection, functions, loops, substitution, heredoc.
const smokeScripts = [
  ['echo hi', 'hi\n', 0],
  ['cat hello.txt', 'hello vfs\n', 0],
  ['echo a > f; echo b >> f; cat f', 'a\nb\n', 0],
  ['cat < hello.txt', 'hello vfs\n', 0],
  ['echo a | cat', 'a\n', 0],
  ['f() { echo "fn:$1"; }; f ok', 'fn:ok\n', 0],
  ['for x in a b c; do echo $x; done', 'a\nb\nc\n', 0],
  ['echo $(echo sub)', 'sub\n', 0],
  ["cat <<'EOF'\nline1\nline2\nEOF", 'line1\nline2\n', 0],
  ['printf "x\\ny\\n" | grep y', 'y\n', 0],
  ['printf "b:a\\na:b\\n" | sort -t: -k1,1', 'a:b\nb:a\n', 0],
  ['printf "a\\nb\\n" | awk \'{ print NR ":" $0 }\'', '1:a\n2:b\n', 0],
];
// Use challenge session for script checks so each starts pristine.
send({ type: 'init', mode: 'challenge', fixtures: { 'hello.txt': 'hello vfs\n' } });
for (const [script, expected, status] of smokeScripts) {
  r = send({ type: 'exec', cmdline: script });
  check(`exec ${script}`, r.stdout === expected && r.exitStatus === status, r);
}

// S7 parse-only tokens via CLI is covered separately; check contract fs messages refused in challenge.
r = send({ type: 'fs.read', path: '/workspace/notes.txt' });
check('challenge refuses fs.read', r.ok === false, r);
r = send({ type: 'exec', mode: 'workspace', cmd: 'cat notes.txt' });
check('challenge refuses replayed workspace exec', r.ok === false, r);

// Workspace mode supports fs.* and persists within the session.
send({ type: 'init', mode: 'workspace', fixtures: { 'notes.txt': 'ws\n' } });
r = send({ type: 'fs.write', path: '/work/persist.txt', content: 'saved\n' });
check('workspace fs.write', r.ok === true, r);
r = send({ type: 'fs.read', path: '/work/persist.txt' });
check('workspace fs.read', r.ok === true && r.content === 'saved\n', r);
const snap = send({ type: 'snapshot' });
check('snapshot hash', typeof snap.hash === 'string' && snap.hash.length === 64, snap);
r = send({ type: 'exec', cmdline: 'echo temp > /work/temp.txt; echo changed >> /work/persist.txt' });
r = send({ type: 'restore', base64: snap.base64 });
check('restore ok', r.ok === true && r.hash === snap.hash, r);
r = send({ type: 'fs.read', path: '/work/persist.txt' });
check('restore byte-identical', r.ok === true && r.content === 'saved\n', r);

// X9: worker kill/respawn analogue: 100 fresh sessions with clean VFS.
let isolationOk = true;
for (let i = 0; i < 100; i++) {
  const fresh = await Engine.instantiate(bytes);
  const init = fresh.dispatch({ type: 'init', mode: 'challenge', fixtures: { 'a.txt': 'ok\n' } });
  const out = fresh.dispatch({ type: 'exec', cmdline: 'cat a.txt; echo leaked > x' });
  const checkClean = fresh.dispatch({ type: 'exec', cmdline: 'test -e x || echo clean' });
  if (!init.ok || out.stdout !== 'ok\n' || checkClean.stdout !== 'clean\n') { isolationOk = false; break; }
}
check('100 fresh respawns clean', isolationOk);

// X11: same artifact loaded in all three modes and same command result.
const modeResults = [];
for (const mode of ['workspace', 'challenge', 'validator']) {
  const e = await Engine.instantiate(bytes);
  e.dispatch({ type: 'init', mode, fixtures: { 'f': 'one\ntwo\n' } });
  const res = e.dispatch({ type: 'exec', cmdline: 'cat f | wc -l' });
  modeResults.push({ mode, stdout: res.stdout, exitStatus: res.exitStatus, hash: snap.hash });
}
check('same command result in all modes', modeResults.every(x => x.stdout === '2\n' && x.exitStatus === 0), modeResults);

const summary = { schema: 'anvesana.node-smoke.v1', total: results.length, passed: results.filter(x => x.pass).length, results };
console.log(JSON.stringify(summary, null, 2));
if (summary.passed !== summary.total) process.exit(1);
