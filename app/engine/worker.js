/* Browser Worker hosting the WASM engine and a supervisor for interrupt requests.
 *
 * Modern browsers make Worker.terminate() the only way to stop a synchronous
 * WASM call. The default worker entrypoint is a thin supervisor that hosts the
 * actual engine in a nested worker (`worker.js?role=engine`). Normal requests
 * are forwarded unchanged. When an `interrupt` arrives while an `exec` is in
 * flight, the supervisor terminates the nested engine worker immediately,
 * respawns the engine, restores the pre-command snapshot (or re-mounts the
 * session fixtures when no snapshot exists), and only then acknowledges the
 * interrupt and resolves the interrupted exec with status 124.
 *
 * App-owned hardening over the PoC supervisor:
 * - fails the whole session on unexpected nested-worker loss instead of
 *   silently re-initializing from stale session fixtures (which could roll
 *   back IndexedDB workspace state on the next sync);
 * - drops dead inner workers and rejects their pending calls on crash;
 * - forwards response events before the final response so clients can consume
 *   them as a chunk stream.
 */
'use strict';

const IS_ENGINE_WORKER = typeof location !== 'undefined' && /[?&]role=engine\b/.test(location.search);

if (IS_ENGINE_WORKER) {
  if (typeof importScripts === 'function') {
    importScripts('./engine.js');
  }

  let engine = null;

  async function start(wasmUrl) {
    if (!engine) {
      const { Engine } = typeof AnvesanaEngine !== 'undefined' ? AnvesanaEngine : self.AnvesanaEngine;
      engine = await Engine.load(wasmUrl || './engine.wasm');
    }
    return engine;
  }

  self.onmessage = async function (event) {
    const msg = event.data || {};
    if (msg.type === 'boot') {
      try {
        await start(msg.wasmUrl);
        self.postMessage({ type: 'ready', abi: engine.exports.anv_version() });
      } catch (e) {
        self.postMessage({ type: 'fatal', error: String(e && e.message || e) });
      }
      return;
    }
    try {
      await start();
      const response = engine.dispatch(msg);
      self.postMessage({ type: 'response', id: msg.id, response });
    } catch (e) {
      self.postMessage({ type: 'fatal', id: msg.id, error: String(e && e.message || e) });
    }
  };
} else {
  let inner = null;
  let innerBoot = null;
  let wasmUrl = './engine.wasm';
  let innerSeq = 0;
  const innerPending = new Map();
  const sessionState = { mode: 'workspace', limits: null, fixtures: null };
  let snapshotValid = false;
  let cachedSnapshot = null;
  let activeExec = null;
  let restoring = null;
  let ensuring = null;
  let sessionInitialized = false;
  let poisonedError = null;

  function asError(value) {
    return value instanceof Error ? value : new Error(String(value && value.message || value));
  }

  function rejectInnerPending(error) {
    for (const [, p] of innerPending) p.reject(error);
    innerPending.clear();
  }

  function disposeInner(reason) {
    const worker = inner;
    inner = null;
    innerBoot = null;
    sessionInitialized = false;
    if (worker) {
      try { worker.terminate(); } catch (_) {}
    }
    rejectInnerPending(new Error(reason || 'engine worker stopped'));
  }

  function invalidateSnapshot() {
    snapshotValid = false;
    cachedSnapshot = null;
  }

  /**
   * Unexpected nested-worker loss poisons the supervisor. In workspace mode
   * the IndexedDB copy may be newer than the last session init fixtures, so
   * re-seeding from fixtures would let the next sync roll the workspace back.
   * The client receives a top-level fatal and must restart from persisted
   * state before accepting commands again.
   */
  function poisonSession(value) {
    const error = asError(value);
    const first = !poisonedError;
    if (first) poisonedError = error;
    const worker = inner;
    inner = null;
    innerBoot = null;
    sessionInitialized = false;
    activeExec = null;
    invalidateSnapshot();
    if (worker) {
      try { worker.terminate(); } catch (_) {}
    }
    rejectInnerPending(poisonedError);
    if (first) {
      self.postMessage({ type: 'fatal', error: String(poisonedError.message || poisonedError) });
    }
  }

  function reportRequestFailure(id, value) {
    const error = asError(value);
    self.postMessage({ type: 'fatal', id, error: String(error.message || error) });
  }

  function spawnInner() {
    if (poisonedError) return Promise.reject(poisonedError);
    if (innerBoot) return innerBoot;
    const worker = new Worker('./worker.js?role=engine');
    inner = worker;
    innerSeq = 0;
    innerBoot = new Promise((resolve, reject) => {
      let booted = false;
      worker.onmessage = (event) => {
        const msg = event.data || {};
        if (msg.type === 'ready') {
          booted = true;
          resolve(msg);
          return;
        }
        if (msg.type === 'fatal') {
          const error = asError(msg.error || 'engine worker failed');
          if (msg.id !== undefined && innerPending.has(msg.id)) {
            const p = innerPending.get(msg.id);
            innerPending.delete(msg.id);
            p.reject(error);
          } else if (!booted) {
            reject(error);
          }
          // Any nested-engine fatal is an unexpected engine failure. Do not
          // auto-reinitialize from session fixtures; fail the outer session.
          if (inner === worker) poisonSession(error);
          return;
        }
        if (msg.type === 'response' && innerPending.has(msg.id)) {
          const p = innerPending.get(msg.id);
          innerPending.delete(msg.id);
          p.resolve(msg.response);
        }
      };
      const failSpawn = (e) => {
        const detail = e && (e.message || e.error || e.type) || e;
        const err = new Error('engine worker error: ' + detail);
        if (!booted) reject(err);
        if (inner === worker) poisonSession(err);
      };
      worker.onerror = failSpawn;
      worker.onmessageerror = failSpawn;
      worker.postMessage({ type: 'boot', wasmUrl });
    });
    return innerBoot;
  }

  function sessionInitMessage() {
    const initMsg = { type: 'init', mode: sessionState.mode };
    if (sessionState.limits) initMsg.limits = sessionState.limits;
    if (sessionState.fixtures) initMsg.fixtures = sessionState.fixtures;
    return initMsg;
  }

  async function reinitializeInner() {
    const initMsg = sessionInitMessage();
    const response = await innerRequest(initMsg);
    if (response && response.ok === false) {
      throw new Error(response.error || 'engine re-initialization failed');
    }
    sessionInitialized = true;
  }

  async function ensureInner() {
    if (poisonedError) throw poisonedError;
    if (restoring) await restoring;
    if (poisonedError) throw poisonedError;
    if (ensuring) return ensuring;
    if (inner && innerBoot) return innerBoot;
    ensuring = (async () => {
      const info = await spawnInner();
      if (poisonedError) throw poisonedError;
      return info;
    })().finally(() => {
      ensuring = null;
    });
    return ensuring;
  }

  function innerRequest(msg) {
    return new Promise((resolve, reject) => {
      if (!inner) {
        reject(new Error('no engine worker'));
        return;
      }
      const id = ++innerSeq;
      innerPending.set(id, { resolve, reject });
      inner.postMessage(Object.assign({}, msg, { id }));
    });
  }

  function forwardResponse(id, response) {
    if (response && Array.isArray(response.events)) {
      for (const ev of response.events) self.postMessage({ type: 'event', id, event: ev });
    }
    self.postMessage({ type: 'response', id, response });
  }

  function cloneFixtures(value) {
    if (!value || typeof value !== 'object' || Array.isArray(value)) return null;
    const copy = {};
    for (const [key, raw] of Object.entries(value)) copy[key] = String(raw);
    return copy;
  }

  function noteSessionMessage(msg) {
    if (msg.type === 'init') {
      if (typeof msg.mode === 'string') sessionState.mode = msg.mode;
      if (msg.limits) sessionState.limits = msg.limits;
      if (msg.fixtures) {
        sessionState.fixtures = cloneFixtures(msg.fixtures);
        invalidateSnapshot();
      }
    } else if (msg.type === 'restore' || msg.type === 'reset') {
      invalidateSnapshot();
    } else if (msg.type === 'fs.write') {
      invalidateSnapshot();
    }
  }

  async function freshInnerFromState() {
    disposeInner('session recreated');
    await spawnInner();
    if (poisonedError) throw poisonedError;
    await reinitializeInner();
  }

  function respawnAndRestore(snapshot) {
    restoring = (async () => {
      try {
        await freshInnerFromState();
        if (snapshot && snapshot.base64) {
          const restored = await innerRequest({ type: 'restore', base64: snapshot.base64 });
          if (!restored || restored.ok !== true) {
            throw new Error('snapshot restore failed after interrupt');
          }
          cachedSnapshot = snapshot;
          snapshotValid = true;
        } else {
          invalidateSnapshot();
        }
      } finally {
        restoring = null;
      }
    })();
    return restoring;
  }

  async function handleExec(msg) {
    if (poisonedError) throw poisonedError;
    if (activeExec) throw new Error('another exec is already active');
    await ensureInner();
    if (poisonedError) throw poisonedError;
    if (activeExec) throw new Error('another exec is already active');
    // Reserve the active slot before taking the pre-exec snapshot so an
    // interrupt arriving during preparation is not mistaken for an idle
    // cooperative interrupt and lost before the command starts.
    const active = {
      id: msg.id, msg, snapshot: null, interrupted: false,
      phase: 'preparing', snapshotPromise: null,
    };
    activeExec = active;
    try {
      if (!snapshotValid) {
        const snapPromise = innerRequest({ type: 'snapshot' });
        active.snapshotPromise = snapPromise;
        const snap = await snapPromise;
        if (!snap || snap.ok !== true || !snap.base64) throw new Error('pre-exec snapshot failed');
        cachedSnapshot = { base64: snap.base64, hash: snap.hash };
        snapshotValid = true;
        active.snapshot = cachedSnapshot;
      } else {
        active.snapshot = cachedSnapshot;
      }
      if (active.interrupted) return;
      active.phase = 'running';
      const internal = Object.assign({}, msg);
      delete internal.id;
      const response = await innerRequest(internal);
      if (active.interrupted) return;
      activeExec = null;
      invalidateSnapshot();
      forwardResponse(active.id, response);
    } catch (e) {
      if (active.interrupted) return;
      if (poisonedError) return; // poisonSession already sent the top-level fatal
      activeExec = null;
      invalidateSnapshot();
      self.postMessage({ type: 'fatal', id: active.id, error: String(e && e.message || e) });
    }
  }

  function handleInterrupt(msg) {
    if (poisonedError) {
      reportRequestFailure(msg.id, poisonedError);
      return;
    }
    if (!activeExec) {
      // No running command: deliver the normal cooperative interrupt message.
      (async () => {
        try {
          await ensureInner();
          const response = await innerRequest(msg);
          self.postMessage({ type: 'response', id: msg.id, response });
        } catch (e) {
          reportRequestFailure(msg.id, e);
        }
      })();
      return;
    }
    const active = activeExec;
    activeExec = null;
    active.interrupted = true;
    const finalize = async () => {
      let snapshot = active.snapshot;
      if (!snapshot && active.snapshotPromise) {
        try {
          const snap = await active.snapshotPromise;
          if (snap && snap.ok === true && snap.base64) {
            snapshot = { base64: snap.base64, hash: snap.hash };
            cachedSnapshot = snapshot;
            snapshotValid = true;
          }
        } catch (_) { /* command never started; fresh fixtures restore state */ }
      }
      if (poisonedError) throw poisonedError;
      // Kill the synchronous WASM execution immediately. The nested worker
      // cannot process messages while executing, so termination is the backstop.
      disposeInner('interrupted');
      await respawnAndRestore(snapshot);
      self.postMessage({
        type: 'response', id: msg.id,
        response: { ok: true, type: 'interrupted', killed: true, restored: true }
      });
      const interruptedResponse = {
        ok: true,
        stdout: '', stderr: '',
        exitStatus: 124,
        limitHit: true,
        interrupted: true,
        restored: true,
        events: [
          { type: 'stderr', data: '' },
          { type: 'exit', status: 124 },
          { type: 'limit-hit' }
        ]
      };
      forwardResponse(active.id, interruptedResponse);
    };
    finalize().catch((e) => {
      if (!poisonedError) poisonSession(e);
    });
  }

  self.onmessage = async function (event) {
    const msg = event.data || {};
    if (msg.type === 'boot') {
      wasmUrl = msg.wasmUrl || wasmUrl;
      try {
        const info = await spawnInner();
        self.postMessage({ type: 'ready', abi: info.abi, supervised: true });
      } catch (e) {
        if (!poisonedError) self.postMessage({ type: 'fatal', error: String(e && e.message || e) });
      }
      return;
    }
    if (poisonedError) {
      reportRequestFailure(msg.id, poisonedError);
      return;
    }
    if (msg.type === 'interrupt') {
      handleInterrupt(msg);
      return;
    }
    if (msg.type === 'exec') {
      try {
        await handleExec(msg);
      } catch (e) {
        reportRequestFailure(msg.id, e);
      }
      return;
    }
    if (msg.type === 'init' && msg.fixtures !== undefined) {
      // App init-with-fixtures starts a clean session so import/reset replaces
      // the live workspace instead of merging into the old VFS.
      try {
        if (activeExec) throw new Error('cannot re-init while exec is active');
        noteSessionMessage(msg);
        disposeInner('session reinitialized');
        await ensureInner();
        const response = await innerRequest(msg);
        if (response && response.ok === false) {
          throw new Error(response.error || 'session re-initialization failed');
        }
        sessionInitialized = true;
        forwardResponse(msg.id, response);
      } catch (e) {
        reportRequestFailure(msg.id, e);
      }
      return;
    }
    if (msg.type === 'reset') {
      try {
        if (activeExec) throw new Error('cannot reset while exec is active');
        invalidateSnapshot();
        await freshInnerFromState();
        self.postMessage({
          type: 'response', id: msg.id,
          response: { ok: true, type: 'ready', mode: sessionState.mode }
        });
      } catch (e) {
        reportRequestFailure(msg.id, e);
      }
      return;
    }
    try {
      await ensureInner();
      noteSessionMessage(msg);
      const response = await innerRequest(msg);
      if (msg.type === 'init' && response && response.ok !== false) {
        sessionInitialized = true;
      }
      if (msg.type === 'snapshot' && response && response.ok) {
        cachedSnapshot = { base64: response.base64, hash: response.hash };
        snapshotValid = true;
      }
      forwardResponse(msg.id, response);
    } catch (e) {
      reportRequestFailure(msg.id, e);
    }
  };
}
