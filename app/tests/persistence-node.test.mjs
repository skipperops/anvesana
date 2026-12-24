#!/usr/bin/env node
// Node tests for the app's progress/workspace persistence boundaries.
import { loadTsModule } from './ts-module.mjs';

const P = await loadTsModule('src/lib/persistence.ts');

const results = [];
function check(name, cond, detail) {
  results.push({ name, pass: !!cond, detail: cond ? undefined : detail });
  if (!cond) console.error('FAIL', name, detail || '');
}
function memStorage() {
  const map = new Map();
  return {
    getItem: (k) => (map.has(k) ? map.get(k) : null),
    setItem: (k, v) => map.set(k, String(v)),
    removeItem: (k) => map.delete(k),
    map,
  };
}

check(
  'schema names',
  P.PROGRESS_SCHEMA === 'anvesana.progress.v1' && P.WORKSPACE_SCHEMA === 'anvesana.workspace.v1',
);
for (const [p, ok] of [
  ['notes.txt', true],
  ['dir/sub/file-1.txt', true],
  ['count-errors', true],
  ['', false],
  ['/abs', false],
  ['../x', false],
  ['a/../b', false],
  ['a/./b', false],
  ['a//b', false],
  ['a\\b', false],
  ['a\0b', false],
  ['x'.repeat(1025), false],
]) {
  check('path safety ' + JSON.stringify(p).slice(0, 30), P.isSafePath(p) === ok, p);
}
check('progress rejects non-object', !P.validateProgress(null).ok && !P.validateProgress([]).ok);
check('progress rejects schema', !P.validateProgress({ schema: 'v0', challenges: {} }).ok);
check('progress rejects missing map', !P.validateProgress({ schema: P.PROGRESS_SCHEMA }).ok);
check(
  'progress rejects bad passed flag',
  !P.validateProgress({ schema: P.PROGRESS_SCHEMA, challenges: { c: { passed: 'yes' } } }).ok,
);
check(
  'progress accepts baseline',
  P.validateProgress({ schema: P.PROGRESS_SCHEMA, challenges: { c: { passed: true } } }).ok,
);
check(
  'workspace rejects traversal',
  !P.validateWorkspace({ schema: P.WORKSPACE_SCHEMA, files: { '../evil': 'x' } }).ok,
);
check(
  'workspace rejects non-text',
  !P.validateWorkspace({ schema: P.WORKSPACE_SCHEMA, files: { 'a.txt': 3 } }).ok,
);
const tooMany = {};
for (let i = 0; i < P.MAX_FILES + 1; i++) tooMany['f' + i] = '';
check('workspace rejects too many files', !P.validateWorkspace({ schema: P.WORKSPACE_SCHEMA, files: tooMany }).ok);
const over = 'a'.repeat(P.MAX_IMPORT_BYTES + 1);
check(
  'workspace rejects oversized content',
  !P.validateWorkspace({ schema: P.WORKSPACE_SCHEMA, files: { 'big.txt': over } }).ok,
);
check('parse rejects malformed', !P.parseImportJSON('{bad', 'workspace').ok);
check(
  'parse rejects oversized raw',
  !P.parseImportJSON('x'.repeat(P.MAX_IMPORT_BYTES + 1), 'progress').ok,
);
check(
  'parse rejects wrong kind schema',
  !P.parseImportJSON(JSON.stringify({ schema: P.PROGRESS_SCHEMA, challenges: {} }), 'workspace').ok,
);
const okPreview = P.parseImportJSON(
  JSON.stringify({ schema: P.WORKSPACE_SCHEMA, files: { 'notes.txt': 'hello' } }),
  'workspace',
);
check(
  'parse safe preview',
  okPreview.ok &&
    okPreview.preview.kind === 'workspace' &&
    okPreview.preview.files === 1 &&
    okPreview.preview.data.files['notes.txt'] === 'hello',
  okPreview,
);
const storage = memStorage();
check('load missing progress default', Object.keys(P.loadProgress(storage).challenges).length === 0);
storage.setItem(P.PROGRESS_SCHEMA, '{corrupt');
check('load corrupt progress resets', Object.keys(P.loadProgress(storage).challenges).length === 0);
check('progress write rejected unless pass', P.recordValidatedPass(storage, 'c1', { status: 'partial' }) === false);
check(
  'progress write accepted on pass',
  P.recordValidatedPass(storage, 'c1', { status: 'pass' }) === true &&
    P.loadProgress(storage).challenges.c1.passed === true,
);
check('progress rejects unsafe challenge id', P.recordValidatedPass(storage, '../c2', { status: 'pass' }) === false);
check('export progress roundtrip', JSON.parse(P.exportProgress(storage)).challenges.c1.passed === true);
const quotaStorage = {
  getItem: () => null,
  setItem: () => {
    throw new Error('QuotaExceededError');
  },
};
check('progress quota failure returns false', P.recordValidatedPass(quotaStorage, 'c2', { status: 'pass' }) === false);

check(
  'progress accepts lesson records',
  P.validateProgress({
    schema: P.PROGRESS_SCHEMA,
    challenges: {},
    lessons: { 'reading-logs-with-grep': { completed: true } },
  }).ok,
);
check(
  'progress rejects bad lesson flag',
  !P.validateProgress({
    schema: P.PROGRESS_SCHEMA,
    challenges: {},
    lessons: { 'reading-logs-with-grep': { completed: 'yes' } },
  }).ok,
);
check(
  'progress rejects unsafe lesson id',
  !P.validateProgress({
    schema: P.PROGRESS_SCHEMA,
    challenges: {},
    lessons: { '../lesson': { completed: true } },
  }).ok,
);
check(
  'lesson completion writes progress',
  P.recordLessonCompleted(storage, 'reading-logs-with-grep') === true &&
    P.loadProgress(storage).lessons?.['reading-logs-with-grep']?.completed === true &&
    P.loadProgress(storage).challenges.c1.passed === true,
);
check(
  'lesson completion can be undone',
  P.recordLessonCompleted(storage, 'reading-logs-with-grep', false) === true &&
    P.loadProgress(storage).lessons?.['reading-logs-with-grep'] === undefined,
);
check('lesson completion rejects unsafe id', P.recordLessonCompleted(storage, '../x') === false);
P.recordLessonCompleted(storage, 'awk-records-and-totals');
check(
  'export includes lesson progress',
  JSON.parse(P.exportProgress(storage)).lessons?.['awk-records-and-totals']?.completed === true,
);
check('lesson completion quota failure returns false', P.recordLessonCompleted(quotaStorage, 'x') === false);


const hstorage = memStorage();
check('empty command history loads as []', P.loadCommandHistory(hstorage).length === 0);
check(
  'command history saves and loads bounded entries',
  P.saveCommandHistory(hstorage, ['echo one', 'echo two']) &&
    JSON.stringify(P.loadCommandHistory(hstorage)) === JSON.stringify(['echo one', 'echo two']),
  P.loadCommandHistory(hstorage),
);
const manyHistory = Array.from({ length: P.MAX_HISTORY + 5 }, (_, index) => `cmd-${index}`);
P.saveCommandHistory(hstorage, manyHistory);
check(
  'command history is capped to MAX_HISTORY newest entries',
  P.loadCommandHistory(hstorage).length === P.MAX_HISTORY &&
    P.loadCommandHistory(hstorage)[0] === 'cmd-5',
  P.loadCommandHistory(hstorage).length,
);
hstorage.setItem(P.COMMAND_HISTORY_KEY, '{bad');
check('corrupt command history falls back to []', P.loadCommandHistory(hstorage).length === 0);
check('command history quota failure returns false', P.saveCommandHistory(quotaStorage, ['x']) === false);

const summary = {
  schema: 'anvesana.app-persistence-node.v1',
  total: results.length,
  passed: results.filter((r) => r.pass).length,
  results,
};
console.log(JSON.stringify(summary, null, 2));
if (summary.passed !== summary.total) process.exit(1);
