/* Typed browser client for the Anvesana Engine Contract.
 * Runs the shared zero-import WASM engine inside a supervised Web Worker.
 * Workspace, challenge, and validator modes differ only in init configuration.
 */

export interface EngineResponse {
  ok?: boolean;
  type?: string;
  [key: string]: unknown;
}

export interface EngineClientOptions {
  workerUrl?: string;
  wasmUrl?: string;
  onEvent?: (event: unknown) => void;
}

export interface EngineInitOptions {
  mode: 'workspace' | 'challenge' | 'validator';
  fixtures?: Record<string, string>;
  limits?: Record<string, number>;
}

interface PendingRequest {
  resolve: (response: EngineResponse) => void;
  reject: (error: Error) => void;
}

export class EngineClient {
  private readonly worker: Worker;
  private readonly pending = new Map<number, PendingRequest>();
  private readonly onEvent?: (event: unknown) => void;
  private seq = 0;
  private terminated = false;
  readonly ready: Promise<{ abi?: number; supervised?: boolean }>;

  constructor(options: EngineClientOptions = {}) {
    const workerUrl = options.workerUrl ?? '/engine/worker.js';
    const wasmUrl = options.wasmUrl ?? '/engine/engine.wasm';
    this.onEvent = options.onEvent;
    this.worker = new Worker(workerUrl);
    let resolveReady!: (value: { abi?: number; supervised?: boolean }) => void;
    let rejectReady!: (error: Error) => void;
    this.ready = new Promise((resolve, reject) => {
      resolveReady = resolve;
      rejectReady = reject;
    });

    this.worker.onmessage = (event: MessageEvent) => {
      const msg = event.data || {};
      if (msg.type === 'ready') {
        resolveReady({ abi: msg.abi, supervised: msg.supervised });
        return;
      }
      if (msg.type === 'event') {
        this.onEvent?.(msg.event);
        return;
      }
      if (msg.type === 'fatal') {
        const error = new Error(String(msg.error || 'engine worker failed'));
        if (msg.id !== undefined && this.pending.has(msg.id)) {
          const pending = this.pending.get(msg.id)!;
          this.pending.delete(msg.id);
          pending.reject(error);
        } else if (msg.id === undefined) {
          rejectReady(error);
        }
        return;
      }
      if (msg.type === 'response' && msg.id !== undefined && this.pending.has(msg.id)) {
        const pending = this.pending.get(msg.id)!;
        this.pending.delete(msg.id);
        pending.resolve(msg.response as EngineResponse);
      }
    };
    this.worker.onerror = (event) => {
      rejectReady(new Error('engine worker error: ' + (event.message || 'unknown')));
    };
    this.worker.postMessage({ type: 'boot', wasmUrl });
  }

  async waitForReady(): Promise<{ abi?: number; supervised?: boolean }> {
    return this.ready;
  }

  request(message: Record<string, unknown>): Promise<EngineResponse> {
    if (this.terminated) return Promise.reject(new Error('engine session terminated'));
    return new Promise((resolve, reject) => {
      const id = ++this.seq;
      this.pending.set(id, { resolve, reject });
      this.worker.postMessage({ ...message, id });
    });
  }

  async init(options: EngineInitOptions): Promise<EngineResponse> {
    return this.request({ type: 'init', ...options });
  }

  async exec(cmdline: string, stdin = ''): Promise<EngineResponse> {
    return this.request({ type: 'exec', cmdline, ...(stdin ? { stdin } : {}) });
  }

  async interrupt(): Promise<EngineResponse> {
    return this.request({ type: 'interrupt' });
  }

  async reset(): Promise<EngineResponse> {
    return this.request({ type: 'reset' });
  }

  async snapshot(): Promise<EngineResponse> {
    return this.request({ type: 'snapshot' });
  }

  async restore(base64: string): Promise<EngineResponse> {
    return this.request({ type: 'restore', base64 });
  }

  async validate(
    challenge: unknown,
    command: string,
    visible: Record<string, string>,
    hidden: Record<string, string>,
  ): Promise<EngineResponse> {
    return this.request({ type: 'validate', challenge, command, visible, hidden });
  }

  async fsRead(path: string): Promise<EngineResponse> {
    return this.request({ type: 'fs.read', path });
  }

  async fsList(path: string): Promise<EngineResponse> {
    return this.request({ type: 'fs.list', path });
  }

  async fsWrite(path: string, content: string, append = false): Promise<EngineResponse> {
    return this.request({ type: 'fs.write', path, content, append });
  }

  async parse(cmdline: string): Promise<EngineResponse> {
    return this.request({ type: 'parse', cmdline });
  }

  terminate(): void {
    if (this.terminated) return;
    this.terminated = true;
    this.worker.terminate();
    for (const [, pending] of this.pending) pending.reject(new Error('engine session terminated'));
    this.pending.clear();
  }
}
