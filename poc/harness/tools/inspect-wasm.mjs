#!/usr/bin/env node
// Inspect a WebAssembly module's import/export sections without external tools.
import fs from 'node:fs';
const path = process.argv[2];
if (!path) { console.error('usage: inspect-wasm.mjs <file.wasm>'); process.exit(2); }
const bytes = fs.readFileSync(path);
function uleb(buf, state) {
  let result = 0, shift = 0, b;
  do { b = buf[state.i++]; result |= (b & 0x7f) << shift; shift += 7; } while (b & 0x80);
  return result >>> 0;
}
function str(buf, state) {
  const n = uleb(buf, state);
  const s = buf.subarray(state.i, state.i + n).toString('utf8');
  state.i += n;
  return s;
}
const magic = bytes.subarray(0, 4).toString('hex');
const version = bytes.readUInt32LE(4);
if (magic !== '0061736d') throw new Error('not a wasm module');
const state = { i: 8 };
const imports = [];
const exports = [];
const sections = [];
const importKinds = ['func','table','memory','global'];
const exportKinds = ['func','table','memory','global'];
while (state.i < bytes.length) {
  const id = bytes[state.i++];
  const size = uleb(bytes, state);
  const end = state.i + size;
  sections.push({ id, size });
  if (id === 2) {
    const count = uleb(bytes, state);
    for (let n = 0; n < count; n++) {
      const module = str(bytes, state);
      const name = str(bytes, state);
      const kind = bytes[state.i++];
      if (kind === 0) uleb(bytes, state);
      else if (kind === 1) { state.i++; const f = bytes[state.i++]; uleb(bytes, state); if (f & 1) uleb(bytes, state); }
      else if (kind === 2) { const flags = bytes[state.i++]; uleb(bytes, state); if (flags & 1) uleb(bytes, state); }
      else if (kind === 3) { state.i++; bytes[state.i++]; }
      imports.push({ module, name, kind: importKinds[kind] || String(kind) });
    }
  } else if (id === 7) {
    const count = uleb(bytes, state);
    for (let n = 0; n < count; n++) {
      const name = str(bytes, state);
      const kind = bytes[state.i++];
      const idx = uleb(bytes, state);
      exports.push({ name, kind: exportKinds[kind] || String(kind), index: idx });
    }
  }
  state.i = end;
}
const forbidden = imports.filter(i => !(i.module === 'env' && i.name === '__indirect_function_table'));
const report = {
  schema: 'anvesana.wasm-inspect.v1',
  path,
  bytes: bytes.length,
  version,
  imports,
  exports,
  forbiddenImports: forbidden,
  isolationPass: forbidden.length === 0
};
console.log(JSON.stringify(report, null, 2));
if (forbidden.length) process.exit(1);
