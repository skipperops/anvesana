#!/usr/bin/env node
// Deterministic artifact manifest: sorted paths, one SHA-256 per file, no
// timestamps or machine-specific data. Modes must load the identical manifest.
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
const outFile = process.argv[2];
const files = process.argv.slice(3);
if (!outFile || files.length === 0) {
  console.error('usage: manifest.mjs <out.json> <file>...'); process.exit(2);
}
const entries = files.map(f => {
  const data = fs.readFileSync(f);
  return {
    path: path.basename(f),
    bytes: data.length,
    sha256: crypto.createHash('sha256').update(data).digest('hex')
  };
}).sort((a, b) => a.path < b.path ? -1 : a.path > b.path ? 1 : 0);
const manifest = { schema: 'anvesana.artifact-manifest.v1', files: entries };
const canonical = JSON.stringify(manifest);
manifest.manifestSha256 = crypto.createHash('sha256').update(canonical).digest('hex');
const json = JSON.stringify(manifest, null, 2) + '\n';
if (outFile === '-') process.stdout.write(json); else fs.writeFileSync(outFile, json);
