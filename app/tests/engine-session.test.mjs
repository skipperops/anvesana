#!/usr/bin/env node
// Shared EngineSession lifecycle tests: single-flight, busy/ready transitions,
// timeout recovery, worker failure, and restart against a controllable Worker.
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
const tick = (ms = 0) => new Promise((resolve) => setTimeout(resolve, ms));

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
const { EngineSession } = await loadTsModule('src/lib/engine-session.ts');

function freshWorker() {
  return MockWorker.instances[MockWorker.instances.length - 1];
}

async function bootSession(options = {}) {
  MockWorker.instances = [];
  const states = [];
  const session = new EngineSession({
    init: { mode: 'challenge', fixtures: { 'a.txt': 'one\n' } },
    onState: (state) => states.push(state),
    ...options,
  });
  const worker = freshWorker();
  worker.emit({ type: 'ready', abi: 3 });
  const bootPromise = session.boot();
  await tick();
  const init = worker.lastOfType('init');
  check('session boot sends init after ready', !!init && init.mode === 'challenge', init);
  worker.emit({ type: 'response', id: init.id, response: { ok: true, type: 'ready', mode: 'challenge' } });
  await bootPromise;
  return { session, worker, states };
}

// 1. Boot transitions and single-flight enforcement for exec/validate/reinit/reset.
{
  const { session, worker, states } = await bootSession();
  check('boot reaches ready state', session.currentState === 'ready' && !session.isBusy, session.currentState);
  check('boot emits ready state transition', states.at(-1) === 'ready', states);

  const first = session.exec('sleep 1');
  const execMsg = worker.lastOfType('exec');
  check('exec sets busy operation', session.isBusy && session.currentState === 'busy' && session.activeOperation === 'exec', {
    busy: session.isBusy,
    state: session.currentState,
    op: session.activeOperation,
  });
  await expectReject(session.exec('second'), /another engine operation is already active: exec/, 'second exec rejected while first active');
  await expectReject(
    session.validate({ id: 'c' }, 'cmd', {}, {}),
    /another engine operation is already active: exec/,
    'validate rejected while exec active',
  );
  await expectReject(session.reinit({ mode: 'challenge' }), /another engine operation is already active: exec/, 'reinit rejected while exec active');
  await expectReject(session.reset(), /another engine operation is already active: exec/, 'reset rejected while exec active');

  const interrupting = session.interrupt();
  const interruptMsg = worker.lastOfType('interrupt');
  check('interrupt remains available during exec', !!interruptMsg && interruptMsg.id !== execMsg.id, interruptMsg);
  worker.emit({ type: 'response', id: interruptMsg.id, response: { ok: true, type: 'interrupted' } });
  await interrupting;
  worker.emit({
    type: 'event',
    id: execMsg.id,
    event: { type: 'stdout', data: 'partial' },
  });
  const events = [];
  worker.emit({ type: 'response', id: execMsg.id, response: { ok: true, stdout: 'done', exitStatus: 0 } });
  const res = await first;
  check('exec resolves after response and returns to ready', res.stdout === 'done' && session.currentState === 'ready' && !session.isBusy, {
    res,
    state: session.currentState,
  });
}

// 2. Exec timeout recovers through supervisor interrupt and unlocks next operation.
{
  const { session, worker } = await bootSession({ requestTimeoutMs: 20, recoveryTimeoutMs: 120 });
  const first = session.exec('sleep 10');
  const firstMsg = worker.lastOfType('exec');
  let settled = false;
  first.catch(() => {
    settled = true;
  });
  await tick(40);
  const interrupt = worker.lastOfType('interrupt');
  check('session timeout triggers interrupt recovery', !!interrupt && interrupt.id > firstMsg.id, interrupt);
  check('session stays busy during timeout recovery', session.isBusy && session.currentState === 'busy', session.currentState);
  await expectReject(session.exec('blocked'), /another engine operation is already active: exec/, 'exec blocked while timeout recovery pending');
  worker.emit({
    type: 'response',
    id: interrupt.id,
    response: { ok: true, type: 'interrupted', killed: true, restored: true },
  });
  await expectReject(first, /timed out after 20ms/, 'timed-out exec rejects after recovery');
  await tick();
  check('session returns ready after successful timeout recovery', session.currentState === 'ready' && !session.isBusy && settled, {
    state: session.currentState,
    busy: session.isBusy,
    settled,
  });
  const next = session.exec('echo ok');
  const nextMsg = worker.lastOfType('exec');
  worker.emit({ type: 'response', id: nextMsg.id, response: { ok: true, stdout: 'ok' } });
  const res = await next;
  check('session works after timeout recovery', res.stdout === 'ok', res);
}

// 3. Worker failure marks the session failed, blocks work, and restart recovers.
{
  const { session, worker } = await bootSession();
  const pending = session.exec('sleep forever');
  const execMsg = worker.lastOfType('exec');
  worker.fail('kaboom');
  await expectReject(pending, /engine worker error: kaboom/, 'pending exec rejects on worker crash');
  await tick();
  check('worker crash marks session failed', session.currentState === 'failed' && !session.isBusy, session.currentState);
  await expectReject(session.exec('ls'), /engine session is not available; restart is required|another engine operation/, 'exec blocked while failed');
  await expectReject(session.reinit({ mode: 'challenge' }), /engine session is not available; restart is required/, 'reinit blocked while failed');

  const restartPromise = session.restart({ mode: 'workspace', fixtures: { 'b.txt': 'two\n' } });
  const second = freshWorker();
  check('restart spawns fresh worker and terminates old', MockWorker.instances.length === 2 && worker.terminated === true, {
    instances: MockWorker.instances.length,
    terminated: worker.terminated,
  });
  second.emit({ type: 'ready', abi: 4 });
  await tick();
  const init = second.lastOfType('init');
  check('restart reinitializes with new init options', !!init && init.mode === 'workspace' && init.fixtures['b.txt'] === 'two\n', init);
  second.emit({ type: 'response', id: init.id, response: { ok: true, type: 'ready', mode: 'workspace' } });
  const ready = await restartPromise;
  check('restart returns ready metadata and ready state', ready.abi === 4 && session.currentState === 'ready', {
    ready,
    state: session.currentState,
  });
  const after = session.validate({ id: 'c' }, 'echo x', { 'a.txt': 'x' }, {});
  const valMsg = second.lastOfType('validate');
  second.emit({ type: 'response', id: valMsg.id, response: { ok: true, status: 'pass' } });
  const valRes = await after;
  check('restarted session handles validate', valRes.status === 'pass' && session.currentState === 'ready', valRes);
  void execMsg;
}

// 4. Crash during timeout recovery fails the client and session.
{
  const { session, worker } = await bootSession({ requestTimeoutMs: 15, recoveryTimeoutMs: 80 });
  const first = session.exec('hang');
  await tick(30);
  check('timeout recovery interrupt sent before crash', !!worker.lastOfType('interrupt'), worker.messages);
  worker.fail('crash during recovery');
  await expectReject(first, /timed out after 15ms|engine worker error/, 'recovery crash rejects pending exec');
  await tick();
  check('crash during recovery leaves session failed', session.currentState === 'failed', session.currentState);
}

const summary = {
  schema: 'anvesana.app-engine-session.v1',
  total: results.length,
  passed: results.filter((r) => r.pass).length,
  results,
};
console.log(JSON.stringify(summary, null, 2));
if (summary.passed !== summary.total) process.exit(1);
