#!/usr/bin/env node
// Copy the validated engine artifact and vendored xterm assets into the app's
// public directory. The PoC remains the single source of truth until the
// engine crate is promoted into the application workspace.
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const appRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const repoRoot = path.resolve(appRoot, '..');
const harness = path.join(repoRoot, 'poc', 'harness');

const groups = [
  {
    from: harness,
    to: path.join(appRoot, 'public', 'engine'),
    files: ['engine.wasm', 'engine.js', 'worker.js'],
  },
  {
    from: path.join(harness, 'vendor', 'xterm'),
    to: path.join(appRoot, 'public', 'vendor', 'xterm'),
    files: ['xterm.js', 'xterm.css', 'LICENSE'],
  },
];

for (const group of groups) {
  fs.mkdirSync(group.to, { recursive: true });
  for (const file of group.files) {
    const source = path.join(group.from, file);
    if (!fs.existsSync(source)) {
      throw new Error(`missing source asset: ${source}`);
    }
    const target = path.join(group.to, file);
    fs.copyFileSync(source, target);
    if (process.env.ANVESANA_SYNC_VERBOSE) {
      const hash = crypto.createHash('sha256').update(fs.readFileSync(target)).digest('hex');
      console.log(`copied ${file} (${fs.statSync(target).size} bytes, sha256 ${hash.slice(0, 12)}…)`);
    }
  }
}
