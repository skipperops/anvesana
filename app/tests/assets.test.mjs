#!/usr/bin/env node
// Verify the app's synced public engine artifact matches the locked PoC
// artifact and the committed reproducible manifest. The supervisor worker is
// app-owned so hardening it does not mutate frozen Phase 2 evidence.
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const appRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const repoRoot = path.resolve(appRoot, '..');
const lock = JSON.parse(fs.readFileSync(path.join(appRoot, 'engine.lock.json'), 'utf8'));
const harness = path.resolve(appRoot, lock.harness);
const checks = [];
function check(name, cond, detail) {
  checks.push({ name, pass: !!cond, detail: cond ? undefined : detail });
  if (!cond) console.error('FAIL', name, detail || '');
}
function sha256(file) {
  return crypto.createHash('sha256').update(fs.readFileSync(file)).digest('hex');
}

for (const [file, expected] of Object.entries(lock.files)) {
  const source = path.join(harness, file);
  const target = path.join(appRoot, 'public', 'engine', file);
  const sourceOk = fs.existsSync(source) && sha256(source) === expected.sha256;
  check(`locked PoC asset matches lock: ${file}`, sourceOk, {
    expected: expected.sha256,
    source: fs.existsSync(source) ? sha256(source) : 'missing',
  });
  check(
    `engine asset synced: ${file}`,
    fs.existsSync(target) && sha256(source) === sha256(target),
    {
      source: sha256(source),
      target: fs.existsSync(target) ? sha256(target) : 'missing',
    },
  );
}

const appWorker = path.join(appRoot, lock.worker);
const publicWorker = path.join(appRoot, 'public', 'engine', 'worker.js');
const frozenWorker = path.join(harness, 'worker.js');
check('app-owned worker source exists', fs.existsSync(appWorker), lock.worker);
check(
  'synced worker matches app-owned source',
  fs.existsSync(publicWorker) && fs.existsSync(appWorker) && sha256(publicWorker) === sha256(appWorker),
  { app: fs.existsSync(appWorker) ? sha256(appWorker) : 'missing' },
);
check(
  'app-owned worker is distinct from frozen PoC worker',
  fs.existsSync(appWorker) && fs.existsSync(frozenWorker) && sha256(appWorker) !== sha256(frozenWorker),
);

for (const file of lock.xterm.files) {
  const source = path.join(appRoot, lock.xterm.source, file);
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
