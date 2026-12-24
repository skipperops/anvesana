/* Persistence and progress boundaries (plan section 4.10, D-6).
 * Progress: Local Storage, UI-written only, and only after a validated pass.
 * Workspace: IndexedDB through this bridge, workspace sessions only.
 * Challenge runtime: memory only. Exports are versioned, schema-validated,
 * size-limited, and path-safe on import with a preview.
 */
export const PROGRESS_SCHEMA = 'anvesana.progress.v1';
export const WORKSPACE_SCHEMA = 'anvesana.workspace.v1';
export const COMMAND_HISTORY_KEY = 'anvesana.command-history.v1';
export const MAX_IMPORT_BYTES = 2 * 1024 * 1024;
export const MAX_FILES = 2000;
export const MAX_HISTORY = 100;
const SAFE_PATH = /^[A-Za-z0-9._/-]+$/;

export interface ProgressRecord {
  passed?: boolean;
  classification?: string;
  lastStatus?: string;
}

export interface LessonRecord {
  completed?: boolean;
}

export interface ProgressData {
  schema: typeof PROGRESS_SCHEMA;
  challenges: Record<string, ProgressRecord>;
  lessons?: Record<string, LessonRecord>;
}

export interface WorkspaceData {
  schema: typeof WORKSPACE_SCHEMA;
  files: Record<string, string>;
}

export type ValidationResult = { ok: true; files?: number; bytes?: number } | { ok: false; error: string };

export function isSafePath(p: unknown): p is string {
  if (typeof p !== 'string' || p.length === 0 || p.length > 1024) return false;
  if (p.startsWith('/') || p.includes('\\') || p.includes('\0')) return false;
  if (!SAFE_PATH.test(p)) return false;
  const parts = p.split('/');
  if (parts.some((s) => s === '' || s === '.' || s === '..')) return false;
  return true;
}

export function validateProgress(obj: unknown): ValidationResult {
  if (!obj || typeof obj !== 'object' || Array.isArray(obj)) return { ok: false, error: 'not an object' };
  const data = obj as Partial<ProgressData>;
  if (data.schema !== PROGRESS_SCHEMA) return { ok: false, error: 'unsupported progress schema' };
  if (!data.challenges || typeof data.challenges !== 'object' || Array.isArray(data.challenges)) {
    return { ok: false, error: 'missing challenges' };
  }
  for (const [id, rec] of Object.entries(data.challenges)) {
    if (!isSafePath(id)) return { ok: false, error: 'unsafe challenge id' };
    if (!rec || typeof rec !== 'object' || Array.isArray(rec)) return { ok: false, error: 'bad challenge record' };
    if (rec.passed !== undefined && typeof rec.passed !== 'boolean') return { ok: false, error: 'bad passed flag' };
  }
  if (data.lessons !== undefined) {
    if (!data.lessons || typeof data.lessons !== 'object' || Array.isArray(data.lessons)) {
      return { ok: false, error: 'bad lessons map' };
    }
    for (const [id, rec] of Object.entries(data.lessons)) {
      if (!isSafePath(id)) return { ok: false, error: 'unsafe lesson id' };
      if (!rec || typeof rec !== 'object' || Array.isArray(rec)) return { ok: false, error: 'bad lesson record' };
      if (rec.completed !== undefined && typeof rec.completed !== 'boolean') {
        return { ok: false, error: 'bad completed flag' };
      }
    }
  }
  return { ok: true };
}

export function validateWorkspace(obj: unknown): ValidationResult {
  if (!obj || typeof obj !== 'object' || Array.isArray(obj)) return { ok: false, error: 'not an object' };
  const data = obj as Partial<WorkspaceData>;
  if (data.schema !== WORKSPACE_SCHEMA) return { ok: false, error: 'unsupported workspace schema' };
  if (!data.files || typeof data.files !== 'object' || Array.isArray(data.files)) {
    return { ok: false, error: 'missing files map' };
  }
  const names = Object.keys(data.files);
  if (names.length > MAX_FILES) return { ok: false, error: 'too many files' };
  let total = 0;
  for (const name of names) {
    if (!isSafePath(name)) return { ok: false, error: `unsafe path: ${name}` };
    const content = data.files[name];
    if (typeof content !== 'string') return { ok: false, error: `non-text file content: ${name}` };
    total += content.length;
    if (total > MAX_IMPORT_BYTES) return { ok: false, error: 'workspace import exceeds size limit' };
  }
  return { ok: true, files: names.length, bytes: total };
}

export interface ImportPreview {
  kind: 'workspace' | 'progress';
  schema: string;
  files: number;
  bytes: number;
  data: unknown;
}

export type ImportResult = { ok: true; preview: ImportPreview } | { ok: false; error: string };

export function parseImportJSON(text: unknown, kind: 'workspace' | 'progress'): ImportResult {
  if (typeof text !== 'string') return { ok: false, error: 'import must be text' };
  if (new TextEncoder().encode(text).length > MAX_IMPORT_BYTES) return { ok: false, error: 'import exceeds size limit' };
  let obj: unknown;
  try {
    obj = JSON.parse(text);
  } catch (e) {
    return { ok: false, error: `invalid JSON: ${(e as Error).message}` };
  }
  const result = kind === 'workspace' ? validateWorkspace(obj) : validateProgress(obj);
  if (!result.ok) return result;
  return {
    ok: true,
    preview: {
      kind,
      schema: (obj as { schema: string }).schema,
      files: result.files || 0,
      bytes: result.bytes || text.length,
      data: obj,
    },
  };
}

export interface StorageLike {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}

export function emptyProgress(): ProgressData {
  return { schema: PROGRESS_SCHEMA, challenges: {}, lessons: {} };
}

function normalizeProgress(data: ProgressData): ProgressData {
  return {
    schema: PROGRESS_SCHEMA,
    challenges: data.challenges || {},
    lessons: data.lessons || {},
  };
}

export function loadProgress(storage: StorageLike): ProgressData {
  try {
    const raw = storage.getItem(PROGRESS_SCHEMA);
    if (!raw) return emptyProgress();
    const parsed = JSON.parse(raw);
    return validateProgress(parsed).ok ? normalizeProgress(parsed as ProgressData) : emptyProgress();
  } catch {
    return emptyProgress();
  }
}

export function recordValidatedPass(
  storage: StorageLike,
  challengeId: string,
  validation: { status?: string } | null | undefined,
): boolean {
  if (!validation || validation.status !== 'pass') return false;
  if (!isSafePath(challengeId)) return false;
  const data = loadProgress(storage);
  data.challenges[challengeId] = {
    passed: true,
    classification: '',
    lastStatus: 'pass',
  };
  try {
    storage.setItem(PROGRESS_SCHEMA, JSON.stringify(data));
    return true;
  } catch {
    return false;
  }
}

export function recordLessonCompleted(
  storage: StorageLike,
  lessonId: string,
  completed = true,
): boolean {
  if (!isSafePath(lessonId)) return false;
  const data = loadProgress(storage);
  const lessons = { ...(data.lessons || {}) };
  if (completed) lessons[lessonId] = { completed: true };
  else delete lessons[lessonId];
  data.lessons = lessons;
  try {
    storage.setItem(PROGRESS_SCHEMA, JSON.stringify(data));
    return true;
  } catch {
    return false;
  }
}

export function exportProgress(storage: StorageLike): string {
  return JSON.stringify(loadProgress(storage), null, 2);
}

export function loadCommandHistory(storage: StorageLike, key = COMMAND_HISTORY_KEY): string[] {
  try {
    const raw = storage.getItem(key);
    if (!raw) return [];
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed
      .filter((item): item is string => typeof item === 'string' && item.length > 0 && item.length <= 4096)
      .slice(-MAX_HISTORY);
  } catch {
    return [];
  }
}

export function saveCommandHistory(
  storage: StorageLike,
  history: readonly string[],
  key = COMMAND_HISTORY_KEY,
): boolean {
  const clean = history
    .filter((item) => typeof item === 'string' && item.length > 0 && item.length <= 4096)
    .slice(-MAX_HISTORY);
  try {
    storage.setItem(key, JSON.stringify(clean));
    return true;
  } catch {
    return false;
  }
}

// Minimal IndexedDB workspace store. The challenge worker never receives this object.
export class IndexedDbWorkspace {
  dbName: string;
  db: IDBDatabase | null = null;

  constructor(dbName = 'anvesana-workspace') {
    this.dbName = dbName;
  }

  async open(): Promise<IDBDatabase> {
    if (this.db) return this.db;
    const idb = globalThis.indexedDB;
    if (!idb) throw new Error('IndexedDB unavailable');
    this.db = await new Promise<IDBDatabase>((resolve, reject) => {
      const req = idb.open(this.dbName, 1);
      req.onupgradeneeded = () => {
        if (!req.result.objectStoreNames.contains('files')) req.result.createObjectStore('files');
      };
      req.onsuccess = () => resolve(req.result);
      req.onerror = () => reject(req.error);
    });
    return this.db;
  }

  private async transaction<T>(mode: IDBTransactionMode, fn: (store: IDBObjectStore) => IDBRequest<T> | null): Promise<T | undefined> {
    const db = await this.open();
    return new Promise<T | undefined>((resolve, reject) => {
      const tx = db.transaction('files', mode);
      const store = tx.objectStore('files');
      const req = fn(store);
      tx.oncomplete = () => resolve(req ? req.result : undefined);
      tx.onerror = () => reject(tx.error);
      tx.onabort = () => reject(tx.error);
    });
  }

  async put(path: string, content: string): Promise<void> {
    if (!isSafePath(path)) throw new Error('unsafe path');
    if (typeof content !== 'string') throw new Error('workspace content must be text');
    await this.transaction('readwrite', (store) => store.put(content, path));
  }

  async get(path: string): Promise<string | undefined> {
    if (!isSafePath(path)) throw new Error('unsafe path');
    return this.transaction<string>('readonly', (store) => store.get(path));
  }

  async delete(path: string): Promise<void> {
    if (!isSafePath(path)) throw new Error('unsafe path');
    await this.transaction('readwrite', (store) => store.delete(path));
  }

  async list(): Promise<string[]> {
    const keys = await this.transaction<IDBValidKey[]>('readonly', (store) => store.getAllKeys());
    return (keys || []).map(String);
  }

  async clear(): Promise<void> {
    await this.transaction('readwrite', (store) => store.clear());
  }

  async replaceAll(files: Record<string, string>): Promise<void> {
    const entries = Object.entries(files);
    for (const [path, content] of entries) {
      if (!isSafePath(path)) throw new Error('unsafe path');
      if (typeof content !== 'string') throw new Error('workspace content must be text');
    }
    const db = await this.open();
    await new Promise<void>((resolve, reject) => {
      const tx = db.transaction('files', 'readwrite');
      const store = tx.objectStore('files');
      store.clear();
      for (const [path, content] of entries) store.put(content, path);
      tx.oncomplete = () => resolve();
      tx.onerror = () => reject(tx.error);
      tx.onabort = () => reject(tx.error);
    });
  }

  /** Apply a minimal put/delete changeset in one IndexedDB transaction. */
  async applyChanges(changes: {
    put?: Record<string, string>;
    remove?: readonly string[];
  }): Promise<{ written: number; deleted: number }> {
    const putEntries = Object.entries(changes.put || {});
    const removePaths = Array.from(changes.remove || []);
    for (const [path, content] of putEntries) {
      if (!isSafePath(path)) throw new Error('unsafe path');
      if (typeof content !== 'string') throw new Error('workspace content must be text');
    }
    for (const path of removePaths) {
      if (!isSafePath(path)) throw new Error('unsafe path');
    }
    if (putEntries.length === 0 && removePaths.length === 0) {
      return { written: 0, deleted: 0 };
    }
    const db = await this.open();
    await new Promise<void>((resolve, reject) => {
      const tx = db.transaction('files', 'readwrite');
      const store = tx.objectStore('files');
      for (const path of removePaths) store.delete(path);
      for (const [path, content] of putEntries) store.put(content, path);
      tx.oncomplete = () => resolve();
      tx.onerror = () => reject(tx.error);
      tx.onabort = () => reject(tx.error);
    });
    return { written: putEntries.length, deleted: removePaths.length };
  }

  async exportAll(): Promise<WorkspaceData> {
    const keys = await this.list();
    const files: Record<string, string> = {};
    for (const key of keys) files[key] = (await this.get(key)) ?? '';
    return { schema: WORKSPACE_SCHEMA, files };
  }
}

export interface WriterLock {
  acquired: boolean;
  release(): Promise<void>;
}

interface LockOwner {
  owner: string;
  ts: number;
}

// D-3 two-tab behavior: one writer tab holds an exclusive Web Lock; any other
// tab is read-only until the writer closes. A localStorage heartbeat fallback
// covers browsers without the Web Locks API.
function acquireWriterLockFallback(lockName: string): WriterLock {
  const storage = globalThis.localStorage;
  if (!storage) return { acquired: true, release: async () => {} };
  const key = 'anvesana.lock.' + lockName;
  const owner = Math.random().toString(36).slice(2) + ':' + Date.now();
  const read = (): LockOwner | null => {
    try {
      return JSON.parse(storage.getItem(key) || 'null');
    } catch {
      return null;
    }
  };
  const write = () => {
    try {
      storage.setItem(key, JSON.stringify({ owner, ts: Date.now() }));
    } catch {
      /* storage may be unavailable in private modes */
    }
  };
  const existing = read();
  if (existing && existing.owner !== owner && Date.now() - existing.ts < 5000) {
    return { acquired: false, release: async () => {} };
  }
  write();
  const timer = setInterval(write, 1500);
  const release = async () => {
    clearInterval(timer);
    const cur = read();
    if (cur && cur.owner === owner) {
      try {
        storage.removeItem(key);
      } catch {
        /* ignore */
      }
    }
  };
  if (typeof globalThis.addEventListener === 'function') globalThis.addEventListener('pagehide', release);
  return { acquired: true, release };
}

export async function acquireWriterLock(lockName = 'anvesana-workspace-writer'): Promise<WriterLock> {
  const locks = (globalThis.navigator as any)?.locks;
  if (!locks || typeof locks.request !== 'function') return acquireWriterLockFallback(lockName);
  return new Promise<WriterLock>((resolve) => {
    let releaseHolder: (() => void) | undefined;
    const held = new Promise<void>((r) => {
      releaseHolder = r;
    });
    locks
      .request(lockName, { ifAvailable: true }, (lock: unknown) => {
        if (!lock) {
          resolve({ acquired: false, release: async () => {} });
          return;
        }
        resolve({
          acquired: true,
          release: async () => {
            releaseHolder?.();
          },
        });
        return held;
      })
      .catch(() => resolve(acquireWriterLockFallback(lockName)));
  });
}
