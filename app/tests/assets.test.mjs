#!/usr/bin/env node
// Verify the app's synced public engine artifact matches the validated PoC
// artifact and the committed reproducible manifest.
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const appRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const repoRoot = path.resolve(appRoot, '..');
const checks = [];
function check(name, cond, detail) {
  checks.push({ name, pass: !!cond, detail: cond ? undefined : detail });
  if (!cond) console.error('FAIL', name, detail || '');
}
function sha256(file) {
  return crypto.createHash('sha256').update(fs.readFileSync(file)).digest('hex');
}

for (const file of ['engine.wasm', 'engine.js', 'worker.js']) {
  const source = path.join(repoRoot, 'poc', 'harness', file);
  const target = path.join(appRoot, 'public', 'engine', file);
  check(`engine asset synced: ${file}`, fs.existsSync(target) && sha256(source) === sha256(target), {
    source: sha256(source),
    target: fs.existsSync(target) ? sha256(target) : 'missing',
  });
}
for (const file of ['xterm.js', 'xterm.css', 'LICENSE']) {
  const source = path.join(repoRoot, 'poc', 'harness', 'vendor', 'xterm', file);
  const target = path.join(appRoot, 'public', 'vendor', 'xterm', file);
  check(`xterm asset synced: ${file}`, fs.existsSync(target) && sha256(source) === sha256(target));
}

const manifestPath = path.join(repoRoot, 'docs', 'evidence', 'raw', 'artifact-manifest-ta.json');
const manifest = JSON.parse(fs.readFileSync(manifestPath, 'utf8'));
const engineEntry = manifest.files.find((entry) => entry.path === 'engine.wasm');
const appEngine = path.join(appRoot, 'public', 'engine', 'engine.wasm');
check(
  'app engine.wasm matches committed manifest',
  engineEntry && engineEntry.sha256 === sha256(appEngine) && engineEntry.bytes === fs.statSync(appEngine).size,
  { expected: engineEntry, actual: fs.existsSync(appEngine) ? sha256(appEngine) : 'missing' },
);

const summary = {
  schema: 'anvesana.app-assets.v1',
  total: checks.length,
  passed: checks.filter((c) => c.pass).length,
  checks,
};
console.log(JSON.stringify(summary, null, 2));
if (summary.passed !== summary.total) process.exit(1);
