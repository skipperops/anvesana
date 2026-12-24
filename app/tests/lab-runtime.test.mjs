#!/usr/bin/env node
// Shared LabRuntime controller tests: boot/phase transitions, shell single-flight,
// failed response + recovered timeout settlement hooks, interrupt, read-only lock,
// and disposal behavior without duplicating page orchestration.
import { loadTsModule } from './ts-module.mjs';

const results = [];
function check(name, cond, detail) {
  results.push({ name, pass: !!cond, detail: cond ? undefined : detail });
  if (!cond) console.error('FAIL', name, detail === undefined ? '' : JSON.stringify(detail));
}
const tick = (ms = 0) => new Promise((resolve) => setTimeout(resolve, ms));
async function flush(rounds = 4) {
  for (let i = 0; i < rounds; i += 1) await tick();
}

class FakeTerminal {
  constructor(options) {
    this.options = options;
    this.out = '';
    this.handlers = [];
    this.focused = 0;
  }
  write(data) {
    this.out += data;
  }
  writeln(data = '') {
    this.out += data + '\n';
  }
  reset() {
    this.out = '';
  }
  focus() {
    this.focused += 1;
  }
  onData(handler) {
    this.handlers.push(handler);
    return { dispose: () => { this.handlers = this.handlers.filter((h) => h !== handler); } };
  }
  open(host) {
    this.host = host;
  }
  emit(data) {
    for (const handler of [...this.handlers]) handler(data);
  }
}

function makeHost() {
  return {
    dataset: {},
    listeners: new Map(),
    addEventListener(type, handler) {
      this.listeners.set(type, handler);
    },
    removeEventListener(type) {
      this.listeners.delete(type);
    },
  };
}

globalThis.window = { Terminal: FakeTerminal };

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

const { LabRuntime } = await loadTsModule('src/lib/lab-runtime.ts');

function makeRuntime(overrides = {}) {
  MockWorker.instances = [];
  const root = { dataset: {} };
  const statusEl = { textContent: '' };
  const terminalHost = makeHost();
  const phases = [];
  const hooks = { started: [], results: [], settled: [], failures: [], booted: [] };
  let runtime;
  runtime = new LabRuntime({
    root,
    statusEl,
    terminalHost,
    init: { mode: 'challenge', fixtures: { 'a.txt': 'one\n' } },
    status: {
      booting: 'Booting engine…',
      failed: 'engine failed — restart is required',
      readonly: 'read-only (another tab)',
    },
    onPhaseChange: (phase, context) => phases.push({ phase, ...context }),
    onBooted: (session, ready) => {
      hooks.booted.push({
        phase: runtime.phase,
        shellEnabled: terminalHost.dataset.shellEnabled,
        abi: ready.abi,
        state: session.currentState,
      });
    },
    onEngineFailure: (error) => hooks.failures.push(error.message),
    onCommandStart: (command) => hooks.started.push(command),
    onCommandResult: (response, command) => hooks.results.push({ response, command }),
    onCommandSettled: (info) => hooks.settled.push(info),
    ...overrides,
  });
  const worker = MockWorker.instances.at(-1);
  return { runtime, worker, root, statusEl, terminalHost, phases, hooks };
}

async function bootContext(ctx) {
  ctx.worker.emit({ type: 'ready', abi: 5 });
  const bootPromise = ctx.runtime.boot();
  await flush(2);
  const init = ctx.worker.lastOfType('init');
  check('lab boot sends init after worker ready', !!init && init.type === 'init', init);
  ctx.worker.emit({ type: 'response', id: init.id, response: { ok: true, type: 'ready', mode: 'challenge' } });
  await bootPromise;
  await flush();
  return init;
}

// 1. Boot phases, onBooted timing, prompt focus, ready state.
{
  const ctx = makeRuntime();
  await bootContext(ctx);
  check(
    'lab boot invokes onBooted before enabling shell',
    ctx.hooks.booted.length === 1 &&
      ctx.hooks.booted[0].phase === 'booting' &&
      ctx.hooks.booted[0].shellEnabled === 'false' &&
      ctx.hooks.booted[0].abi === 5,
    ctx.hooks.booted,
  );
  check(
    'lab boot reaches ready with shell enabled and status ready',
    ctx.runtime.phase === 'ready' &&
      !ctx.runtime.isBusy &&
      ctx.terminalHost.dataset.shellEnabled === 'true' &&
      ctx.root.dataset.engineState === 'ready' &&
      ctx.statusEl.textContent.includes('ready'),
    { phase: ctx.runtime.phase, host: ctx.terminalHost.dataset, root: ctx.root.dataset, status: ctx.statusEl.textContent },
  );
  check(
    'lab boot emits phase transitions',
    ctx.phases.map((p) => p.phase).join(',') === 'booting,ready' && ctx.phases.at(-1).locked === false,
    ctx.phases,
  );
}

// 2. Successful command streams once, auto hook order, and returns to idle.
{
  const ctx = makeRuntime();
  await bootContext(ctx);
  const term = ctx.terminalHost.terminal;
  const fakeTerm = ctx.runtime.term;
  fakeTerm.emit('echo ok');
  fakeTerm.emit('\r');
  await flush(2);
  const exec = ctx.worker.lastOfType('exec');
  check('lab command sends exec and marks busy', !!exec && exec.cmdline === 'echo ok' && ctx.runtime.isBusy && ctx.statusEl.textContent.includes('running'), {
    exec,
    busy: ctx.runtime.isBusy,
    status: ctx.statusEl.textContent,
  });
  await expectActiveRejected(ctx.runtime, /another lab operation is already active: running…/);
  check('lab shell disabled while command busy', ctx.terminalHost.dataset.shellEnabled === 'false', ctx.terminalHost.dataset);
  ctx.worker.emit({ type: 'event', id: exec.id, event: { type: 'stdout', data: 'ok\n' } });
  ctx.worker.emit({
    type: 'response',
    id: exec.id,
    response: { ok: true, stdout: 'ok\n', stderr: '', exitStatus: 0, events: [{ type: 'stdout', data: 'ok\n' }] },
  });
  await flush(4);
  check(
    'lab command hooks run in order with response',
    ctx.hooks.started.at(-1) === 'echo ok' &&
      ctx.hooks.results.at(-1)?.response?.stdout === 'ok\n' &&
      ctx.hooks.settled.at(-1)?.response?.stdout === 'ok\n' &&
      !ctx.hooks.settled.at(-1)?.error,
    ctx.hooks,
  );
  check(
    'lab command rendered streamed stdout exactly once and returned ready',
    (fakeTerm.out.match(/ok/g) || []).length === 2 &&
      ctx.runtime.phase === 'ready' &&
      ctx.terminalHost.dataset.shellEnabled === 'true',
    { out: fakeTerm.out, phase: ctx.runtime.phase },
  );
  void term;
}

// 3. Failed response (ok:false) still settles hooks for workspace sync and returns ready.
{
  const ctx = makeRuntime();
  await bootContext(ctx);
  const fakeTerm = ctx.runtime.term;
  fakeTerm.emit('partial');
  fakeTerm.emit('\r');
  await flush(2);
  const exec = ctx.worker.lastOfType('exec');
  ctx.worker.emit({
    type: 'response',
    id: exec.id,
    response: { ok: false, error: 'partial failure' },
  });
  await flush(4);
  check(
    'failed response is reported and still calls result/settled hooks',
    ctx.hooks.results.at(-1)?.response?.ok === false &&
      ctx.hooks.settled.at(-1)?.response?.ok === false &&
      fakeTerm.out.includes('ERROR: partial failure'),
    { hooks: ctx.hooks, out: fakeTerm.out },
  );
  check(
    'failed response leaves session ready without engine failure callback',
    ctx.runtime.phase === 'ready' && ctx.hooks.failures.length === 0 && ctx.terminalHost.dataset.shellEnabled === 'true',
    { phase: ctx.runtime.phase, failures: ctx.hooks.failures },
  );
}

// 4. Recoverable exec timeout reaches onCommandSettled with error and returns ready.
{
  const ctx = makeRuntime({ sessionOptions: { requestTimeoutMs: 20, recoveryTimeoutMs: 150 } });
  await bootContext(ctx);
  const fakeTerm = ctx.runtime.term;
  fakeTerm.emit('sleep 10');
  fakeTerm.emit('\r');
  await flush(2);
  const exec = ctx.worker.lastOfType('exec');
  await tick(40);
  const interrupt = ctx.worker.lastOfType('interrupt');
  check('lab command timeout requests supervisor interrupt', !!interrupt && interrupt.id !== exec.id, interrupt);
  check('lab remains busy during timeout recovery', ctx.runtime.isBusy && ctx.runtime.phase === 'busy', ctx.runtime.phase);
  ctx.worker.emit({
    type: 'response',
    id: interrupt.id,
    response: { ok: true, type: 'interrupted', killed: true, restored: true },
  });
  await flush(6);
  check(
    'timeout error reaches settled hook and session returns ready',
    ctx.hooks.settled.at(-1)?.error?.message.includes('timed out after 20ms') &&
      ctx.runtime.phase === 'ready' &&
      ctx.terminalHost.dataset.shellEnabled === 'true' &&
      fakeTerm.out.includes('ERROR: engine request timed out'),
    { settled: ctx.hooks.settled, phase: ctx.runtime.phase, out: fakeTerm.out },
  );
}

// 5. Interrupt during running command forwards and lets normal response finish.
{
  const ctx = makeRuntime();
  await bootContext(ctx);
  const fakeTerm = ctx.runtime.term;
  fakeTerm.emit('sleep');
  fakeTerm.emit('\r');
  await flush(2);
  const exec = ctx.worker.lastOfType('exec');
  const interruptPromise = ctx.runtime.interrupt();
  await flush(2);
  const interrupt = ctx.worker.lastOfType('interrupt');
  check('lab interrupt sends interrupt request while busy', !!interrupt && interrupt.id !== exec.id && ctx.runtime.isBusy, interrupt);
  ctx.worker.emit({
    type: 'response',
    id: interrupt.id,
    response: { ok: true, type: 'interrupted', killed: true, restored: true },
  });
  await interruptPromise;
  ctx.worker.emit({
    type: 'response',
    id: exec.id,
    response: { ok: true, stdout: '', exitStatus: 124, interrupted: true, restored: true, events: [{ type: 'exit', status: 124 }] },
  });
  await flush(4);
  check(
    'interrupted command settles normally and returns ready',
    ctx.hooks.settled.at(-1)?.response?.exitStatus === 124 && ctx.runtime.phase === 'ready',
    { settled: ctx.hooks.settled, phase: ctx.runtime.phase },
  );
}

// 6. Fatal worker failure marks failed, calls failure hook, and blocks shell.
{
  const ctx = makeRuntime();
  await bootContext(ctx);
  const fakeTerm = ctx.runtime.term;
  fakeTerm.emit('crash');
  fakeTerm.emit('\r');
  await flush(2);
  ctx.worker.fail('engine exploded');
  await flush(6);
  check(
    'worker failure calls engine failure hook and settles error',
    ctx.hooks.failures.some((message) => message.includes('engine exploded')) &&
      ctx.hooks.settled.at(-1)?.error?.message.includes('engine exploded'),
    { failures: ctx.hooks.failures, settled: ctx.hooks.settled },
  );
  check(
    'worker failure sets failed phase and disables shell',
    ctx.runtime.phase === 'failed' &&
      ctx.root.dataset.engineState === 'error' &&
      ctx.terminalHost.dataset.shellEnabled === 'false' &&
      ctx.statusEl.textContent.includes('engine failed'),
    { phase: ctx.runtime.phase, root: ctx.root.dataset, host: ctx.terminalHost.dataset, status: ctx.statusEl.textContent },
  );
}

// 7. Locked read-only runtime boots but ignores shell input and reports readonly state.
{
  const ctx = makeRuntime();
  ctx.runtime.setLocked(true, 'read-only lock');
  ctx.worker.emit({ type: 'ready', abi: 6 });
  const bootPromise = ctx.runtime.boot();
  await flush(2);
  const init = ctx.worker.lastOfType('init');
  ctx.worker.emit({ type: 'response', id: init.id, response: { ok: true, type: 'ready', mode: 'challenge' } });
  await bootPromise;
  await flush();
  check(
    'locked runtime reaches ready phase but stays readonly in DOM/status',
    ctx.runtime.phase === 'ready' &&
      ctx.runtime.isLocked &&
      ctx.root.dataset.engineState === 'readonly' &&
      ctx.statusEl.textContent === 'read-only lock' &&
      ctx.terminalHost.dataset.shellEnabled === 'false',
    { phase: ctx.runtime.phase, root: ctx.root.dataset, status: ctx.statusEl.textContent, host: ctx.terminalHost.dataset },
  );
  ctx.runtime.term.emit('echo blocked\r');
  await flush(2);
  check(
    'locked runtime ignores terminal submission',
    !ctx.worker.messages.some((message) => message.type === 'exec') &&
      ctx.terminalHost.dataset.shellCommandCount === '0',
    { messages: ctx.worker.messages, count: ctx.terminalHost.dataset.shellCommandCount },
  );
}

// 8. Dispose terminates worker, disables shell, and is idempotent.
{
  const ctx = makeRuntime();
  await bootContext(ctx);
  ctx.runtime.dispose();
  ctx.runtime.dispose();
  check(
    'dispose terminates session worker and disables shell',
    ctx.runtime.phase === 'terminated' &&
      ctx.worker.terminated === true &&
      ctx.terminalHost.dataset.shellEnabled === 'false',
    { phase: ctx.runtime.phase, terminated: ctx.worker.terminated, host: ctx.terminalHost.dataset },
  );
}

async function expectActiveRejected(runtime, pattern) {
  try {
    await runtime.runExclusive('should-fail', async () => 'never');
    check('active lab operation rejects overlap', false, 'expected rejection');
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    check('active lab operation rejects overlap', pattern.test(message), message);
  }
}

const summary = {
  schema: 'anvesana.app-lab-runtime.v1',
  total: results.length,
  passed: results.filter((r) => r.pass).length,
  results,
};
console.log(JSON.stringify(summary, null, 2));
if (summary.passed !== summary.total) process.exit(1);
