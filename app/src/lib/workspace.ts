import type { EngineClient } from './engine-client';
import { IndexedDbWorkspace } from './persistence/workspace-store';

export const STARTER_WORKSPACE: Record<string, string> = {
  'README.txt': [
    'Welcome to the Anvesana Full Terminal.',
    'This workspace lives in your browser IndexedDB and is never sent to a server.',
    'Try: echo hello > notes.txt',
    'Then: cat notes.txt',
    '',
  ].join('\n'),
  'logs/app.log': [
    'INFO boot',
    'ERROR disk full',
    'WARN retry',
    'ERROR timeout',
    'INFO ready',
    '',
  ].join('\n'),
  'notes/example.txt': 'Practice files are isolated to this browser profile.\n',
};

export interface FileStamp {
  size: number;
  mtime: number;
}

export interface WorkspaceSyncStats {
  listed: number;
  read: number;
  written: number;
  deleted: number;
  unchanged: number;
}

export interface WorkspaceChangeWriter {
  applyChanges(changes: {
    put?: Record<string, string>;
    remove?: readonly string[];
  }): Promise<{ written: number; deleted: number }>;
}

function joinEnginePath(base: string, rel: string): string {
  return `${base.replace(/\/+$/, '')}/${rel}`;
}

/** Walk `/work` and collect file metadata without reading file contents. */
export async function listEngineWorkspace(
  client: EngineClient,
  base = '/work',
): Promise<Map<string, FileStamp>> {
  const files = new Map<string, FileStamp>();
  async function walk(dir: string, prefix: string): Promise<void> {
    const listing = await client.fsList(dir);
    if (listing.ok !== true || !Array.isArray(listing.entries)) {
      throw new Error(`workspace listing failed for ${dir}: ${listing.error || 'unknown error'}`);
    }
    for (const rawEntry of listing.entries) {
      const name = String(rawEntry.name ?? '');
      if (!name) continue;
      const kind = String(rawEntry.kind ?? '');
      const rel = prefix ? `${prefix}/${name}` : name;
      const abs = `${dir}/${name}`;
      if (kind === 'dir') {
        await walk(abs, rel);
      } else if (kind === 'file') {
        files.set(rel, {
          size: Number(rawEntry.size ?? 0),
          mtime: Number(rawEntry.mtime ?? 0),
        });
      }
    }
  }
  await walk(base, '');
  return files;
}

export async function readEngineWorkspace(
  client: EngineClient,
  base = '/work',
): Promise<Record<string, string>> {
  const listing = await listEngineWorkspace(client, base);
  const files: Record<string, string> = {};
  for (const rel of Array.from(listing.keys()).sort()) {
    const read = await client.fsRead(joinEnginePath(base, rel));
    if (read.ok !== true || typeof read.content !== 'string') {
      throw new Error(`workspace read failed for ${rel}: ${read.error || 'unknown error'}`);
    }
    files[rel] = read.content;
  }
  return files;
}

/**
 * Incremental workspace synchronizer.
 *
 * Read-only commands only pay for directory listings: unchanged size/mtime
 * entries are skipped without fsRead. Mutations read only changed files and
 * write a minimal put/delete changeset in one IndexedDB transaction. The cache
 * advances only after the transaction succeeds so a failed save is retried on
 * the next command.
 */
export class WorkspaceSync {
  private readonly base: string;
  private stamps = new Map<string, FileStamp>();
  private contents = new Map<string, string>();
  /** Last committed engine snapshot hash; catches same-size/same-mtime edits. */
  private fingerprint: string | null = null;

  constructor(base = '/work') {
    this.base = base;
  }

  prime(files: Record<string, string>): void {
    this.contents = new Map(Object.entries(files));
    this.stamps.clear();
    this.fingerprint = null;
  }

  /**
   * Establish a baseline by confirming that every IndexedDB file with a
   * matching byte length is byte-identical in the engine. A metadata-only
   * (size) match is not enough: a same-size mismatch at boot must stay
   * unstamped so the next sync reads and repairs IndexedDB.
   */
  async primeFromEngine(client: EngineClient, files: Record<string, string>): Promise<void> {
    this.contents = new Map(Object.entries(files));
    const listing = await listEngineWorkspace(client, this.base);
    const encoder = new TextEncoder();
    const stamps = new Map<string, FileStamp>();
    for (const [rel, meta] of listing) {
      const content = this.contents.get(rel);
      if (content === undefined || encoder.encode(content).length !== meta.size) continue;
      const response = await client.fsRead(joinEnginePath(this.base, rel));
      if (response.ok !== true || typeof response.content !== 'string') {
        throw new Error(`workspace read failed for ${rel}: ${response.error || 'unknown error'}`);
      }
      if (response.content === content) stamps.set(rel, meta);
    }
    this.stamps = stamps;
    this.fingerprint = await workspaceFingerprint(client);
  }

  reset(): void {
    this.stamps.clear();
    this.contents.clear();
    this.fingerprint = null;
  }

  async sync(client: EngineClient, workspace: WorkspaceChangeWriter): Promise<WorkspaceSyncStats> {
    const listing = await listEngineWorkspace(client, this.base);
    const currentFingerprint = await workspaceFingerprint(client);
    const metadataUnchanged =
      listing.size === this.stamps.size &&
      Array.from(listing.entries()).every(([rel, meta]) => {
        const previous = this.stamps.get(rel);
        return !!previous && previous.size === meta.size && previous.mtime === meta.mtime;
      });
    // The engine ticks mtime monotonically on every VFS mutation. The snapshot
    // hash is a second guard for the pathological case where metadata matches
    // but content changed anyway (same-size/same-mtime overwrite): in that
    // case re-read every file instead of trusting the cache.
    const fingerprintChanged = this.fingerprint !== null && this.fingerprint !== currentFingerprint;
    const forceReadAll = metadataUnchanged && fingerprintChanged;
    const put: Record<string, string> = {};
    let read = 0;
    let unchanged = 0;

    for (const [rel, meta] of listing) {
      const previousStamp = this.stamps.get(rel);
      const cached = this.contents.get(rel);
      let content: string;
      if (
        !forceReadAll &&
        cached !== undefined &&
        previousStamp &&
        previousStamp.size === meta.size &&
        previousStamp.mtime === meta.mtime
      ) {
        content = cached;
        unchanged += 1;
      } else {
        const response = await client.fsRead(joinEnginePath(this.base, rel));
        read += 1;
        if (response.ok !== true || typeof response.content !== 'string') {
          throw new Error(`workspace read failed for ${rel}: ${response.error || 'unknown error'}`);
        }
        content = response.content;
      }
      if (cached === undefined || cached !== content) put[rel] = content;
    }

    const remove: string[] = [];
    for (const rel of this.contents.keys()) {
      if (!listing.has(rel)) remove.push(rel);
    }

    let written = 0;
    let deleted = 0;
    if (Object.keys(put).length > 0 || remove.length > 0) {
      const result = await workspace.applyChanges({ put, remove });
      written = result.written;
      deleted = result.deleted;
    }

    // Commit cache only after IndexedDB accepted the changeset.
    const nextContents = new Map<string, string>();
    for (const [rel] of listing) nextContents.set(rel, put[rel] ?? this.contents.get(rel) ?? '');
    this.contents = nextContents;
    this.stamps = new Map(listing);
    this.fingerprint = currentFingerprint;

    return { listed: listing.size, read, written, deleted, unchanged };
  }
}

async function workspaceFingerprint(client: EngineClient): Promise<string> {
  const snapshot = await client.snapshot();
  if (snapshot.ok !== true || typeof snapshot.hash !== 'string' || snapshot.hash.length === 0) {
    throw new Error(`workspace fingerprint failed: ${snapshot.error || 'unknown error'}`);
  }
  return snapshot.hash;
}

export async function syncWorkspaceToIndexedDb(
  client: EngineClient,
  workspace: IndexedDbWorkspace,
): Promise<Record<string, string>> {
  const files = await readEngineWorkspace(client);
  await workspace.replaceAll(files);
  return files;
}

export async function loadPersistedWorkspace(workspace: IndexedDbWorkspace): Promise<Record<string, string>> {
  const exported = await workspace.exportAll();
  if (Object.keys(exported.files).length === 0) {
    await workspace.replaceAll(STARTER_WORKSPACE);
    return { ...STARTER_WORKSPACE };
  }
  return exported.files;
}
