#!/usr/bin/env node
// Direct unit tests for the app-owned supervisor Worker state machine:
// single active exec, snapshot validity, interrupt-during-snapshot, respawn +
// reinit/restore, init/reset while busy, ensure/restore concurrency, and crash
// poisoning instead of stale fixture recovery.
import fs from 'node:fs';
import path from 'node:path';
import vm from 'node:vm';
import { fileURLToPath } from 'node:url';

const appRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const workerSource = fs.readFileSync(path.join(appRoot, 'engine', 'worker.js'), 'utf8');
const results = [];
function check(name, cond, detail) {
  results.push({ name, pass: !!cond, detail: cond ? undefined : detail });
  if (!cond) console.error('FAIL', name, detail === undefined ? '' : JSON.stringify(detail));
}
const tick = (ms = 0) => new Promise((resolve) => setTimeout(resolve, ms));
async function flush(rounds = 4) {
  for (let i = 0; i < rounds; i += 1) await tick();
}

function createHarness(options = {}) {
  const messages = [];
  const inners = [];
  let snapshotCount = 0;
  const configs = options.innerFactory || (() => ({}));

  class MockInner {
    constructor(url) {
      this.url = url;
      this.messages = [];
      this.terminated = false;
      this.onmessage = null;
      this.onerror = null;
      this.onmessageerror = null;
      this.index = inners.length;
      this.config = configs(this, this.index) || {};
      this.manualTypes = new Set(this.config.manualTypes || []);
      inners.push(this);
    }
    get manualBoot() {
      return this.config.manualBoot === true;
    }
    emit(data) {
      if (this.terminated) return;
      if (this.onmessage) this.onmessage({ data });
    }
    emitResponse(msg, response) {
      queueMicrotask(() => {
        if (!this.terminated) this.emit({ type: 'response', id: msg.id, response });
      });
    }
    fatal(message) {
      this.emit({ type: 'fatal', error: message });
    }
    crash(message) {
      if (this.onerror) this.onerror({ message });
    }
    postMessage(msg) {
      this.messages.push(msg);
      if (msg.type === 'boot') {
        if (!this.manualBoot) {
          queueMicrotask(() => this.emit({ type: 'ready', abi: 7 }));
        }
        return;
      }
      if (this.manualTypes.has(msg.type)) {
        if (this.config.onManual) this.config.onManual(this, msg);
        return;
      }
      const reply = (response) => this.emitResponse(msg, response);
      switch (msg.type) {
        case 'init':
          reply({ ok: true, type: 'ready', mode: msg.mode || 'workspace' });
          break;
        case 'snapshot': {
          snapshotCount += 1;
          reply({
            ok: true,
            type: 'snapshot',
            base64: `U05BUC0${snapshotCount}`,
            hash: `hash-${snapshotCount}`,
            size: 64,
          });
          break;
        }
        case 'restore':
          reply({ ok: true, type: 'ready', hash: 'restored-hash' });
          break;
        case 'exec':
          reply({
            ok: true,
            type: 'exec',
            stdout: 'ok\n',
            stderr: '',
            exitStatus: 0,
            events: [
              { type: 'stdout', data: 'ok\n' },
              { type: 'exit', status: 0 },
            ],
          });
          break;
        case 'interrupt':
          reply({ ok: true, type: 'interrupted' });
          break;
        case 'reset':
          reply({ ok: true, type: 'ready', mode: 'workspace' });
          break;
        case 'fs.list':
          reply({ ok: true, entries: [] });
          break;
        default:
          reply({ ok: true, type: msg.type });
      }
    }
    terminate() {
      this.terminated = true;
    }
    lastOfType(type) {
      return [...this.messages].reverse().find((message) => message.type === type);
    }
  }

  const outerSelf = {
    onmessage: null,
    postMessage(message) {
      messages.push(message);
    },
  };
  const sandbox = {
    self: outerSelf,
    location: { search: '' },
    Worker: MockInner,
    console,
    setTimeout,
    clearTimeout,
  };
  vm.runInNewContext(workerSource, sandbox, { filename: 'engine/worker.js' });

  return {
    messages,
    inners,
    send(message) {
      return outerSelf.onmessage({ data: message });
    },
    get snapshotCount() {
      return snapshotCount;
    },
    responses(id) {
      return messages.filter((m) => m.type === 'response' && m.id === id);
    },
    response(id) {
      return messages.find((m) => m.type === 'response' && m.id === id);
    },
    fatalMessages(id) {
      return messages.filter((m) => m.type === 'fatal' && (id === undefined || m.id === id));
    },
    events(id) {
      return messages.filter((m) => m.type === 'event' && m.id === id);
    },
  };
}

async function bootWorker(h, wasmUrl = './engine.wasm') {
  await h.send({ type: 'boot', wasmUrl });
  await flush();
}

// 1. Boot, init, event forwarding order, snapshot caching/invalidation.
{
  const h = createHarness();
  await bootWorker(h);
  check('boot spawns one inner and replies ready', h.inners.length === 1 && h.messages.some((m) => m.type === 'ready' && m.supervised === true && m.abi === 7), h.messages);
  check('boot forwards wasmUrl to inner', h.inners[0].messages[0]?.type === 'boot' && h.inners[0].messages[0]?.wasmUrl === './engine.wasm', h.inners[0].messages);

  await h.send({ type: 'init', id: 1, mode: 'workspace', fixtures: { 'a.txt': 'one\n' } });
  await flush();
  check('init response forwarded', h.response(1)?.response?.ok === true, h.response(1));
  check('init with fixtures replaces boot inner', h.inners.length === 2 && h.inners[0].terminated && !h.inners[1].terminated, h.inners.map((i) => i.terminated));

  h.send({ type: 'exec', id: 2, cmdline: 'echo ok' });
  await flush();
  const inner = h.inners.at(-1);
  const types = inner.messages.map((m) => m.type);
  check(
    'first exec snapshots before running and receives command',
    types.includes('snapshot') && types.includes('exec') && types.indexOf('snapshot') < types.indexOf('exec') && h.snapshotCount === 1,
    { types, snapshots: h.snapshotCount },
  );
  const execEvents = h.events(2);
  const execResponse = h.response(2);
  const eventIdx = h.messages.map((m, i) => (m.type === 'event' && m.id === 2 ? i : -1)).filter((i) => i >= 0);
  const responseIdx = h.messages.indexOf(execResponse);
  check(
    'exec response includes events and forwards events before final response',
    execResponse?.response?.stdout === 'ok\n' &&
      execEvents.length === 2 &&
      eventIdx.every((i) => i < responseIdx),
    { events: execEvents, response: execResponse, eventIdx, responseIdx },
  );

  h.send({ type: 'exec', id: 3, cmdline: 'echo again' });
  await flush();
  check('exec invalidates snapshot so next exec snapshots again', h.snapshotCount === 2, h.snapshotCount);

  await h.send({ type: 'snapshot', id: 3.5 });
  await flush();
  const countAfterSnapshot = h.snapshotCount;
  check('explicit snapshot caches current engine state', h.response(3.5)?.response?.ok === true && countAfterSnapshot === 3, {
    response: h.response(3.5),
    countAfterSnapshot,
  });
  h.send({ type: 'exec', id: 4, cmdline: 'echo cached' });
  await flush();
  check('valid cached snapshot is reused by next exec', h.snapshotCount === countAfterSnapshot, h.snapshotCount);

  await h.send({ type: 'snapshot', id: 4.5 });
  await flush();
  await h.send({ type: 'fs.write', id: 5, path: '/work/a.txt', content: 'two\n' });
  await flush();
  const beforeNext = h.snapshotCount;
  h.send({ type: 'exec', id: 6, cmdline: 'cat a.txt' });
  await flush();
  check('fs.write invalidates cached snapshot', h.snapshotCount === beforeNext + 1, { beforeNext, after: h.snapshotCount });
}

// 2. Overlapping exec while running and while taking pre-exec snapshot.
{
  const h = createHarness({ innerFactory: () => ({ manualTypes: ['exec'] }) });
  await bootWorker(h);
  await h.send({ type: 'init', id: 1, mode: 'workspace', fixtures: {} });
  await flush();
  h.send({ type: 'exec', id: 10, cmdline: 'sleep 1' });
  await flush();
  const activeInner = h.inners.at(-1);
  const running = activeInner.lastOfType('exec');
  check('first exec forwarded to inner', !!running, activeInner.messages);
  h.send({ type: 'exec', id: 11, cmdline: 'echo overlap' });
  await flush();
  check(
    'overlapping running exec is rejected with matching fatal id only',
    h.fatalMessages(11).some((m) => /another exec is already active/.test(m.error)) && !h.fatalMessages(10).length,
    { fatals11: h.fatalMessages(11), fatals10: h.fatalMessages(10) },
  );
  check('rejected overlap does not terminate active inner', !activeInner.terminated && h.inners.length === 2);
  activeInner.emitResponse(running, { ok: true, stdout: 'finished', events: [{ type: 'stdout', data: 'finished' }] });
  await flush();
  check('original active exec still completes', h.response(10)?.response?.stdout === 'finished', h.response(10));

  const h2 = createHarness({ innerFactory: () => ({ manualTypes: ['snapshot', 'exec'] }) });
  await bootWorker(h2);
  h2.send({ type: 'exec', id: 20, cmdline: 'echo preparing' });
  await flush();
  const snapshotMsg = h2.inners[0].lastOfType('snapshot');
  check('exec reserves active slot while snapshot is pending', !!snapshotMsg && h2.responses(20).length === 0, h2.inners[0].messages);
  h2.send({ type: 'exec', id: 21, cmdline: 'echo overlap-preparing' });
  await flush();
  check(
    'overlap during snapshot preparation is rejected',
    h2.fatalMessages(21).some((m) => /another exec is already active/.test(m.error)),
    h2.fatalMessages(21),
  );
  h2.inners[0].emitResponse(snapshotMsg, { ok: true, base64: 'Uw==', hash: 'h' });
  await flush();
  const preparedExec = h2.inners[0].lastOfType('exec');
  check('pending exec starts after snapshot resolves', !!preparedExec, h2.inners[0].messages);
  h2.inners[0].emitResponse(preparedExec, { ok: true, stdout: 'prepared', events: [] });
  await flush();
  check('prepared exec completes', h2.response(20)?.response?.stdout === 'prepared', h2.response(20));
}

// 3. Interrupt during running exec respawns, reinitializes from fixtures, restores snapshot, and reuses it.
{
  const h = createHarness({ innerFactory: () => ({ manualTypes: ['exec'] }) });
  await bootWorker(h);
  await h.send({ type: 'init', id: 1, mode: 'workspace', fixtures: { 'a.txt': 'saved\n' }, limits: { maxSteps: 1000 } });
  await flush();
  h.send({ type: 'exec', id: 2, cmdline: 'sleep forever' });
  await flush();
  const firstInner = h.inners.at(-1);
  const snapshotMsg = firstInner.lastOfType('snapshot');
  const snapshotResponse = h.responses(2);
  check('setup: active exec snapshot pending or completed', !!snapshotMsg && snapshotResponse.length === 0, firstInner.messages);
  await flush();
  const execMsg = firstInner.lastOfType('exec');
  check('setup: hanging exec forwarded', !!execMsg, firstInner.messages);
  const expectedSnapshotHash = `hash-${h.snapshotCount}`;
  check('setup: snapshot hash recorded', expectedSnapshotHash === 'hash-1', expectedSnapshotHash);

  await h.send({ type: 'interrupt', id: 3 });
  await flush(8);
  check('interrupt terminates executing inner', firstInner.terminated === true, firstInner.terminated);
  check('interrupt respawns exactly one inner', h.inners.length === 3 && !h.inners[2].terminated, h.inners.length);
  const secondInner = h.inners.at(-1);
  const initMsg = secondInner.messages.find((m) => m.type === 'init');
  const restoreMsg = secondInner.messages.find((m) => m.type === 'restore');
  check(
    'respawned inner reinitialized from session state',
    initMsg?.mode === 'workspace' &&
      initMsg?.fixtures?.['a.txt'] === 'saved\n' &&
      initMsg?.limits?.maxSteps === 1000,
    initMsg,
  );
  check('respawned inner restores pre-exec snapshot', restoreMsg?.base64 === 'U05BUC01', restoreMsg);
  check(
    'interrupt response acknowledges kill and restore',
    h.response(3)?.response?.ok === true &&
      h.response(3)?.response?.killed === true &&
      h.response(3)?.response?.restored === true,
    h.response(3),
  );
  const interrupted = h.response(2)?.response;
  check(
    'interrupted exec resolves with status 124/restored events',
    interrupted?.exitStatus === 124 &&
      interrupted?.interrupted === true &&
      interrupted?.restored === true &&
      interrupted?.limitHit === true &&
      interrupted?.events?.some((e) => e.type === 'exit' && e.status === 124),
    interrupted,
  );
  const beforeNextExec = h.snapshotCount;
  h.send({ type: 'exec', id: 4, cmdline: 'echo after' });
  await flush();
  const nextExec = secondInner.lastOfType('exec');
  check('cached restored snapshot is valid for next exec', h.snapshotCount === beforeNextExec, {
    beforeNextExec,
    after: h.snapshotCount,
    secondTypes: secondInner.messages.map((m) => m.type),
  });
  check('next exec sent to respawned inner', !!nextExec, secondInner.messages);
  secondInner.emitResponse(nextExec, { ok: true, stdout: 'after', events: [] });
  await flush();
  check('next exec resolves on respawned inner', h.response(4)?.response?.stdout === 'after', h.response(4));
}

// 4. Interrupt during pre-exec snapshot awaits snapshot, then restores that snapshot.
{
  const h = createHarness({ innerFactory: () => ({ manualTypes: ['snapshot', 'exec'] }) });
  await bootWorker(h);
  await h.send({ type: 'init', id: 1, mode: 'workspace', fixtures: { 'a.txt': 'one\n' } });
  await flush();
  h.send({ type: 'exec', id: 2, cmdline: 'sleep before start' });
  await flush();
  const firstInner = h.inners.at(-1);
  const snapshotMsg = firstInner.lastOfType('snapshot');
  check('interrupt-during-snapshot: snapshot pending', !!snapshotMsg && !firstInner.terminated, firstInner.messages);
  await h.send({ type: 'interrupt', id: 3 });
  await flush();
  check('interrupt-during-snapshot waits for snapshot before killing inner', !firstInner.terminated && h.inners.length === 2, {
    terminated: firstInner.terminated,
    inners: h.inners.length,
  });
  firstInner.emitResponse(snapshotMsg, { ok: true, base64: 'U05BUC1QUkVQ', hash: 'prep-hash' });
  await flush(8);
  const secondInner = h.inners.at(-1);
  check('interrupt-during-snapshot respawns after snapshot reply', firstInner.terminated && h.inners.length === 3, {
    terminated: firstInner.terminated,
    inners: h.inners.length,
  });
  check(
    'interrupt-during-snapshot restores the captured snapshot',
    secondInner?.messages.find((m) => m.type === 'restore')?.base64 === 'U05BUC1QUkVQ',
    secondInner?.messages,
  );
  check(
    'interrupt-during-snapshot resolves both interrupt and interrupted exec',
    h.response(3)?.response?.restored === true && h.response(2)?.response?.exitStatus === 124 && h.response(2)?.response?.restored === true,
    { interrupt: h.response(3), exec: h.response(2) },
  );
}

// 5. Cooperative interrupt while idle is forwarded without respawn.
{
  const h = createHarness();
  await bootWorker(h);
  await h.send({ type: 'interrupt', id: 9 });
  await flush();
  const inner = h.inners[0];
  check('idle interrupt forwarded to existing inner', inner.messages.some((m) => m.type === 'interrupt') && h.inners.length === 1 && !inner.terminated, inner.messages);
  check('idle interrupt response forwarded', h.response(9)?.response?.type === 'interrupted', h.response(9));
}

// 6. Init-with-fixtures and reset recreate inner; both refused while exec active.
{
  const h = createHarness({ innerFactory: (inner, index) => (index === 2 ? { manualTypes: ['exec'] } : {}) });
  await bootWorker(h);
  await h.send({ type: 'init', id: 1, mode: 'workspace', fixtures: { 'a.txt': 'one\n' } });
  await flush();
  check('init with fixtures replaces initial inner', h.inners.length === 2 && h.inners[0].terminated && !h.inners[1].terminated, h.inners.map((i) => i.terminated));
  check(
    'init with fixtures applies payload on fresh inner',
    h.inners[1].messages.some((m) => m.type === 'init' && m.fixtures?.['a.txt'] === 'one\n') &&
      h.response(1)?.response?.ok === true,
    { messages: h.inners[1].messages, response: h.response(1) },
  );
  await h.send({ type: 'reset', id: 2 });
  await flush();
  check('reset recreates and reinitializes inner from session state', h.inners.length === 3 && h.inners[1].terminated && !h.inners[2].terminated, h.inners.map((i) => i.terminated));
  const resetInit = h.inners[2].messages.find((m) => m.type === 'init');
  check(
    'reset reinit keeps session fixtures',
    resetInit?.fixtures?.['a.txt'] === 'one\n' && h.response(2)?.response?.ok === true && h.response(2)?.response?.type === 'ready',
    { resetInit, response: h.response(2) },
  );

  h.send({ type: 'exec', id: 3, cmdline: 'sleep active' });
  await flush();
  const activeInner = h.inners[2];
  const running = activeInner.lastOfType('exec');
  await h.send({ type: 'init', id: 4, mode: 'workspace', fixtures: { 'b.txt': 'new\n' } });
  await h.send({ type: 'reset', id: 5 });
  await flush();
  check(
    'init-with-fixtures refused while exec active without replacing inner',
    h.fatalMessages(4).some((m) => /re-init while exec is active/.test(m.error)) && h.inners.length === 3 && !activeInner.terminated,
    { fatal: h.fatalMessages(4), inners: h.inners.length, terminated: activeInner.terminated },
  );
  check(
    'reset refused while exec active without replacing inner',
    h.fatalMessages(5).some((m) => /reset while exec is active/.test(m.error)) && h.inners.length === 3 && !activeInner.terminated,
    { fatal: h.fatalMessages(5), inners: h.inners.length },
  );
  activeInner.emitResponse(running, { ok: true, stdout: 'survived', events: [] });
  await flush();
  check('active exec still completes after refused control requests', h.response(3)?.response?.stdout === 'survived', h.response(3));
}

// 7. Concurrent ensure/restore wait for one boot/restore and forward in order.
{
  const h = createHarness({ innerFactory: () => ({ manualBoot: true }) });
  const p1 = h.send({ type: 'fs.list', id: 1, path: '/work' });
  const p2 = h.send({ type: 'fs.list', id: 2, path: '/work' });
  await flush();
  check('concurrent requests during boot spawn only one inner', h.inners.length === 1 && h.inners[0].messages.length === 1, {
    inners: h.inners.length,
    messages: h.inners[0].messages,
  });
  h.inners[0].emit({ type: 'ready', abi: 7 });
  await Promise.all([p1, p2]);
  await flush();
  check(
    'both queued requests forward after single boot and resolve',
    h.inners[0].messages.filter((m) => m.type === 'fs.list').length === 2 &&
      h.response(1)?.response?.ok === true &&
      h.response(2)?.response?.ok === true,
    { messages: h.inners[0].messages, r1: h.response(1), r2: h.response(2) },
  );

  const h2 = createHarness({
    innerFactory: (inner, index) => (index === 0 ? { manualTypes: ['exec'] } : { manualTypes: ['restore'] }),
  });
  await bootWorker(h2);
  await h2.send({ type: 'init', id: 1, mode: 'workspace', fixtures: { 'a.txt': 'one\n' } });
  await flush();
  const initialInner = h2.inners[h2.inners.length - 1];
  initialInner.manualTypes = new Set(['exec']);
  h2.send({ type: 'exec', id: 2, cmdline: 'sleep' });
  await flush();
  const running = initialInner.lastOfType('exec');
  await h2.send({ type: 'interrupt', id: 3 });
  await flush(8);
  const respawned = h2.inners[h2.inners.length - 1];
  const restoreMsg = respawned.lastOfType('restore');
  check('setup: restore pending on respawned inner', !!restoreMsg && !h2.responses(3).length, respawned.messages);
  h2.send({ type: 'exec', id: 4, cmdline: 'echo queued' });
  await flush();
  check('exec waits for in-progress restore before touching inner', !respawned.lastOfType('exec'), respawned.messages);
  respawned.emitResponse(restoreMsg, { ok: true, type: 'ready', hash: 'restored' });
  await flush(8);
  const queuedExec = respawned.lastOfType('exec');
  const restoreIdx = respawned.messages.indexOf(restoreMsg);
  const execIdx = respawned.messages.indexOf(queuedExec);
  check(
    'exec queued during restore runs after restore completes',
    !!queuedExec && restoreIdx < execIdx && h2.response(4)?.response?.stdout === 'ok\n',
    { restoreIdx, execIdx, response: h2.response(4) },
  );
  check('interrupted exec still resolves after restore', h2.response(2)?.response?.exitStatus === 124, h2.response(2));
  void running;
}

// 8. Unexpected inner crash poisons session: no stale fixture respawn, pending fails, later requests fail.
{
  const h = createHarness();
  await bootWorker(h);
  await h.send({ type: 'init', id: 1, mode: 'workspace', fixtures: { 'a.txt': 'stale-fixture\n' } });
  await flush();
  const inner = h.inners[h.inners.length - 1];
  const innerCount = h.inners.length;
  inner.fatal('unexpected engine crash');
  await flush();
  check(
    'unexpected inner fatal posts top-level fatal and poisons only current inner',
    h.fatalMessages().some((m) => m.id === undefined && /unexpected engine crash/.test(m.error)),
    h.fatalMessages(),
  );
  check('crash terminates dead inner and does not respawn from fixtures', inner.terminated && h.inners.length === innerCount, {
    terminated: inner.terminated,
    inners: h.inners.length,
  });
  h.send({ type: 'exec', id: 2, cmdline: 'ls' });
  await flush();
  check(
    'requests after crash fail with poisoned error without spawning inner',
    h.fatalMessages(2).some((m) => /unexpected engine crash/.test(m.error)) && h.inners.length === innerCount,
    { fatal: h.fatalMessages(2), inners: h.inners.length },
  );
  check(
    'no stale fixture re-init occurred after crash',
    h.inners.every((item) => item.messages.filter((m) => m.type === 'init').length <= 1),
    h.inners.map((item) => item.messages.map((m) => m.type)),
  );
}

// 9. Inner worker error event and crash during active exec both poison the session.
{
  const h = createHarness();
  await bootWorker(h);
  const inner = h.inners[0];
  inner.crash('worker onerror');
  await flush();
  check(
    'inner onerror posts top-level fatal and terminates inner',
    h.fatalMessages().some((m) => m.id === undefined && /worker onerror/.test(m.error)) && inner.terminated,
    { fatal: h.fatalMessages(), terminated: inner.terminated },
  );

  const h2 = createHarness({ innerFactory: () => ({ manualTypes: ['exec'] }) });
  await bootWorker(h2);
  await h2.send({ type: 'init', id: 1, mode: 'workspace', fixtures: { 'a.txt': 'one\n' } });
  await flush();
  const activeInner = h2.inners[h2.inners.length - 1];
  h2.send({ type: 'exec', id: 2, cmdline: 'sleep' });
  await flush();
  check('setup: exec running before crash', !!activeInner.lastOfType('exec'), activeInner.messages);
  const countBefore = h2.inners.length;
  activeInner.fatal('crash during exec');
  await flush();
  check(
    'crash during exec poisons without respawn or exec response',
    h2.fatalMessages().some((m) => m.id === undefined && /crash during exec/.test(m.error)) &&
      h2.responses(2).length === 0 &&
      h2.inners.length === countBefore,
    { fatal: h2.fatalMessages(), responses: h2.responses(2), inners: h2.inners.length },
  );
}

const summary = {
  schema: 'anvesana.app-engine-worker.v1',
  total: results.length,
  passed: results.filter((r) => r.pass).length,
  results,
};
console.log(JSON.stringify(summary, null, 2));
if (summary.passed !== summary.total) process.exit(1);
