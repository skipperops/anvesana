#!/usr/bin/env node
// Lifecycle, timeout, event routing, failure, and restart tests for EngineClient
// using a controllable mock Worker.
import { loadTsModule } from './ts-module.mjs';

const results = [];
function check(name, cond, detail) {
  results.push({ name, pass: !!cond, detail: cond ? undefined : detail });
  if (!cond) console.error('FAIL', name, detail === undefined ? '' : JSON.stringify(detail));
}

async function expectReject(promise, pattern, label) {
  try {
    await promise;
    check(label, false, 'expected rejection');
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    check(label, pattern.test(message), message);
  }
}

class MockWorker {
  static instances = [];
  constructor(url) {
    this.url = url;
    this.messages = [];
    this.onmessage = null;
    this.onerror = null;
    this.onmessageerror = null;
    this.terminated = false;
    MockWorker.instances.push(this);
  }
  postMessage(message) {
    this.messages.push(message);
  }
  emit(data) {
    if (this.onmessage) this.onmessage({ data });
  }
  fail(message = 'boom') {
    if (this.onerror) this.onerror({ message });
  }
  terminate() {
    this.terminated = true;
  }
  lastOfType(type) {
    return [...this.messages].reverse().find((message) => message.type === type);
  }
}

globalThis.Worker = MockWorker;
const { EngineClient } = await loadTsModule('src/lib/engine-client.ts');

function freshWorker() {
  return MockWorker.instances[MockWorker.instances.length - 1];
}

// 1. Boot, ready metadata, asset URLs, and terminate state.
{
  MockWorker.instances = [];
  const states = [];
  const client = new EngineClient({
    onStateChange: (state, error) => states.push([state, error?.message]),
  });
  const worker = freshWorker();
  check('default worker URL is base-aware root', worker.url === '/engine/worker.js', worker.url);
  check('boot message carries wasm URL', worker.messages[0]?.type === 'boot' && worker.messages[0]?.wasmUrl === '/engine/engine.wasm', worker.messages[0]);
  check('initial state is booting', client.currentState === 'booting', client.currentState);
  worker.emit({ type: 'ready', abi: 42, supervised: true });
  const info = await client.waitForReady();
  check('ready info returned', info.abi === 42 && info.supervised === true, info);
  check('state transitions to ready', client.currentState === 'ready' && states.at(-1)[0] === 'ready', states);
  client.terminate();
  check('terminate updates state and stops worker', client.currentState === 'terminated' && worker.terminated, {
    state: client.currentState,
    terminated: worker.terminated,
  });
}

// 2. Pending requests reject when the worker errors or crashes.
{
  MockWorker.instances = [];
  const states = [];
  const client = new EngineClient({ onStateChange: (state, error) => states.push([state, error?.message]) });
  const worker = freshWorker();
  worker.emit({ type: 'ready', abi: 1 });
  await client.waitForReady();
  const pending = client.exec('sleep 100');
  check('exec request includes id', typeof worker.lastOfType('exec')?.id === 'number', worker.lastOfType('exec'));
  worker.fail('crashed');
  await expectReject(pending, /engine worker error: crashed/, 'worker error rejects pending exec');
  check('worker error marks client failed', client.currentState === 'failed', client.currentState);
  check('failure state callback has error', states.some(([state, message]) => state === 'failed' && message === 'engine worker error: crashed'), states);
  await expectReject(client.exec('ls'), /failed state; restart is required/, 'requests reject while failed');
}

// 3. Exec timeouts interrupt/restore through the supervisor, then reject and stay usable.
{
  MockWorker.instances = [];
  const client = new EngineClient({ requestTimeoutMs: 20, recoveryTimeoutMs: 200 });
  const worker = freshWorker();
  worker.emit({ type: 'ready', abi: 1 });
  await client.waitForReady();
  const timedOut = client.exec('sleep 10');
  const timedOutId = worker.lastOfType('exec').id;
  let settled = false;
  timedOut.catch(() => {
    settled = true;
  });
  await new Promise((resolve) => setTimeout(resolve, 45));
  const interrupt = worker.lastOfType('interrupt');
  check(
    'exec timeout sends supervisor interrupt recovery request',
    !!interrupt && typeof interrupt.id === 'number' && interrupt.id > timedOutId,
    { timedOutId, interrupt },
  );
  check('timeout waits for recovery acknowledgement before rejecting', settled === false, settled);
  check('client stays ready while recovery is pending', client.currentState === 'ready', client.currentState);
  worker.emit({
    type: 'response',
    id: interrupt.id,
    response: { ok: true, type: 'interrupted', killed: true, restored: true },
  });
  await expectReject(timedOut, /timed out after 20ms/, 'request timeout rejects after recovery');
  check('timeout does not mark client failed after recovery', client.currentState === 'ready', client.currentState);
  check('timed-out exec settled after interrupt response', settled === true, settled);
  worker.emit({ type: 'response', id: timedOutId, response: { ok: true, stdout: 'late' } });
  const next = client.exec('echo ok');
  const nextId = worker.lastOfType('exec').id;
  check('next request gets a fresh id', nextId > interrupt.id, { interruptId: interrupt.id, nextId });
  worker.emit({ type: 'response', id: nextId, response: { ok: true, stdout: 'ok' } });
  const response = await next;
  check('client still works after timeout recovery', response.stdout === 'ok', response);
}

// 3b. Failed timeout recovery fails the client instead of staying ready over a live exec.
{
  MockWorker.instances = [];
  const client = new EngineClient({ requestTimeoutMs: 15, recoveryTimeoutMs: 20 });
  const worker = freshWorker();
  worker.emit({ type: 'ready', abi: 1 });
  await client.waitForReady();
  const timedOut = client.exec('sleep forever');
  await expectReject(timedOut, /timed out after 15ms/, 'timed-out exec rejects when recovery times out');
  check('unacknowledged recovery marks client failed', client.currentState === 'failed', client.currentState);
  check('unacknowledged recovery terminates worker', worker.terminated === true, worker.terminated);
  await expectReject(client.exec('ls'), /failed state; restart is required/, 'failed recovery blocks further exec');
}

// 3c. An explicit failed interrupt response also fails the client.
{
  MockWorker.instances = [];
  const client = new EngineClient({ requestTimeoutMs: 15, recoveryTimeoutMs: 150 });
  const worker = freshWorker();
  worker.emit({ type: 'ready', abi: 1 });
  await client.waitForReady();
  const timedOut = client.exec('sleep forever');
  await new Promise((resolve) => setTimeout(resolve, 30));
  const interrupt = worker.lastOfType('interrupt');
  worker.emit({
    type: 'response',
    id: interrupt.id,
    response: { ok: false, error: 'restore failed' },
  });
  await expectReject(timedOut, /timed out after 15ms/, 'failed recovery still rejects timeout');
  check('failed interrupt recovery marks client failed', client.currentState === 'failed', client.currentState);
}

// 4. Events route to the matching request callback and responses resolve independently.
{
  MockWorker.instances = [];
  const globalEvents = [];
  const client = new EngineClient({ onEvent: (event, id) => globalEvents.push({ event, id }) });
  const worker = freshWorker();
  worker.emit({ type: 'ready', abi: 1 });
  await client.waitForReady();
  const seen1 = [];
  const seen2 = [];
  const p1 = client.exec('first', '', { onEvent: (event, id) => seen1.push({ event, id }) });
  const id1 = worker.lastOfType('exec').id;
  const p2 = client.exec('second', '', { onEvent: (event, id) => seen2.push({ event, id }) });
  const id2 = worker.lastOfType('exec').id;
  check('concurrent requests get distinct ids', id1 !== id2, { id1, id2 });
  worker.emit({ type: 'event', id: id1, event: { type: 'stdout', data: 'one' } });
  worker.emit({ type: 'event', id: id2, event: { type: 'stdout', data: 'two' } });
  worker.emit({ type: 'event', id: 9999, event: { type: 'status', data: 'orphan' } });
  worker.emit({ type: 'response', id: id1, response: { ok: true, stdout: 'one' } });
  worker.emit({ type: 'response', id: id2, response: { ok: true, stdout: 'two' } });
  const [r1, r2] = await Promise.all([p1, p2]);
  check('request event callback receives only its event', seen1.length === 1 && seen1[0].event.data === 'one' && seen1[0].id === id1, seen1);
  check('second request event callback receives only its event', seen2.length === 1 && seen2[0].event.data === 'two' && seen2[0].id === id2, seen2);
  check('orphan events fall back to client listener', globalEvents.some(({ event, id }) => event.data === 'orphan' && id === 9999), globalEvents);
  check('concurrent responses resolve', r1.stdout === 'one' && r2.stdout === 'two', { r1, r2 });
}

// 5. A fatal message with an id rejects only that request.
{
  MockWorker.instances = [];
  const client = new EngineClient();
  const worker = freshWorker();
  worker.emit({ type: 'ready', abi: 1 });
  await client.waitForReady();
  const bad = client.exec('bad');
  const badId = worker.lastOfType('exec').id;
  const good = client.exec('good');
  const goodId = worker.lastOfType('exec').id;
  worker.emit({ type: 'fatal', id: badId, error: 'dispatch exploded' });
  await expectReject(bad, /dispatch exploded/, 'fatal id rejects matching request');
  check('single fatal leaves client ready', client.currentState === 'ready', client.currentState);
  worker.emit({ type: 'response', id: goodId, response: { ok: true, stdout: 'fine' } });
  const goodRes = await good;
  check('other pending request still resolves after fatal id', goodRes.stdout === 'fine', goodRes);
}

// 6. Restart rejects old pending work, replaces the worker, and becomes ready again.
{
  MockWorker.instances = [];
  const client = new EngineClient();
  const first = freshWorker();
  first.emit({ type: 'ready', abi: 1 });
  await client.waitForReady();
  const abandoned = client.exec('abandoned');
  const restart = client.restart();
  check('restart terminates old worker', first.terminated === true, first.terminated);
  check('restart spawns a new worker', MockWorker.instances.length === 2, MockWorker.instances.length);
  await expectReject(abandoned, /engine restarting/, 'restart rejects old pending request');
  const second = freshWorker();
  check('new worker receives boot', second.messages[0]?.type === 'boot', second.messages[0]);
  second.emit({ type: 'ready', abi: 7 });
  const info = await restart;
  check('restart resolves with new ready info', info.abi === 7 && client.currentState === 'ready', { info, state: client.currentState });
  const p = client.exec('echo after');
  const id = second.lastOfType('exec').id;
  second.emit({ type: 'response', id, response: { ok: true, stdout: 'after' } });
  const res = await p;
  check('new worker handles subsequent requests', res.stdout === 'after', res);
}

// 7. Terminate rejects pending work and blocks further requests.
{
  MockWorker.instances = [];
  const client = new EngineClient();
  const worker = freshWorker();
  worker.emit({ type: 'ready', abi: 1 });
  await client.waitForReady();
  const pending = client.exec('sleep 1');
  client.terminate();
  await expectReject(pending, /terminated/, 'terminate rejects pending request');
  await expectReject(client.exec('ls'), /terminated/, 'requests reject after terminate');
  check('terminate stops worker once', worker.terminated === true, worker.terminated);
}

// 8. Terminate and restart reject pending readiness waiters.
{
  MockWorker.instances = [];
  const client = new EngineClient();
  const first = freshWorker();
  const waiting = client.waitForReady();
  client.terminate();
  await expectReject(waiting, /engine session terminated/, 'terminate rejects pending ready waiter');
  check('terminate clears worker before ready', first.terminated === true, first.terminated);

  MockWorker.instances = [];
  const client2 = new EngineClient();
  const first2 = freshWorker();
  const waiting2 = client2.waitForReady();
  const restartPromise = client2.restart();
  await expectReject(waiting2, /engine restarting/, 'restart rejects old ready waiter');
  const second2 = freshWorker();
  second2.emit({ type: 'ready', abi: 9 });
  const info = await restartPromise;
  check('restart ready waiter resolves with new worker', info.abi === 9 && first2.terminated === true, { info, terminated: first2.terminated });
}

// 9. Worker construction failure surfaces through ready and state.
{
  const OriginalWorker = globalThis.Worker;
  MockWorker.instances = [];
  globalThis.Worker = class {
    constructor() {
      throw new Error('no worker support');
    }
  };
  const states = [];
  const client = new EngineClient({ onStateChange: (state, error) => states.push([state, error?.message]) });
  await expectReject(client.waitForReady(), /no worker support/, 'constructor failure rejects ready');
  check('constructor failure sets failed state', client.currentState === 'failed' && states.some(([state]) => state === 'failed'), { state: client.currentState, states });
  globalThis.Worker = OriginalWorker;
}

const summary = {
  schema: 'anvesana.app-engine-client.v1',
  total: results.length,
  passed: results.filter((r) => r.pass).length,
  results,
};
console.log(JSON.stringify(summary, null, 2));
if (summary.passed !== summary.total) process.exit(1);
