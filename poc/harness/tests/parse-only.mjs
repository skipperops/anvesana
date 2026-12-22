#!/usr/bin/env node
// S7/B12: parse-only syntax tree for 10 scripts with no execution or side effects.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { createRequire } from 'node:module';
const __dirname = path.dirname(fileURLToPath(import.meta.url));
const require = createRequire(import.meta.url);
const { Engine } = require('../engine.js');
const root = path.resolve(__dirname, '..');
const bytes = fs.readFileSync(path.join(root, 'engine.wasm'));
const scripts = [
  'echo hi',
  'echo a > out.txt',
  'cat in.txt | grep x | wc -l',
  'f() { echo "$1"; }; f ok',
  'for x in a b c; do echo $x; done',
  'while read l; do echo "$l"; done < in.txt',
  'if test -f in.txt; then echo yes; else echo no; fi',
  'case "$x" in a) echo A;; *) echo other;; esac',
  'echo $(printf "x\\n" | tr x y)',
  "cat <<'EOF'\nline\nEOF"
];
(async () => {
  const e = await Engine.instantiate(bytes);
  e.dispatch({ type: 'init', mode: 'workspace', fixtures: { 'in.txt': 'one\ntwo\n' } });
  const before = e.dispatch({ type: 'snapshot' });
  const results = [];
  for (const script of scripts) {
    const r = e.dispatch({ type: 'parse', script });
    results.push({ script, ok: r.ok === true, executed: r.executed === false, hasTree: typeof r.ast === 'string' && r.ast.length > 5, statements: r.statementCount });
  }
  const after = e.dispatch({ type: 'snapshot' });
  const list = e.dispatch({ type: 'fs.list', path: '/work' });
  const names = (list.entries || []).map(x => x.name).sort();
  const summary = {
    schema: 'anvesana.parse-only.v1',
    total: scripts.length,
    passed: results.filter(r => r.ok && r.executed && r.hasTree).length,
    vfsHashUnchanged: before.hash === after.hash,
    workspaceNames: names,
    results
  };
  const outPath = process.argv[2];
  if (outPath) fs.writeFileSync(outPath, JSON.stringify(summary, null, 2));
  console.log(JSON.stringify({ passed: summary.passed, total: summary.total, vfsHashUnchanged: summary.vfsHashUnchanged, workspaceNames: names }));
  if (summary.passed !== summary.total || !summary.vfsHashUnchanged || names.join(',') !== 'in.txt') process.exit(1);
})();
