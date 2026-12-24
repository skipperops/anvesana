import { startElapsedTicker } from './dom';
import type { EngineInitOptions, ExecResponse, ReadyInfo } from './engine-client';
import { EngineSession, type EngineSessionOptions, type LabSessionState } from './engine-session';
import {
  attachShell,
  mountTerminal,
  printExecEvent,
  printExecResponse,
  type ShellHandle,
  type TerminalLike,
} from './terminal-view';

export interface CommandSettledInfo {
  command: string;
  response?: ExecResponse;
  error?: Error;
}

export interface LabStatusLabels {
  booting?: string;
  ready?: (abi?: number) => string;
  failed?: string;
  readonly?: string;
  busy?: (label: string) => string;
}

export interface LabRuntimeOptions {
  root: HTMLElement;
  statusEl: HTMLElement;
  terminalHost: HTMLElement;
  rows?: number;
  init: EngineInitOptions;
  prompt?: string;
  history?: readonly string[];
  status?: LabStatusLabels;
  onHistoryChange?: (history: readonly string[]) => void;
  onPhaseChange?: (phase: LabSessionState, context: { locked: boolean }) => void;
  /** Runs after engine init while the shell is still disabled (e.g. workspace priming). */
  onBooted?: (session: EngineSession, ready: ReadyInfo) => void | Promise<void>;
  /** Optional EngineSession client tuning (timeouts, URLs, state listeners). */
  sessionOptions?: Omit<EngineSessionOptions, 'init' | 'onState'>;
  onEngineFailure?: (error: Error) => void;
  onCommandStart?: (command: string) => void;
  onCommandResult?: (response: ExecResponse, command: string) => void | Promise<void>;
  onCommandSettled?: (info: CommandSettledInfo) => void | Promise<void>;
  onInterruptError?: (error: Error) => void;
}

function asError(value: unknown): Error {
  return value instanceof Error ? value : new Error(String(value));
}

/**
 * Shared lab controller for challenge and workspace pages: owns the engine
 * session, terminal/shell handle, busy/phase state, elapsed ticker, command
 * streaming, interrupt handling, and DOM state attributes. Pages only provide
 * their domain hooks (answer validation / workspace persistence and backups).
 */
export class LabRuntime {
  readonly session: EngineSession;
  readonly term: TerminalLike;
  readonly shell: ShellHandle;
  private readonly options: LabRuntimeOptions;
  private phaseValue: LabSessionState = 'booting';
  private operation: string | null = null;
  private locked = false;
  private lockedLabel: string;
  private busyLabel = '';
  private abi: number | undefined;
  private disposed = false;

  constructor(options: LabRuntimeOptions) {
    this.options = options;
    this.lockedLabel = options.status?.readonly ?? 'read-only';
    this.term = mountTerminal(options.terminalHost, options.rows ?? 16);
    this.session = new EngineSession({
      ...options.sessionOptions,
      init: options.init,
      onState: (state, error) => {
        if (state === 'failed') {
          const err = error ?? new Error('engine failed');
          if (this.phaseValue !== 'failed') {
            this.setPhase('failed');
            this.options.onEngineFailure?.(err);
          }
        } else if (state === 'terminated') {
          this.setPhase('terminated');
        }
      },
    });
    this.shell = attachShell(this.term, options.terminalHost, {
      prompt: options.prompt ?? '$ ',
      history: options.history,
      onSubmit: (command) => this.runCommand(command),
      onInterrupt: () => this.interrupt(),
      onHistoryChange: options.onHistoryChange,
    });
    this.shell.setEnabled(false);
    this.renderState();
  }

  get phase(): LabSessionState {
    return this.phaseValue;
  }

  get isBusy(): boolean {
    return this.phaseValue === 'busy' || this.operation !== null;
  }

  get isLocked(): boolean {
    return this.locked;
  }

  get currentAbi(): number | undefined {
    return this.abi;
  }

  private renderState(): void {
    const errorState = this.phaseValue === 'failed' || this.phaseValue === 'terminated';
    const domState = errorState ? 'error' : this.phaseValue;
    this.options.root.dataset.engineState = this.locked && !errorState ? 'readonly' : domState;

    if (errorState) {
      this.options.statusEl.textContent =
        this.options.status?.failed ?? 'engine failed — restart is required';
    } else if (this.locked) {
      this.options.statusEl.textContent = this.lockedLabel;
    } else if (this.phaseValue === 'booting') {
      this.options.statusEl.textContent = this.options.status?.booting ?? 'Booting engine…';
    } else if (this.phaseValue === 'busy') {
      this.options.statusEl.textContent = this.busyLabel;
    } else if (this.phaseValue === 'ready') {
      this.options.statusEl.textContent =
        this.options.status?.ready?.(this.abi) ?? `ready (ABI ${this.abi ?? '?'})`;
    } else {
      this.options.statusEl.textContent = this.phaseValue;
    }
  }

  private setPhase(phase: LabSessionState): void {
    this.phaseValue = phase;
    this.shell.setEnabled(phase === 'ready' && !this.locked && !this.disposed);
    this.renderState();
    this.options.onPhaseChange?.(phase, { locked: this.locked });
  }

  setLocked(locked: boolean, label?: string): void {
    this.locked = locked;
    if (label) this.lockedLabel = label;
    if (locked) this.shell.setEnabled(false);
    this.renderState();
    this.options.onPhaseChange?.(this.phaseValue, { locked: this.locked });
  }

  private printError(error: unknown, prefix = 'ERROR: '): void {
    const message = error instanceof Error ? error.message : String(error);
    this.term.writeln(`\x1b[31m${prefix}${message}\x1b[0m`);
  }

  private formatBusy(label: string): string {
    return this.options.status?.busy ? this.options.status.busy(label) : label;
  }

  private beginOperation(operation: string, busyLabel: string): void {
    if (this.operation) {
      throw new Error(`another lab operation is already active: ${this.operation}`);
    }
    this.operation = operation;
    this.busyLabel = this.formatBusy(busyLabel);
    this.setPhase('busy');
  }

  private endOperation(): void {
    this.operation = null;
    this.busyLabel = '';
    if (this.disposed) return;
    const sessionState = this.session.currentState;
    if (sessionState === 'failed' || sessionState === 'terminated') {
      this.setPhase(sessionState);
    } else {
      this.setPhase('ready');
    }
  }

  async boot(): Promise<ReadyInfo> {
    if (this.operation) throw new Error(`another lab operation is already active: ${this.operation}`);
    this.operation = 'boot';
    this.setPhase('booting');
    try {
      const ready = await this.session.boot();
      this.abi = ready.abi;
      await this.options.onBooted?.(this.session, ready);
      this.operation = null;
      this.setPhase('ready');
      if (!this.locked) {
        this.shell.setEnabled(true);
        this.shell.prompt();
      }
      return ready;
    } catch (error) {
      this.operation = null;
      this.setPhase('failed');
      throw asError(error);
    }
  }

  /**
   * Run a non-shell lab operation (validation, reset, import/export) under the
   * same single-flight/busy/elapsed state as terminal commands.
   */
  async runExclusive<T>(
    label: string,
    task: (session: EngineSession) => Promise<T>,
    options: { timed?: boolean } = {},
  ): Promise<T> {
    this.beginOperation(label, label);
    let stopTicker: (() => void) | null = null;
    if (options.timed) {
      stopTicker = startElapsedTicker((seconds) => {
        if (this.phaseValue === 'busy' && this.operation === label) {
          this.options.statusEl.textContent = this.formatBusy(`${label} ${seconds.toFixed(1)}s`);
        }
      }, 100);
    }
    try {
      return await task(this.session);
    } finally {
      stopTicker?.();
      this.endOperation();
    }
  }

  private async runCommand(command: string): Promise<void> {
    try {
      await this.runExclusive(
        'running…',
        async (session) => {
          this.options.onCommandStart?.(command);
          let response: ExecResponse;
          try {
            let streamedEvents = false;
            response = await session.exec(command, {
              onEvent: (event) => {
                streamedEvents = true;
                printExecEvent(this.term, event);
              },
            });
            if (!streamedEvents) printExecResponse(this.term, response);
            if (response.ok === false) {
              this.printError(response.error || 'command failed');
            }
          } catch (error) {
            const err = asError(error);
            this.printError(err);
            if (this.options.onCommandSettled) {
              try {
                await this.options.onCommandSettled({ command, error: err });
              } catch (hookError) {
                this.printError(hookError, 'ERROR: ');
              }
            }
            return;
          }

          if (this.options.onCommandResult) {
            try {
              await this.options.onCommandResult(response, command);
            } catch (error) {
              this.printError(error);
            }
          }
          if (this.options.onCommandSettled) {
            try {
              await this.options.onCommandSettled({ command, response });
            } catch (error) {
              this.printError(error);
            }
          }
        },
        { timed: true },
      );
    } catch (error) {
      this.printError(error);
    }
  }

  async interrupt(): Promise<void> {
    try {
      await this.session.interrupt();
    } catch (error) {
      const err = asError(error);
      if (this.options.onInterruptError) this.options.onInterruptError(err);
      else this.printError(err);
    }
  }

  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    this.shell.dispose();
    this.session.dispose();
  }
}
