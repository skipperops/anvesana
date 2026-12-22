#!/usr/bin/env node
// One cold instantiate/init/exec sample per child process.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { createRequire } from 'node:module';
const __dirname = path.dirname(fileURLToPath(import.meta.url));
const require = createRequire(import.meta.url);
const { Engine } = require('../engine.js');
const root = path.resolve(__dirname, '..');
const repo = path.resolve(root, '../..');
const which = process.argv[2];
const t0 = performance.now();
let wasmMem = 0;
if (which === 'ta') {
  const bytes = fs.readFileSync(path.join(root, 'engine.wasm'));
  const e = await Engine.instantiate(bytes);
  e.dispatch({ type: 'init', mode: 'workspace', fixtures: { 'f.txt': 'one\ntwo\n' } });
  const r = e.dispatch({ type: 'exec', cmdline: 'cat f.txt | wc -l' });
  if (r.stdout !== '2\n') process.exit(2);
  wasmMem = e.exports.memory.buffer.byteLength;
} else {
  const { WASI } = require('node:wasi');
  const wasi = new WASI({ version: 'preview1', args: ['anvesana'], env: {}, returnOnExit: true });
  const bytes = fs.readFileSync(path.join(repo, 'poc/engine/target/wasm32-wasip1/release/anvesana_wasm.wasm'));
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
  if (r.stdout !== '2\n') process.exit(2);
  wasmMem = ex.memory.buffer.byteLength;
}
console.log(JSON.stringify({ target: which, cold_ms: performance.now() - t0, rss_kb: Math.round(process.memoryUsage().rss / 1024), wasm_memory_bytes: wasmMem }));
