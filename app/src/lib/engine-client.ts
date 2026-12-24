/* Typed browser client for the Anvesana Engine Contract.
 * Runs the shared zero-import WASM engine inside a supervised Web Worker.
 * Workspace, challenge, and validator modes differ only in init configuration.
 */
import { withBase } from './paths';

export type EngineState = 'booting' | 'ready' | 'failed' | 'terminated';

export interface EngineEvent {
  type: string;
  data?: string;
  status?: number;
  [key: string]: unknown;
}

export interface EngineResponse {
  ok?: boolean;
  type?: string;
  error?: string;
  [key: string]: unknown;
}

export interface ReadyResponse extends EngineResponse {
  ok?: boolean;
  type?: string;
  mode?: string;
  abi?: number;
  supervised?: boolean;
}

export interface ExecResponse extends EngineResponse {
  ok?: boolean;
  stdout?: string;
  stderr?: string;
  exitStatus?: number;
  limitHit?: boolean;
  interrupted?: boolean;
  restored?: boolean;
  mode?: string;
  events?: EngineEvent[];
  pipelineStats?: Record<string, unknown>;
  fsDiff?: unknown;
}

export interface InterruptResponse extends EngineResponse {
  killed?: boolean;
  restored?: boolean;
  type?: string;
}

export interface SnapshotResponse extends EngineResponse {
  ok?: boolean;
  hash?: string;
  size?: number;
  base64?: string;
}

export interface RestoreResponse extends EngineResponse {
  ok?: boolean;
  hash?: string;
}

export interface ValidationDetail {
  kind?: string;
  [key: string]: unknown;
}

export interface ValidateResponse extends EngineResponse {
  status?: 'pass' | 'fail' | string;
  classification?: string;
  hints?: string[];
  detail?: ValidationDetail;
}

export interface FsEntry {
  name: string;
  kind: string;
  size: number;
  mtime: number;
}

export interface FsListResponse extends EngineResponse {
  ok?: boolean;
  entries?: FsEntry[];
}

export interface FsReadResponse extends EngineResponse {
  ok?: boolean;
  content?: string;
}

export interface FsWriteResponse extends EngineResponse {
  ok?: boolean;
  hash?: string;
}

export interface ReadyInfo {
  abi?: number;
  supervised?: boolean;
}

export interface RequestOptions {
  timeoutMs?: number;
  onEvent?: (event: EngineEvent, id: number) => void;
}

export interface EngineClientOptions {
  workerUrl?: string;
  wasmUrl?: string;
  requestTimeoutMs?: number;
  /** Timeout for interrupt/restore recovery after an exec timeout. */
  recoveryTimeoutMs?: number;
  onEvent?: (event: EngineEvent, id?: number) => void;
  onStateChange?: (state: EngineState, error?: Error) => void;
}

export interface EngineInitOptions {
  mode: 'workspace' | 'challenge' | 'validator';
  fixtures?: Record<string, string>;
  limits?: Record<string, number>;
}

interface PendingRequest {
  resolve: (response: EngineResponse) => void;
  reject: (error: Error) => void;
  timer?: ReturnType<typeof setTimeout>;
  onEvent?: (event: EngineEvent, id: number) => void;
}

type TimeoutMode = 'recover-exec' | 'fail' | 'reject';

const DEFAULT_REQUEST_TIMEOUT_MS = 60_000;
const MIN_RECOVERY_TIMEOUT_MS = 5_000;

export class EngineClient {
  private worker: Worker | null = null;
  private readonly pending = new Map<number, PendingRequest>();
  private readonly workerUrl: string;
  private readonly wasmUrl: string;
  private readonly requestTimeoutMs: number;
  private readonly recoveryTimeoutMs: number;
  private readonly onEvent?: (event: EngineEvent, id?: number) => void;
  private readonly onStateChange?: (state: EngineState, error?: Error) => void;
  private seq = 0;
  private state: EngineState = 'booting';
  private terminated = false;
  private readyPromise!: Promise<ReadyInfo>;
  private readyReject?: (error: Error) => void;

  constructor(options: EngineClientOptions = {}) {
    this.workerUrl = options.workerUrl ?? withBase('/engine/worker.js');
    this.wasmUrl = options.wasmUrl ?? withBase('/engine/engine.wasm');
    this.requestTimeoutMs = options.requestTimeoutMs ?? DEFAULT_REQUEST_TIMEOUT_MS;
    this.recoveryTimeoutMs =
      options.recoveryTimeoutMs ??
      (this.requestTimeoutMs > 0
        ? Math.max(this.requestTimeoutMs, MIN_RECOVERY_TIMEOUT_MS)
        : MIN_RECOVERY_TIMEOUT_MS);
    this.onEvent = options.onEvent;
    this.onStateChange = options.onStateChange;
    this.readyPromise = this.spawnWorker();
    // Avoid unhandled rejections when the caller has not awaited readiness yet.
    this.readyPromise.catch(() => {});
  }

  get ready(): Promise<ReadyInfo> {
    return this.readyPromise;
  }

  get currentState(): EngineState {
    return this.state;
  }

  private setState(next: EngineState, error?: Error): void {
    if (this.state === next) return;
    this.state = next;
    this.onStateChange?.(next, error);
  }

  private clearPendingEntry(id: number): PendingRequest | undefined {
    const pending = this.pending.get(id);
    if (!pending) return undefined;
    if (pending.timer !== undefined) clearTimeout(pending.timer);
    this.pending.delete(id);
    return pending;
  }

  private rejectAllPending(error: Error): void {
    const entries = Array.from(this.pending.values());
    this.pending.clear();
    for (const pending of entries) {
      if (pending.timer !== undefined) clearTimeout(pending.timer);
      pending.reject(error);
    }
  }

  /** Hard-fail the client, stop the worker, and reject all pending work. */
  private failClient(error: Error): void {
    const worker = this.worker;
    this.worker = null;
    if (worker) {
      try {
        worker.terminate();
      } catch {
        /* already stopped */
      }
    }
    this.readyReject?.(error);
    this.readyReject = undefined;
    this.rejectAllPending(error);
    this.setState('failed', error);
  }

  private spawnWorker(): Promise<ReadyInfo> {
    if (this.worker) {
      try {
        this.worker.terminate();
      } catch {
        /* already stopped */
      }
      this.worker = null;
    }
    this.setState('booting');

    let worker: Worker;
    try {
      worker = new Worker(this.workerUrl);
    } catch (error) {
      const err = error instanceof Error ? error : new Error(String(error));
      this.setState('failed', err);
      return Promise.reject(err);
    }
    this.worker = worker;

    let resolveReady!: (value: ReadyInfo) => void;
    let rejectReady!: (error: Error) => void;
    let settled = false;
    const readyPromise = new Promise<ReadyInfo>((resolve, reject) => {
      resolveReady = resolve;
      rejectReady = reject;
    });
    this.readyReject = (error: Error) => {
      if (!settled) {
        settled = true;
        rejectReady(error);
      }
    };

    const failWorker = (error: Error) => {
      if (this.worker !== worker) return;
      this.failClient(error);
    };

    worker.onmessage = (event: MessageEvent) => {
      if (this.worker !== worker) return;
      const msg = (event.data || {}) as {
        type?: string;
        id?: number;
        abi?: number;
        supervised?: boolean;
        error?: string;
        event?: EngineEvent;
        response?: EngineResponse;
      };
      if (msg.type === 'ready') {
        if (!settled) {
          settled = true;
          this.readyReject = undefined;
          this.setState('ready');
          resolveReady({ abi: msg.abi, supervised: msg.supervised });
        }
        return;
      }
      if (msg.type === 'event') {
        const id = typeof msg.id === 'number' ? msg.id : undefined;
        const pending = id !== undefined ? this.pending.get(id) : undefined;
        if (!msg.event) return;
        if (pending?.onEvent && id !== undefined) pending.onEvent(msg.event, id);
        else this.onEvent?.(msg.event, id);
        return;
      }
      if (msg.type === 'fatal') {
        const error = new Error(String(msg.error || 'engine worker failed'));
        if (msg.id !== undefined && this.pending.has(msg.id)) {
          this.clearPendingEntry(msg.id)?.reject(error);
          return;
        }
        if (msg.id === undefined) {
          this.failClient(error);
        }
        return;
      }
      if (msg.type === 'response' && msg.id !== undefined) {
        const pending = this.clearPendingEntry(msg.id);
        if (pending && msg.response) pending.resolve(msg.response);
      }
    };
    worker.onerror = (event) => {
      failWorker(new Error('engine worker error: ' + (event.message || 'unknown')));
    };
    worker.onmessageerror = () => {
      failWorker(new Error('engine worker message error'));
    };
    worker.postMessage({ type: 'boot', wasmUrl: this.wasmUrl });
    return readyPromise;
  }

  async waitForReady(): Promise<ReadyInfo> {
    if (this.terminated) throw new Error('engine session terminated');
    return this.readyPromise;
  }

  async restart(): Promise<ReadyInfo> {
    if (this.terminated) throw new Error('engine session terminated');
    const error = new Error('engine restarting');
    this.readyReject?.(error);
    this.readyReject = undefined;
    this.rejectAllPending(error);
    this.worker?.terminate();
    this.worker = null;
    this.readyPromise = this.spawnWorker();
    this.readyPromise.catch(() => {});
    return this.waitForReady();
  }

  /**
   * Recover from a timed-out exec by asking the supervisor to kill the nested
   * engine, restore the pre-command snapshot, and acknowledge only after the
   * session is usable again. If recovery fails, the client is failed instead
   * of being left in a ready state over a still-running command.
   */
  private async recoverTimedOutExec(): Promise<void> {
    if (this.terminated || this.state === 'failed') {
      throw new Error('engine client is not available for timeout recovery');
    }
    try {
      const response = await this.dispatchRequest<InterruptResponse>(
        { type: 'interrupt' },
        { timeoutMs: this.recoveryTimeoutMs },
        'fail',
      );
      if (response && response.ok === false) {
        throw new Error(response.error || 'timeout interrupt recovery failed');
      }
    } catch (error) {
      const err = error instanceof Error ? error : new Error(String(error));
      // Never leave a ready client over an exec that may still be running:
      // if the supervisor cannot confirm interrupt/restore, fail the client.
      if (!this.terminated && this.currentState !== 'failed') this.failClient(err);
      throw err;
    }
  }

  private dispatchRequest<T extends EngineResponse = EngineResponse>(
    message: Record<string, unknown>,
    options: RequestOptions,
    timeoutMode: TimeoutMode,
  ): Promise<T> {
    if (this.terminated) return Promise.reject(new Error('engine session terminated'));
    if (this.state === 'failed') {
      return Promise.reject(new Error('engine is in a failed state; restart is required'));
    }
    const worker = this.worker;
    if (!worker) return Promise.reject(new Error('engine worker unavailable'));
    return new Promise<T>((resolve, reject) => {
      const id = ++this.seq;
      const timeoutMs = options.timeoutMs === undefined ? this.requestTimeoutMs : options.timeoutMs;
      const entry: PendingRequest = {
        resolve: (response) => resolve(response as T),
        reject,
        onEvent: options.onEvent,
      };
      if (timeoutMs > 0) {
        entry.timer = setTimeout(() => {
          if (this.pending.get(id) !== entry) return;
          this.clearPendingEntry(id);
          const timeoutError = new Error(`engine request timed out after ${timeoutMs}ms`);
          if (timeoutMode === 'recover-exec') {
            this.recoverTimedOutExec().then(
              () => reject(timeoutError),
              () => reject(timeoutError),
            );
          } else if (timeoutMode === 'fail') {
            this.failClient(timeoutError);
            reject(timeoutError);
          } else {
            reject(timeoutError);
          }
        }, timeoutMs);
      }
      this.pending.set(id, entry);
      try {
        worker.postMessage({ ...message, id });
      } catch (error) {
        this.clearPendingEntry(id);
        reject(error instanceof Error ? error : new Error(String(error)));
      }
    });
  }

  request<T extends EngineResponse = EngineResponse>(
    message: Record<string, unknown>,
    options: RequestOptions = {},
  ): Promise<T> {
    const timeoutMode: TimeoutMode = message.type === 'exec' ? 'recover-exec' : 'fail';
    return this.dispatchRequest<T>(message, options, timeoutMode);
  }

  init(options: EngineInitOptions): Promise<ReadyResponse> {
    return this.request<ReadyResponse>({ type: 'init', ...options });
  }

  exec(cmdline: string, stdin = '', options: RequestOptions = {}): Promise<ExecResponse> {
    return this.request<ExecResponse>(
      { type: 'exec', cmdline, ...(stdin ? { stdin } : {}) },
      options,
    );
  }

  interrupt(): Promise<InterruptResponse> {
    return this.request<InterruptResponse>({ type: 'interrupt' });
  }

  reset(): Promise<ReadyResponse> {
    return this.request<ReadyResponse>({ type: 'reset' });
  }

  snapshot(): Promise<SnapshotResponse> {
    return this.request<SnapshotResponse>({ type: 'snapshot' });
  }

  restore(base64: string): Promise<RestoreResponse> {
    return this.request<RestoreResponse>({ type: 'restore', base64 });
  }

  validate(
    challenge: unknown,
    command: string,
    visible: Record<string, string>,
    hidden: Record<string, string>,
  ): Promise<ValidateResponse> {
    return this.request<ValidateResponse>({ type: 'validate', challenge, command, visible, hidden });
  }

  fsRead(path: string): Promise<FsReadResponse> {
    return this.request<FsReadResponse>({ type: 'fs.read', path });
  }

  fsList(path: string): Promise<FsListResponse> {
    return this.request<FsListResponse>({ type: 'fs.list', path });
  }

  fsWrite(path: string, content: string, append = false): Promise<FsWriteResponse> {
    return this.request<FsWriteResponse>({ type: 'fs.write', path, content, append });
  }

  parse(cmdline: string): Promise<EngineResponse> {
    return this.request<EngineResponse>({ type: 'parse', cmdline });
  }

  terminate(): void {
    if (this.terminated) return;
    this.terminated = true;
    const error = new Error('engine session terminated');
    this.readyReject?.(error);
    this.readyReject = undefined;
    this.rejectAllPending(error);
    this.setState('terminated', error);
    if (this.worker) {
      try {
        this.worker.terminate();
      } catch {
        /* ignore */
      }
      this.worker = null;
    }
  }
}
