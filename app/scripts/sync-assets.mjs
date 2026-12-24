#!/usr/bin/env node
// Copy the locked engine artifact and vendored xterm assets into the app's
// public directory. `engine.lock.json` pins the validated PoC build; the
// worker supervisor is app-owned so app hardening does not mutate the frozen
// Phase 2 evidence artifact. Set ANVESANA_ENGINE_SOURCE / ANVESANA_XTERM_SOURCE
// to use prebuilt asset directories in CI or standalone builds.
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const appRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const lock = JSON.parse(fs.readFileSync(path.join(appRoot, 'engine.lock.json'), 'utf8'));
const harness = process.env.ANVESANA_ENGINE_SOURCE
  ? path.resolve(process.env.ANVESANA_ENGINE_SOURCE)
  : path.resolve(appRoot, lock.harness);
const xtermSource = process.env.ANVESANA_XTERM_SOURCE
  ? path.resolve(process.env.ANVESANA_XTERM_SOURCE)
  : path.resolve(appRoot, lock.xterm.source);

function sha256(file) {
  return crypto.createHash('sha256').update(fs.readFileSync(file)).digest('hex');
}

const engineFiles = [];
for (const [file, expected] of Object.entries(lock.files)) {
  const source = path.join(harness, file);
  if (!fs.existsSync(source)) throw new Error(`missing locked engine asset: ${source}`);
  const bytes = fs.statSync(source).size;
  const digest = sha256(source);
  if (bytes !== expected.bytes || digest !== expected.sha256) {
    throw new Error(
      `engine asset ${file} does not match engine.lock.json (expected ${expected.sha256}/${expected.bytes}, got ${digest}/${bytes})`,
    );
  }
  engineFiles.push({ source, file });
}

const workerSource = path.join(appRoot, lock.worker);
if (!fs.existsSync(workerSource)) throw new Error(`missing app worker source: ${workerSource}`);
engineFiles.push({ source: workerSource, file: 'worker.js' });

const xtermFiles = lock.xterm.files.map((file) => ({
  source: path.join(xtermSource, file),
  file,
}));

const groups = [
  { to: path.join(appRoot, 'public', 'engine'), entries: engineFiles },
  { to: path.join(appRoot, 'public', 'vendor', 'xterm'), entries: xtermFiles },
];

for (const group of groups) {
  fs.mkdirSync(group.to, { recursive: true });
  for (const { source, file } of group.entries) {
    if (!fs.existsSync(source)) {
      throw new Error(`missing source asset: ${source}`);
    }
    const target = path.join(group.to, file);
    fs.copyFileSync(source, target);
    if (process.env.ANVESANA_SYNC_VERBOSE) {
      const hash = sha256(target);
      console.log(`copied ${file} (${fs.statSync(target).size} bytes, sha256 ${hash.slice(0, 12)}…)`);
    }
  }
}

if (!fs.existsSync(path.resolve(appRoot, 'public', 'engine', 'engine.js'))) {
  throw new Error('engine sync incomplete');
}
