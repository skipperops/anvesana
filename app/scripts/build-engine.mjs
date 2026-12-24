#!/usr/bin/env node
// Optional engine-build verification step for the app pipeline. Rebuilds the
// TA artifact from the Rust workspace and verifies it reproduces the locked
// engine.wasm hash without modifying the frozen PoC artifact.
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const appRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const repoRoot = path.resolve(appRoot, '..');
const workspace = process.env.ANVESANA_ENGINE_WORKSPACE
  ? path.resolve(process.env.ANVESANA_ENGINE_WORKSPACE)
  : path.join(repoRoot, 'poc', 'engine');
const lock = JSON.parse(fs.readFileSync(path.join(appRoot, 'engine.lock.json'), 'utf8'));
const expected = lock.files['engine.wasm'];
const cargo = process.env.CARGO || path.join(process.env.HOME || '', '.cargo', 'bin', 'cargo');
const cargoBin = fs.existsSync(cargo) ? cargo : 'cargo';

const result = spawnSync(
  cargoBin,
  ['build', '--release', '--locked', '--target', 'wasm32-unknown-unknown', '-p', 'anvesana-wasm'],
  { cwd: workspace, stdio: 'inherit', env: process.env },
);
if (result.status !== 0) {
  console.error('cargo build failed; engine build verification aborted');
  process.exit(result.status || 1);
}

const built = path.join(workspace, 'target', 'wasm32-unknown-unknown', 'release', 'anvesana_wasm.wasm');
if (!fs.existsSync(built)) {
  console.error(`missing built artifact: ${built}`);
  process.exit(1);
}
const data = fs.readFileSync(built);
const digest = crypto.createHash('sha256').update(data).digest('hex');
if (data.length !== expected.bytes || digest !== expected.sha256) {
  console.error(
    `engine build mismatch: expected ${expected.sha256}/${expected.bytes}, got ${digest}/${data.length}`,
  );
  process.exit(1);
}
console.log(`engine build matches engine.lock.json: ${digest}`);
