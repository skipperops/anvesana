/* Browser Worker hosting the WASM engine and a supervisor for interrupt requests.
 *
 * Modern browsers make Worker.terminate() the only way to stop a synchronous
 * WASM call. The default worker entrypoint is a thin supervisor that hosts the
 * actual engine in a nested worker (`worker.js?role=engine`). Normal requests
 * are forwarded unchanged. When an `interrupt` arrives while an `exec` is in
 * flight, the supervisor terminates the nested engine worker immediately,
 * acknowledges the interrupt, respawns the engine, restores the pre-command
 * snapshot, and resolves the interrupted exec with cooperative-cancel status.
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
      if (response && Array.isArray(response.events)) {
        for (const ev of response.events) self.postMessage({ type: 'event', id: msg.id, event: ev });
      }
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
  let sessionState = { mode: 'workspace', limits: null };
  let snapshotValid = false;
  let cachedSnapshot = null;
  let activeExec = null;
  let restoring = null;

  function spawnInner() {
    if (innerBoot) return innerBoot;
    const worker = new Worker('./worker.js?role=engine');
    inner = worker;
    innerPending.clear();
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
          if (msg.id !== undefined && innerPending.has(msg.id)) {
            const p = innerPending.get(msg.id); innerPending.delete(msg.id);
            p.reject(new Error(msg.error));
          } else if (!booted) {
            reject(new Error(msg.error));
          }
          return;
        }
        if (msg.type === 'response' && innerPending.has(msg.id)) {
          const p = innerPending.get(msg.id); innerPending.delete(msg.id);
          p.resolve(msg.response);
        }
      };
      worker.onerror = (e) => {
        const err = new Error('engine worker error: ' + (e && e.message || e));
        if (!booted) reject(err);
        for (const [, p] of innerPending) p.reject(err);
        innerPending.clear();
      };
      worker.postMessage({ type: 'boot', wasmUrl });
    });
    return innerBoot;
  }

  async function ensureInner() {
    if (restoring) await restoring;
    if (innerBoot) {
      try { await innerBoot; } catch (_) { /* handled by respawn path */ }
    }
    if (!inner) return spawnInner();
    return innerBoot;
  }

  function innerRequest(msg) {
    return new Promise((resolve, reject) => {
      if (!inner) { reject(new Error('no engine worker')); return; }
      const id = ++innerSeq;
      innerPending.set(id, { resolve, reject });
      inner.postMessage(Object.assign({}, msg, { id }));
    });
  }

  function forwardResponse(id, response) {
    self.postMessage({ type: 'response', id, response });
    if (response && Array.isArray(response.events)) {
      for (const ev of response.events) self.postMessage({ type: 'event', id, event: ev });
    }
  }

  function invalidateSnapshot() {
    snapshotValid = false;
    cachedSnapshot = null;
  }

  function noteSessionMessage(msg) {
    if (msg.type === 'init') {
      if (typeof msg.mode === 'string') sessionState.mode = msg.mode;
      if (msg.limits) sessionState.limits = msg.limits;
      if (msg.fixtures) invalidateSnapshot();
    } else if (msg.type === 'restore' || msg.type === 'reset') {
      invalidateSnapshot();
    } else if (msg.type === 'fs.write') {
      invalidateSnapshot();
    }
  }

  async function freshInnerFromState() {
    innerBoot = null;
    inner = null;
    await spawnInner();
    const initMsg = { type: 'init', mode: sessionState.mode };
    if (sessionState.limits) initMsg.limits = sessionState.limits;
    await innerRequest(initMsg);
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
    if (activeExec) throw new Error('another exec is already active');
    await ensureInner();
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
      activeExec = null;
      invalidateSnapshot();
      self.postMessage({ type: 'fatal', id: active.id, error: String(e && e.message || e) });
    }
  }

  function handleInterrupt(msg) {
    if (!activeExec) {
      // No running command: deliver the normal cooperative interrupt message.
      (async () => {
        try {
          await ensureInner();
          const response = await innerRequest(msg);
          self.postMessage({ type: 'response', id: msg.id, response });
        } catch (e) {
          self.postMessage({ type: 'fatal', id: msg.id, error: String(e && e.message || e) });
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
        } catch (_) { /* command never started; no state change to restore */ }
      }
      // Kill the synchronous WASM execution immediately. The nested worker
      // cannot process messages while executing, so termination is the backstop.
      if (inner) {
        try { inner.terminate(); } catch (_) {}
      }
      inner = null;
      innerBoot = null;
      for (const [, p] of innerPending) p.reject(new Error('interrupted'));
      innerPending.clear();
      self.postMessage({
        type: 'response', id: msg.id,
        response: { ok: true, type: 'interrupted', killed: true, restored: false }
      });
      await respawnAndRestore(snapshot);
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
      self.postMessage({ type: 'fatal', id: active.id, error: String(e && e.message || e) });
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
        self.postMessage({ type: 'fatal', error: String(e && e.message || e) });
      }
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
        self.postMessage({ type: 'fatal', id: msg.id, error: String(e && e.message || e) });
      }
      return;
    }
    try {
      await ensureInner();
      noteSessionMessage(msg);
      const response = await innerRequest(msg);
      if (msg.type === 'snapshot' && response && response.ok) {
        cachedSnapshot = { base64: response.base64, hash: response.hash };
        snapshotValid = true;
      }
      forwardResponse(msg.id, response);
    } catch (e) {
      self.postMessage({ type: 'fatal', id: msg.id, error: String(e && e.message || e) });
    }
  };
}
