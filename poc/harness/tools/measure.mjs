#!/usr/bin/env node
// Baseline size/start measurements for TA (wasm32-unknown-unknown) and TB (wasm32-wasip1).
// Usage: node measure.mjs <out.json>
import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';
import { fileURLToPath } from 'node:url';
import { createRequire } from 'node:module';
const __dirname = path.dirname(fileURLToPath(import.meta.url));
const require = createRequire(import.meta.url);
const { Engine } = require('../engine.js');
const root = path.resolve(__dirname, '..');
const repo = path.resolve(root, '../..');
const taPath = path.join(root, 'engine.wasm');
const tbPath = path.join(repo, 'poc/engine/target/wasm32-wasip1/release/anvesana_wasm.wasm');

function percentile(xs, p) {
  const s = [...xs].sort((a, b) => a - b);
  return s[Math.min(s.length - 1, Math.floor(p * s.length))];
}
function sizes(file) {
  const b = fs.readFileSync(file);
  const gzip = zlib.gzipSync(b, { level: 9 }).length;
  const brotli = zlib.brotliCompressSync(b, { params: { [zlib.constants.BROTLI_PARAM_QUALITY]: 11 } }).length;
  return { uncompressed: b.length, gzip, brotli };
}
async function taRun(bytes, cold) {
  const t0 = performance.now();
  const e = await Engine.instantiate(bytes);
  e.dispatch({ type: 'init', mode: 'workspace', fixtures: { 'f.txt': 'one\ntwo\n' } });
  const r = e.dispatch({ type: 'exec', cmdline: 'cat f.txt | wc -l' });
  const ms = performance.now() - t0;
  if (r.stdout !== '2\n') throw new Error('unexpected TA result');
  return ms;
}
async function tbRun(bytes) {
  const { WASI } = require('node:wasi');
  const wasi = new WASI({ version: 'preview1', args: ['anvesana'], env: {}, returnOnExit: true });
  const t0 = performance.now();
  const mod = await WebAssembly.compile(bytes);
  const inst = await WebAssembly.instantiate(mod, { wasi_snapshot_preview1: wasi.wasiImport });
  wasi.initialize(inst);
  const ex = inst.exports;
  const dispatch = (msg) => {
    const buf = Buffer.from(JSON.stringify(msg), 'utf8');
    const ptr = ex.anv_alloc(buf.length);
    new Uint8Array(ex.memory.buffer, ptr, buf.length).set(buf);
    ex.anv_dispatch(ptr, buf.length);
    ex.anv_free(ptr, buf.length);
    return JSON.parse(Buffer.from(new Uint8Array(ex.memory.buffer, ex.anv_output_ptr(), ex.anv_output_len())).toString('utf8'));
  };
  dispatch({ type: 'init', mode: 'workspace', fixtures: { 'f.txt': 'one\ntwo\n' } });
  const r = dispatch({ type: 'exec', cmdline: 'cat f.txt | wc -l' });
  const ms = performance.now() - t0;
  if (r.stdout !== '2\n') throw new Error('unexpected TB result');
  return ms;
}
async function warmRuns(fn, n) {
  const out = [];
  for (let i = 0; i < n; i++) out.push(await fn());
  return out;
}
const N = 30;
const taBytes = fs.readFileSync(taPath);
const tbBytes = fs.readFileSync(tbPath);
// Cold-ish = first run after reading the file in a fresh process state, repeated in children is handled by caller.
const taWarm = await warmRuns(() => taRun(taBytes), N);
const tbWarm = await warmRuns(() => tbRun(tbBytes), N);
const summary = (xs) => ({ n: xs.length, median_ms: percentile(xs, 0.5), p95_ms: percentile(xs, 0.95), min_ms: Math.min(...xs), max_ms: Math.max(...xs), samples_ms: xs });
const out = {
  schema: 'anvesana.baseline-measurements.v1',
  measured_at: new Date().toISOString(),
  runtime: { node: process.version, platform: process.platform, arch: process.arch },
  note: 'Node/WASI measurements on the PoC host. TA is the browser target; TB is the wasip1 reactor run under Node WASI. Cold start distributions are measured in separate child processes by scripts/measure.sh; warm runs are in-process.',
  artifacts: {
    TA: { path: 'poc/harness/engine.wasm', ...sizes(taPath) },
    TB: { path: 'poc/engine/target/wasm32-wasip1/release/anvesana_wasm.wasm', ...sizes(tbPath) }
  },
  TA_warm: summary(taWarm),
  TB_warm: summary(tbWarm)
};
const outPath = process.argv[2];
const s = JSON.stringify(out, null, 2);
if (outPath) fs.writeFileSync(outPath, s);
console.log(s);
