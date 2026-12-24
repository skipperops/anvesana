import {
  EngineClient,
  type EngineClientOptions,
  type EngineInitOptions,
  type EngineState,
  type ExecResponse,
  type ReadyInfo,
  type RequestOptions,
  type ValidateResponse,
} from './engine-client';

export type LabSessionState = 'booting' | 'ready' | 'busy' | 'failed' | 'terminated';

export interface EngineSessionOptions extends EngineClientOptions {
  init: EngineInitOptions;
  onState?: (state: LabSessionState, error?: Error) => void;
}

interface ExclusiveOptions {
  allowFailed?: boolean;
  allowStarting?: boolean;
}

function toError(error: unknown): Error {
  return error instanceof Error ? error : new Error(String(error));
}

/**
 * Shared lifecycle wrapper around EngineClient used by both lab pages.
 *
 * Single-flight invariant: boot, exec, validate, reinit, reset, and restart are
 * mutually exclusive. Interrupt remains available while an exec is running.
 */
export class EngineSession {
  readonly client: EngineClient;
  private initOptions: EngineInitOptions;
  private state: LabSessionState = 'booting';
  private operation: string | null = null;
  private readonly onState?: (state: LabSessionState, error?: Error) => void;

  constructor(options: EngineSessionOptions) {
    this.initOptions = { ...options.init };
    this.onState = options.onState;
    const { init: _init, onState: _onState, ...clientOptions } = options;
    this.client = new EngineClient({
      ...clientOptions,
      onStateChange: (clientState: EngineState, error?: Error) => {
        if (clientState === 'failed') this.setState('failed', error);
        else if (clientState === 'terminated') this.setState('terminated', error);
      },
    });
  }

  get currentState(): LabSessionState {
    return this.state;
  }

  get activeOperation(): string | null {
    return this.operation;
  }

  get isBusy(): boolean {
    return this.operation !== null || this.state === 'busy';
  }

  private setState(state: LabSessionState, error?: Error): void {
    if (this.state === state) return;
    this.state = state;
    this.onState?.(state, error);
  }

  private async runExclusive<T>(
    operation: string,
    options: ExclusiveOptions,
    task: () => Promise<T>,
  ): Promise<T> {
    if (this.operation) {
      throw new Error(`another engine operation is already active: ${this.operation}`);
    }
    if (this.state === 'terminated') {
      throw new Error('engine session terminated');
    }
    if (this.state === 'failed' && !options.allowFailed) {
      throw new Error('engine session is not available; restart is required');
    }
    if (this.state === 'booting' && !options.allowStarting) {
      throw new Error('engine session is still starting');
    }
    this.operation = operation;
    try {
      return await task();
    } finally {
      this.operation = null;
    }
  }

  private assertReadyForWork(operation: string): void {
    if (this.operation) {
      throw new Error(`another engine operation is already active: ${this.operation}`);
    }
    if (this.state === 'failed' || this.state === 'terminated') {
      throw new Error('engine session is not available; restart is required');
    }
    if (this.state !== 'ready') {
      throw new Error(`engine session is not ready for ${operation}`);
    }
  }

  async boot(init?: EngineInitOptions): Promise<ReadyInfo> {
    if (init) this.initOptions = { ...init };
    return this.runExclusive('boot', { allowFailed: true, allowStarting: true }, async () => {
      this.setState('booting');
      try {
        const ready = await this.client.waitForReady();
        await this.client.init(this.initOptions);
        this.setState('ready');
        return ready;
      } catch (error) {
        const err = toError(error);
        this.setState('failed', err);
        throw err;
      }
    });
  }

  private markRequestError(error: unknown): Error {
    const err = toError(error);
    if (this.client.currentState === 'failed') this.setState('failed', err);
    else if (this.state === 'busy') this.setState('ready');
    return err;
  }

  async exec(cmdline: string, options: RequestOptions = {}): Promise<ExecResponse> {
    this.assertReadyForWork('exec');
    return this.runExclusive('exec', {}, async () => {
      this.setState('busy');
      try {
        const response = await this.client.exec(cmdline, '', options);
        if (this.state === 'busy') this.setState('ready');
        return response;
      } catch (error) {
        throw this.markRequestError(error);
      }
    });
  }

  async interrupt(): Promise<void> {
    if (this.state === 'terminated') throw new Error('engine session terminated');
    await this.client.interrupt();
  }

  async reinit(init: EngineInitOptions): Promise<void> {
    this.assertReadyForWork('reinit');
    return this.runExclusive('reinit', {}, async () => {
      this.setState('busy');
      try {
        this.initOptions = { ...init };
        await this.client.init(init);
        if (this.state === 'busy') this.setState('ready');
      } catch (error) {
        throw this.markRequestError(error);
      }
    });
  }

  async reset(init?: EngineInitOptions): Promise<void> {
    this.assertReadyForWork('reset');
    return this.runExclusive('reset', {}, async () => {
      this.setState('busy');
      try {
        await this.client.reset();
        if (init) this.initOptions = { ...init };
        await this.client.init(this.initOptions);
        if (this.state === 'busy') this.setState('ready');
      } catch (error) {
        throw this.markRequestError(error);
      }
    });
  }

  async restart(init?: EngineInitOptions): Promise<ReadyInfo> {
    if (init) this.initOptions = { ...init };
    return this.runExclusive('restart', { allowFailed: true, allowStarting: true }, async () => {
      this.setState('booting');
      try {
        const ready = await this.client.restart();
        await this.client.init(this.initOptions);
        this.setState('ready');
        return ready;
      } catch (error) {
        const err = toError(error);
        this.setState('failed', err);
        throw err;
      }
    });
  }

  async validate(
    challenge: unknown,
    command: string,
    visible: Record<string, string>,
    hidden: Record<string, string>,
  ): Promise<ValidateResponse> {
    this.assertReadyForWork('validate');
    return this.runExclusive('validate', {}, async () => {
      this.setState('busy');
      try {
        const response = await this.client.validate(challenge, command, visible, hidden);
        if (this.state === 'busy') this.setState('ready');
        return response;
      } catch (error) {
        throw this.markRequestError(error);
      }
    });
  }

  dispose(): void {
    this.client.terminate();
    this.setState('terminated');
  }
}
