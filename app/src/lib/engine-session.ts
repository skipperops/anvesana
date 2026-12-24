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

function toError(error: unknown): Error {
  return error instanceof Error ? error : new Error(String(error));
}

/** Shared lifecycle wrapper around EngineClient used by both lab pages. */
export class EngineSession {
  readonly client: EngineClient;
  private initOptions: EngineInitOptions;
  private state: LabSessionState = 'booting';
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

  private setState(state: LabSessionState, error?: Error): void {
    if (this.state === state) return;
    this.state = state;
    this.onState?.(state, error);
  }

  async boot(init?: EngineInitOptions): Promise<ReadyInfo> {
    if (init) this.initOptions = { ...init };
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
  }

  private markRequestError(error: unknown): Error {
    const err = toError(error);
    if (this.client.currentState === 'failed') this.setState('failed', err);
    else if (this.state === 'busy') this.setState('ready');
    return err;
  }

  async exec(cmdline: string, options: RequestOptions = {}): Promise<ExecResponse> {
    if (this.state === 'failed' || this.state === 'terminated') {
      throw new Error('engine session is not available; restart is required');
    }
    this.setState('busy');
    try {
      const response = await this.client.exec(cmdline, '', options);
      if (this.state === 'busy') this.setState('ready');
      return response;
    } catch (error) {
      throw this.markRequestError(error);
    }
  }

  async interrupt(): Promise<void> {
    await this.client.interrupt();
  }

  async reinit(init: EngineInitOptions): Promise<void> {
    if (this.state === 'failed' || this.state === 'terminated') {
      throw new Error('engine session is not available; restart is required');
    }
    this.setState('busy');
    try {
      this.initOptions = { ...init };
      await this.client.init(init);
      if (this.state === 'busy') this.setState('ready');
    } catch (error) {
      throw this.markRequestError(error);
    }
  }

  async reset(init?: EngineInitOptions): Promise<void> {
    if (this.state === 'failed' || this.state === 'terminated') {
      throw new Error('engine session is not available; restart is required');
    }
    this.setState('busy');
    try {
      await this.client.reset();
      if (init) this.initOptions = { ...init };
      await this.client.init(this.initOptions);
      if (this.state === 'busy') this.setState('ready');
    } catch (error) {
      throw this.markRequestError(error);
    }
  }

  async restart(init?: EngineInitOptions): Promise<ReadyInfo> {
    if (init) this.initOptions = { ...init };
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
  }

  async validate(
    challenge: unknown,
    command: string,
    visible: Record<string, string>,
    hidden: Record<string, string>,
  ): Promise<ValidateResponse> {
    if (this.state === 'failed' || this.state === 'terminated') {
      throw new Error('engine session is not available; restart is required');
    }
    this.setState('busy');
    try {
      const response = await this.client.validate(challenge, command, visible, hidden);
      if (this.state === 'busy') this.setState('ready');
      return response;
    } catch (error) {
      throw this.markRequestError(error);
    }
  }

  dispose(): void {
    this.client.terminate();
    this.setState('terminated');
  }
}
