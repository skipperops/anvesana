/* Persistence and progress boundaries (T20, plan section 4.10).
 * Progress: Local Storage, UI-written only. Workspace: IndexedDB via this bridge,
 * workspace sessions only. Challenge runtime: memory only. Exports are versioned,
 * schema-validated, size-limited, and path-safe on import with a preview.
 */
(function (root, factory) {
  if (typeof module === 'object' && module.exports) module.exports = factory(typeof globalThis !== 'undefined' ? globalThis : root);
  else root.AnvesanaPersistence = factory(root);
})(typeof self !== 'undefined' ? self : this, function (root) {
  'use strict';

  const PROGRESS_SCHEMA = 'anvesana.progress.v1';
  const WORKSPACE_SCHEMA = 'anvesana.workspace.v1';
  const MAX_IMPORT_BYTES = 2 * 1024 * 1024;
  const MAX_FILES = 2000;
  const SAFE_PATH = /^[A-Za-z0-9._/-]+$/;

  function isSafePath(p) {
    if (typeof p !== 'string' || p.length === 0 || p.length > 1024) return false;
    if (p.startsWith('/') || p.includes('\\') || p.includes('\0')) return false;
    if (!SAFE_PATH.test(p)) return false;
    const parts = p.split('/');
    if (parts.some(s => s === '' || s === '.' || s === '..')) return false;
    return true;
  }

  function validateProgress(obj) {
    if (!obj || typeof obj !== 'object' || Array.isArray(obj)) return { ok: false, error: 'not an object' };
    if (obj.schema !== PROGRESS_SCHEMA) return { ok: false, error: 'unsupported progress schema' };
    if (!obj.challenges || typeof obj.challenges !== 'object') return { ok: false, error: 'missing challenges' };
    for (const [id, rec] of Object.entries(obj.challenges)) {
      if (!isSafePath(id.replace(/^[A-Za-z0-9._-]+$/, x => x))) return { ok: false, error: 'unsafe challenge id' };
      if (!rec || typeof rec !== 'object') return { ok: false, error: 'bad challenge record' };
      if (rec.passed !== undefined && typeof rec.passed !== 'boolean') return { ok: false, error: 'bad passed flag' };
    }
    return { ok: true };
  }

  function validateWorkspace(obj) {
    if (!obj || typeof obj !== 'object' || Array.isArray(obj)) return { ok: false, error: 'not an object' };
    if (obj.schema !== WORKSPACE_SCHEMA) return { ok: false, error: 'unsupported workspace schema' };
    if (!obj.files || typeof obj.files !== 'object' || Array.isArray(obj.files)) return { ok: false, error: 'missing files map' };
    const names = Object.keys(obj.files);
    if (names.length > MAX_FILES) return { ok: false, error: 'too many files' };
    let total = 0;
    for (const name of names) {
      if (!isSafePath(name)) return { ok: false, error: `unsafe path: ${name}` };
      const content = obj.files[name];
      if (typeof content !== 'string') return { ok: false, error: `non-text file content: ${name}` };
      total += content.length;
      if (total > MAX_IMPORT_BYTES) return { ok: false, error: 'workspace import exceeds size limit' };
    }
    return { ok: true, files: names.length, bytes: total };
  }

  function parseImportJSON(text, kind) {
    if (typeof text !== 'string') return { ok: false, error: 'import must be text' };
    if (new TextEncoder().encode(text).length > MAX_IMPORT_BYTES) return { ok: false, error: 'import exceeds size limit' };
    let obj;
    try { obj = JSON.parse(text); } catch (e) { return { ok: false, error: `invalid JSON: ${e.message}` }; }
    const result = kind === 'workspace' ? validateWorkspace(obj) : validateProgress(obj);
    if (!result.ok) return result;
    return { ok: true, preview: { kind, schema: obj.schema, files: result.files || 0, bytes: result.bytes || text.length, data: obj } };
  }

  function loadProgress(storage) {
    try {
      const raw = storage.getItem('anvesana.progress.v1');
      if (!raw) return { schema: PROGRESS_SCHEMA, challenges: {} };
      const parsed = JSON.parse(raw);
      return validateProgress(parsed).ok ? parsed : { schema: PROGRESS_SCHEMA, challenges: {} };
    } catch (_) { return { schema: PROGRESS_SCHEMA, challenges: {} }; }
  }

  function recordValidatedPass(storage, challengeId, validation) {
    if (!validation || validation.status !== 'pass') return false;
    const data = loadProgress(storage);
    data.challenges[challengeId] = {
      passed: true,
      classification: '',
      lastStatus: 'pass'
    };
    try { storage.setItem('anvesana.progress.v1', JSON.stringify(data)); return true; }
    catch (_) { return false; }
  }

  function exportProgress(storage) { return JSON.stringify(loadProgress(storage), null, 2); }

  // Minimal IndexedDB workspace store. The challenge worker never receives this object.
  class IndexedDbWorkspace {
    constructor(dbName) {
      this.dbName = dbName || 'anvesana-workspace';
      this.db = null;
    }
    async open() {
      if (this.db) return this.db;
      const idb = root.indexedDB;
      if (!idb) throw new Error('IndexedDB unavailable');
      this.db = await new Promise((resolve, reject) => {
        const req = idb.open(this.dbName, 1);
        req.onupgradeneeded = () => {
          if (!req.result.objectStoreNames.contains('files')) req.result.createObjectStore('files');
        };
        req.onsuccess = () => resolve(req.result);
        req.onerror = () => reject(req.error);
      });
      return this.db;
    }
    async _tx(mode, fn) {
      const db = await this.open();
      return new Promise((resolve, reject) => {
        const tx = db.transaction('files', mode);
        const store = tx.objectStore('files');
        const req = fn(store);
        tx.oncomplete = () => resolve(req ? req.result : undefined);
        tx.onerror = () => reject(tx.error);
        tx.onabort = () => reject(tx.error);
      });
    }
    async put(path, content) {
      if (!isSafePath(path)) throw new Error('unsafe path');
      return this._tx('readwrite', store => store.put(content, path));
    }
    async get(path) {
      if (!isSafePath(path)) throw new Error('unsafe path');
      return this._tx('readonly', store => store.get(path));
    }
    async list() {
      return this._tx('readonly', store => store.getAllKeys());
    }
    async clear() { return this._tx('readwrite', store => store.clear()); }
    async exportAll() {
      const keys = await this.list();
      const files = {};
      for (const k of keys) files[k] = await this.get(k);
      return { schema: WORKSPACE_SCHEMA, files };
    }
  }

  // D-3 two-tab behavior: one writer tab holds an exclusive Web Lock; any other
  // tab is read-only until the writer closes. A localStorage heartbeat fallback
  // covers browsers without the Web Locks API.
  function acquireWriterLockFallback(lockName) {
    const storage = root.localStorage;
    if (!storage) return { acquired: true, release: async () => {} };
    const key = 'anvesana.lock.' + lockName;
    const owner = Math.random().toString(36).slice(2) + ':' + Date.now();
    const read = () => { try { return JSON.parse(storage.getItem(key) || 'null'); } catch (_) { return null; } };
    const write = () => { try { storage.setItem(key, JSON.stringify({ owner, ts: Date.now() })); } catch (_) {} };
    const existing = read();
    if (existing && existing.owner !== owner && Date.now() - existing.ts < 5000) {
      return { acquired: false, release: async () => {} };
    }
    write();
    const timer = setInterval(write, 1500);
    const release = async () => {
      clearInterval(timer);
      const cur = read();
      if (cur && cur.owner === owner) { try { storage.removeItem(key); } catch (_) {} }
    };
    if (root.addEventListener) root.addEventListener('pagehide', release);
    return { acquired: true, release };
  }

  async function acquireWriterLock(lockName) {
    const name = lockName || 'anvesana-workspace-writer';
    const locks = root.navigator && root.navigator.locks;
    if (!locks || typeof locks.request !== 'function') return acquireWriterLockFallback(name);
    return new Promise((resolve) => {
      let releaseHolder;
      const held = new Promise(r => { releaseHolder = r; });
      locks.request(name, { ifAvailable: true }, (lock) => {
        if (!lock) {
          resolve({ acquired: false, release: async () => {} });
          return;
        }
        resolve({ acquired: true, release: async () => { releaseHolder(); } });
        return held;
      }).catch(() => resolve(acquireWriterLockFallback(name)));
    });
  }

  return {
    PROGRESS_SCHEMA, WORKSPACE_SCHEMA, MAX_IMPORT_BYTES, MAX_FILES,
    isSafePath, validateProgress, validateWorkspace, parseImportJSON,
    loadProgress, recordValidatedPass, exportProgress, IndexedDbWorkspace,
    acquireWriterLock
  };
});
