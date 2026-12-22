#!/usr/bin/env node
// Node tests for persistence boundaries, import validation, and progress rules (T20).
import { createRequire } from 'node:module';
import fs from 'node:fs';
const require = createRequire(import.meta.url);
const P = require('../persistence.js');
const results = [];
function check(name, cond, detail) { results.push({ name, pass: !!cond, detail: cond ? undefined : detail }); }
function memStorage() {
  const m = new Map();
  return {
    getItem: k => m.has(k) ? m.get(k) : null,
    setItem: (k, v) => m.set(k, String(v)),
    removeItem: k => m.delete(k),
    _map: m
  };
}
check('schema names', P.PROGRESS_SCHEMA === 'anvesana.progress.v1' && P.WORKSPACE_SCHEMA === 'anvesana.workspace.v1');
for (const [p, ok] of [
  ['notes.txt', true], ['dir/sub/file-1.txt', true], ['', false], ['/abs', false], ['../x', false],
  ['a/../b', false], ['a/./b', false], ['a//b', false], ['a\\b', false], ['a\0b', false], ['x'.repeat(1025), false]
]) check('path safety ' + JSON.stringify(p).slice(0, 30), P.isSafePath(p) === ok, p);
check('progress rejects non-object', !P.validateProgress(null).ok && !P.validateProgress([]).ok);
check('progress rejects schema', !P.validateProgress({ schema: 'v0', challenges: {} }).ok);
check('progress rejects missing map', !P.validateProgress({ schema: P.PROGRESS_SCHEMA }).ok);
check('progress rejects bad passed flag', !P.validateProgress({ schema: P.PROGRESS_SCHEMA, challenges: { c: { passed: 'yes' } } }).ok);
check('progress accepts baseline', P.validateProgress({ schema: P.PROGRESS_SCHEMA, challenges: { c: { passed: true } } }).ok);
check('workspace rejects traversal', !P.validateWorkspace({ schema: P.WORKSPACE_SCHEMA, files: { '../evil': 'x' } }).ok);
check('workspace rejects non-text', !P.validateWorkspace({ schema: P.WORKSPACE_SCHEMA, files: { 'a.txt': 3 } }).ok);
const tooMany = {}; for (let i = 0; i < P.MAX_FILES + 1; i++) tooMany['f' + i] = '';
check('workspace rejects too many files', !P.validateWorkspace({ schema: P.WORKSPACE_SCHEMA, files: tooMany }).ok);
const over = 'a'.repeat(P.MAX_IMPORT_BYTES + 1);
check('workspace rejects oversized content', !P.validateWorkspace({ schema: P.WORKSPACE_SCHEMA, files: { 'big.txt': over } }).ok);
check('parse rejects malformed', !P.parseImportJSON('{bad', 'workspace').ok);
check('parse rejects oversized raw', !P.parseImportJSON('x'.repeat(P.MAX_IMPORT_BYTES + 1), 'progress').ok);
check('parse rejects wrong kind schema', !P.parseImportJSON(JSON.stringify({ schema: P.PROGRESS_SCHEMA, challenges: {} }), 'workspace').ok);
const okPreview = P.parseImportJSON(JSON.stringify({ schema: P.WORKSPACE_SCHEMA, files: { 'notes.txt': 'hello' } }), 'workspace');
check('parse safe preview', okPreview.ok && okPreview.preview.kind === 'workspace' && okPreview.preview.files === 1 && okPreview.preview.data.files['notes.txt'] === 'hello', okPreview);
const s = memStorage();
check('load missing progress default', Object.keys(P.loadProgress(s).challenges).length === 0);
s.setItem('anvesana.progress.v1', '{corrupt');
check('load corrupt progress resets', Object.keys(P.loadProgress(s).challenges).length === 0);
check('progress write rejected unless pass', P.recordValidatedPass(s, 'c1', { status: 'partial' }) === false);
check('progress write accepted on pass', P.recordValidatedPass(s, 'c1', { status: 'pass' }) === true && P.loadProgress(s).challenges.c1.passed === true);
check('export progress roundtrip', JSON.parse(P.exportProgress(s)).challenges.c1.passed === true);
const quotaStorage = { getItem: () => null, setItem: () => { throw new Error('QuotaExceededError'); } };
check('progress quota failure returns false', P.recordValidatedPass(quotaStorage, 'c2', { status: 'pass' }) === false);
const summary = { schema: 'anvesana.persistence-node.v1', total: results.length, passed: results.filter(x => x.pass).length, results };
console.log(JSON.stringify(summary, null, 2));
if (process.argv[2]) fs.writeFileSync(process.argv[2], JSON.stringify(summary, null, 2));
if (summary.passed !== summary.total) process.exit(1);
