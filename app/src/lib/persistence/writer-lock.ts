/* Single-writer coordination for the persistent workspace across tabs (D-3). */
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
