#!/usr/bin/env node
// Incremental workspace sync tests: metadata-only listings for unchanged
// files, single changeset writes, and cache rollback when persistence fails.
import { loadTsModule } from './ts-module.mjs';

const results = [];
function check(name, cond, detail) {
  results.push({ name, pass: !!cond, detail: cond ? undefined : detail });
  if (!cond) console.error('FAIL', name, detail === undefined ? '' : JSON.stringify(detail));
}

const { WorkspaceSync, listEngineWorkspace, readEngineWorkspace } = await loadTsModule('src/lib/workspace.ts');
const encoder = new TextEncoder();

function makeEngine(initial) {
  const files = new Map();
  let clock = 10;
  const reads = [];
  for (const [rel, content] of Object.entries(initial)) {
    files.set(rel, { content, mtime: ++clock });
  }
  function snapshotHash() {
    return JSON.stringify(
      [...files.entries()]
        .sort(([a], [b]) => a.localeCompare(b))
        .map(([rel, meta]) => [rel, meta.content, meta.mtime]),
    );
  }
  const client = {
    async snapshot() {
      return { ok: true, type: 'snapshot', hash: snapshotHash(), base64: 'c25hcA==' };
    },
    async fsList(dir) {
      const prefix = dir === '/work' ? '' : dir.replace(/^\/work\//, '');
      if (prefix && ![...files.keys()].some((rel) => rel.startsWith(prefix + '/'))) {
        return { ok: false, error: 'not found' };
      }
      const entries = new Map();
      for (const [rel, meta] of files) {
        if (prefix && !rel.startsWith(prefix + '/')) continue;
        const rest = prefix ? rel.slice(prefix.length + 1) : rel;
        const parts = rest.split('/');
        const name = parts[0];
        if (parts.length > 1) {
          entries.set(name, { name, kind: 'dir', size: 0, mtime: 0 });
        } else {
          entries.set(name, {
            name,
            kind: 'file',
            size: encoder.encode(meta.content).length,
            mtime: meta.mtime,
          });
        }
      }
      return { ok: true, entries: [...entries.values()] };
    },
    async fsRead(path) {
      reads.push(path);
      const rel = path.replace(/^\/work\//, '');
      const meta = files.get(rel);
      if (!meta) return { ok: false, error: 'not found' };
      return { ok: true, content: meta.content };
    },
    write(rel, content) {
      files.set(rel, { content, mtime: ++clock });
    },
    /** Simulate an anomalous same-size overwrite that did not advance mtime. */
    overwriteSameMeta(rel, content) {
      const previous = files.get(rel);
      if (!previous) throw new Error('missing file ' + rel);
      if (encoder.encode(previous.content).length !== encoder.encode(content).length) {
        throw new Error('overwriteSameMeta requires equal byte length');
      }
      files.set(rel, { content, mtime: previous.mtime });
    },
    remove(rel) {
      files.delete(rel);
    },
    reads,
    files,
    snapshotHash,
  };
  return client;
}

function makeWriter() {
  const stored = new Map();
  const calls = [];
  let failNext = false;
  return {
    stored,
    calls,
    failNext() {
      failNext = true;
    },
    async applyChanges(changes) {
      const put = changes.put || {};
      const remove = [...(changes.remove || [])];
      if (failNext) {
        failNext = false;
        throw new Error('quota exceeded');
      }
      calls.push({ put: { ...put }, remove });
      for (const path of remove) stored.delete(path);
      for (const [path, content] of Object.entries(put)) stored.set(path, content);
      return { written: Object.keys(put).length, deleted: remove.length };
    },
  };
}

const initial = {
  'README.txt': 'hello\n',
  'logs/app.log': 'line1\nline2\n',
  'notes/example.txt': 'nested\n',
};

// Listing and full read helpers walk nested directories.
{
  const engine = makeEngine(initial);
  const listing = await listEngineWorkspace(engine, '/work');
  check(
    'listEngineWorkspace includes nested files only',
    listing.size === 3 &&
      listing.has('README.txt') &&
      listing.has('logs/app.log') &&
      listing.has('notes/example.txt'),
    [...listing.keys()],
  );
  const all = await readEngineWorkspace(engine, '/work');
  check(
    'readEngineWorkspace returns sorted file map',
    JSON.stringify(Object.keys(all)) === JSON.stringify(['README.txt', 'logs/app.log', 'notes/example.txt']) &&
      all['logs/app.log'] === 'line1\nline2\n',
    all,
  );
}

// Prime verifies content equality then read-only sync does no fsRead / write.
{
  const engine = makeEngine(initial);
  const writer = makeWriter();
  const sync = new WorkspaceSync('/work');
  await sync.primeFromEngine(engine, initial);
  check(
    'primeFromEngine verifies each equal-size file by reading it',
    engine.reads.length === 3 && JSON.stringify([...engine.reads].sort()) === JSON.stringify(['/work/README.txt', '/work/logs/app.log', '/work/notes/example.txt']),
    engine.reads,
  );
  engine.reads.length = 0;
  const stats = await sync.sync(engine, writer);
  check(
    'unchanged workspace only lists metadata',
    stats.listed === 3 && stats.read === 0 && stats.written === 0 && stats.deleted === 0 && stats.unchanged === 3,
    stats,
  );
  check('unchanged workspace performs no persistence write', writer.calls.length === 0, writer.calls);
}

// Prime does not trust size alone: same-size differing IndexedDB content is repaired.
{
  const engine = makeEngine({ 'a.txt': 'hello\n', 'b.txt': 'world\n' });
  const writer = makeWriter();
  writer.stored.set('a.txt', 'HELLO\n');
  writer.stored.set('b.txt', 'world\n');
  const sync = new WorkspaceSync('/work');
  await sync.primeFromEngine(engine, { 'a.txt': 'HELLO\n', 'b.txt': 'world\n' });
  check('primeFromEngine reads equal-size mismatched file', engine.reads.includes('/work/a.txt'), engine.reads);
  const stats = await sync.sync(engine, writer);
  check(
    'mismatched equal-size IndexedDB file is reread and repaired',
    stats.read === 1 &&
      stats.written === 1 &&
      stats.unchanged === 1 &&
      writer.stored.get('a.txt') === 'hello\n' &&
      writer.stored.get('b.txt') === 'world\n',
    { stats, stored: [...writer.stored.entries()], reads: engine.reads },
  );
  const clean = await sync.sync(engine, writer);
  check('repaired workspace sync becomes read-only', clean.read === 0 && clean.written === 0 && clean.unchanged === 2, clean);
}

// Snapshot fingerprint catches same-size/same-mtime overwrites and forces a rescan.
{
  const engine = makeEngine({ 'a.txt': 'aaaa', 'b.txt': 'bbbb' });
  const writer = makeWriter();
  writer.stored.set('a.txt', 'aaaa');
  writer.stored.set('b.txt', 'bbbb');
  const sync = new WorkspaceSync('/work');
  await sync.primeFromEngine(engine, { 'a.txt': 'aaaa', 'b.txt': 'bbbb' });
  engine.reads.length = 0;
  engine.overwriteSameMeta('a.txt', 'AAAA');
  const stats = await sync.sync(engine, writer);
  check(
    'fingerprint change with unchanged metadata forces full reread and repairs content',
    stats.read === 2 &&
      stats.written === 1 &&
      writer.stored.get('a.txt') === 'AAAA' &&
      JSON.stringify([...engine.reads].sort()) === JSON.stringify(['/work/a.txt', '/work/b.txt']),
    { stats, reads: engine.reads, stored: [...writer.stored.entries()] },
  );
  const clean = await sync.sync(engine, writer);
  check('sync after fingerprint rescan is read-only', clean.read === 0 && clean.written === 0 && clean.unchanged === 2, clean);
}

// Single changed file: one fsRead, one put, one transaction.
{
  const engine = makeEngine(initial);
  const writer = makeWriter();
  const sync = new WorkspaceSync('/work');
  await sync.primeFromEngine(engine, initial);
  engine.reads.length = 0;
  engine.write('logs/app.log', 'changed\n');
  const stats = await sync.sync(engine, writer);
  check(
    'single mutation reads and writes only changed file',
    stats.read === 1 && stats.written === 1 && stats.deleted === 0 && stats.unchanged === 2,
    stats,
  );
  check('changed file read path correct', JSON.stringify(engine.reads) === JSON.stringify(['/work/logs/app.log']), engine.reads);
  check(
    'single changeset put contains only changed file',
    writer.calls.length === 1 &&
      JSON.stringify(Object.keys(writer.calls[0].put)) === JSON.stringify(['logs/app.log']) &&
      writer.calls[0].remove.length === 0,
    writer.calls,
  );
  check('persisted store updated', writer.stored.get('logs/app.log') === 'changed\n', [...writer.stored.entries()]);

  const second = await sync.sync(engine, writer);
  check('sync after mutation is read-only again', second.read === 0 && second.written === 0 && writer.calls.length === 1, second);
}

// Added and deleted files are applied together in one changeset.
{
  const engine = makeEngine(initial);
  const writer = makeWriter();
  const sync = new WorkspaceSync('/work');
  await sync.primeFromEngine(engine, initial);
  engine.remove('notes/example.txt');
  engine.write('new.txt', 'fresh\n');
  engine.reads.length = 0;
  const stats = await sync.sync(engine, writer);
  check(
    'add + delete reads only the new file',
    stats.read === 1 &&
      JSON.stringify(engine.reads) === JSON.stringify(['/work/new.txt']) &&
      stats.written === 1 &&
      stats.deleted === 1 &&
      stats.unchanged === 2,
    { stats, reads: engine.reads },
  );
  check(
    'add + delete uses one applyChanges transaction',
    writer.calls.length === 1 &&
      JSON.stringify(Object.keys(writer.calls[0].put)) === JSON.stringify(['new.txt']) &&
      JSON.stringify(writer.calls[0].remove) === JSON.stringify(['notes/example.txt']),
    writer.calls,
  );
  check(
    'changed store reflects add and delete',
    writer.stored.has('new.txt') && !writer.stored.has('notes/example.txt'),
    [...writer.stored.entries()],
  );
}

// Failed persistence does not advance the cache; the same diff retries next time.
{
  const engine = makeEngine(initial);
  const writer = makeWriter();
  const sync = new WorkspaceSync('/work');
  await sync.primeFromEngine(engine, initial);
  engine.write('README.txt', 'updated\n');
  writer.failNext();
  let failed = false;
  try {
    await sync.sync(engine, writer);
  } catch (error) {
    failed = error instanceof Error && error.message === 'quota exceeded';
  }
  check('persistence failure rejects sync', failed);
  check('failed sync performed no committed write', writer.calls.length === 0, writer.calls);
  engine.reads.length = 0;
  const retry = await sync.sync(engine, writer);
  check(
    'retry rereads failed file and commits diff',
    retry.read === 1 &&
      JSON.stringify(engine.reads) === JSON.stringify(['/work/README.txt']) &&
      retry.written === 1 &&
      writer.calls.length === 1 &&
      writer.stored.get('README.txt') === 'updated\n',
    { retry, reads: engine.reads, calls: writer.calls },
  );
  const clean = await sync.sync(engine, writer);
  check('clean sync after retry does not reread', clean.read === 0 && clean.written === 0 && writer.calls.length === 1, clean);
}

// Explicit cache prime/reset paths.
{
  const engine = makeEngine({ 'a.txt': 'alpha' });
  const writer = makeWriter();
  const sync = new WorkspaceSync('/work');
  sync.prime({ 'a.txt': 'alpha' });
  const first = await sync.sync(engine, writer);
  check(
    'prime without stamps reads once without rewriting matching content',
    first.read === 1 && first.written === 0,
    first,
  );
  sync.reset();
  const afterReset = await sync.sync(engine, writer);
  check('reset causes next sync to re-establish cache', afterReset.read === 1 && afterReset.written === 1, afterReset);
  check('writer received one commit after reset', writer.calls.length === 1, writer.calls.length);
}

const summary = {
  schema: 'anvesana.app-workspace-sync.v1',
  total: results.length,
  passed: results.filter((r) => r.pass).length,
  results,
};
console.log(JSON.stringify(summary, null, 2));
if (summary.passed !== summary.total) process.exit(1);
