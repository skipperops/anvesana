#!/usr/bin/env node
// Mode identity check: one manifest hash across workspace/challenge/validator.
// Usage: node tests/mode-identity.mjs <artifact-manifest.json> <out.json>
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { fileURLToPath } from 'node:url';
import { createRequire } from 'node:module';
const __dirname = path.dirname(fileURLToPath(import.meta.url));
const require = createRequire(import.meta.url);
const { Engine } = require('../engine.js');
const root = path.resolve(__dirname, '..');
const manifestPath = process.argv[2];
const outPath = process.argv[3];
if (!manifestPath) {
  console.error('usage: mode-identity.mjs <artifact-manifest.json> [out.json]');
  process.exit(2);
}
const bytes = fs.readFileSync(path.join(root, 'engine.wasm'));
const manifest = JSON.parse(fs.readFileSync(manifestPath, 'utf8'));
(async () => {
  const runs = [];
  for (const mode of ['workspace', 'challenge', 'validator']) {
    const e = await Engine.instantiate(bytes);
    const hashBefore = crypto.createHash('sha256').update(bytes).digest('hex');
    e.dispatch({ type: 'init', mode, fixtures: { 'f.txt': 'one\ntwo\n' } });
    const r = e.dispatch({ type: 'exec', cmdline: 'cat f.txt | wc -l' });
    const p = e.dispatch({ type: 'parse', script: 'echo hello | cat' });
    const hashAfter = crypto.createHash('sha256').update(bytes).digest('hex');
    runs.push({
      mode,
      manifestSha256: manifest.manifestSha256,
      stdout: r.stdout,
      exitStatus: r.exitStatus,
      parseOk: p.ok === true && p.executed === false,
      artifactUnchanged: hashBefore === hashAfter
    });
  }
  const out = {
    schema: 'anvesana.mode-identity.v1',
    manifestSha256: manifest.manifestSha256,
    sameManifestInAllModes: runs.every(r => r.manifestSha256 === manifest.manifestSha256),
    runs
  };
  const text = JSON.stringify(out, null, 2);
  if (outPath) fs.writeFileSync(outPath, text); else console.log(text);
  if (!out.sameManifestInAllModes || runs.some(r => r.stdout !== '2\n' || r.exitStatus !== 0 || !r.parseOk || !r.artifactUnchanged)) process.exit(1);
})();
