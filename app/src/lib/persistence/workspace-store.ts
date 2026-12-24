/* Workspace adapter: IndexedDB only, workspace sessions only. The challenge
 * worker never receives this object.
 */
import {
  WORKSPACE_SCHEMA,
  isSafePath,
  type WorkspaceData,
} from './validation';

export type { WorkspaceData } from './validation';
export { WORKSPACE_SCHEMA, validateWorkspace } from './validation';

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
