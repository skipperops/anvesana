import type { EngineEvent, ExecResponse } from './engine-client';
import { commandNeedsContinuation } from './shell-completeness';

export interface TerminalLike {
  write(data: string): void;
  writeln(data?: string): void;
  reset(): void;
  focus(): void;
  onData(handler: (data: string) => void): { dispose(): void };
  open(host: HTMLElement): void;
}

export function mountTerminal(host: HTMLElement, rows = 18): TerminalLike {
  const TerminalCtor = (window as unknown as {
    Terminal?: new (options: Record<string, unknown>) => TerminalLike;
  }).Terminal;
  if (typeof TerminalCtor !== 'function') {
    throw new Error('xterm.js did not load');
  }
  const term = new TerminalCtor({
    convertEol: true,
    fontSize: 13,
    cols: 100,
    rows,
    scrollback: 1000,
    cursorBlink: true,
    theme: {
      background: '#100f0d',
      foreground: '#f0ebe0',
      cursor: '#e3a455',
      selectionBackground: '#4a3a26',
    },
  });
  term.open(host);
  return term;
}

export interface ShellOptions {
  prompt?: string;
  continuationPrompt?: string;
  history?: readonly string[];
  onSubmit: (command: string) => Promise<void> | void;
  onInterrupt?: () => Promise<void> | void;
  onHistoryChange?: (history: readonly string[]) => void;
}

export interface ShellHandle {
  write(text: string): void;
  writeln(text?: string): void;
  prompt(): void;
  focus(): void;
  resetScreen(lines?: string[]): void;
  setEnabled(enabled: boolean): void;
  history(): string[];
  dispose(): void;
}

/**
 * Attach a line-editing shell to an xterm instance: local echo, cursor
 * movement, backspace/delete, history (arrow keys), Ctrl+C/U/K/W/L/A/E.
 * Commands are submitted on Enter and the prompt returns after the async
 * handler settles.
 */
export function attachShell(term: TerminalLike, host: HTMLElement, options: ShellOptions): ShellHandle {
  const promptText = options.prompt ?? '$ ';
  const continuationPromptText = options.continuationPrompt ?? '> ';
  let enabled = true;
  let running = false;
  let atPrompt = false;
  let buffer: string[] = [];
  let cursor = 0;
  let pendingLines: string[] = [];
  let pendingInput = '';
  let history: string[] = Array.from(options.history ?? [])
    .filter((item) => typeof item === 'string' && item.length > 0 && item.length <= 4096)
    .slice(-100);
  let historyIndex = history.length;
  let draft = '';
  let commandCount = 0;

  host.dataset.shellEnabled = 'true';
  host.dataset.shellState = 'idle';
  host.dataset.shellCommandCount = '0';
  host.dataset.shellContinuation = 'false';

  const writeln = (text = '') => term.writeln(text);
  const lineText = () => buffer.join('');
  const activePrompt = () => (pendingLines.length > 0 ? continuationPromptText : promptText);

  function redraw(): void {
    if (!atPrompt) return;
    term.write('\r\x1b[2K' + activePrompt() + buffer.join(''));
    const back = buffer.length - cursor;
    if (back > 0) term.write(`\x1b[${back}D`);
  }

  function startPrompt(): void {
    atPrompt = true;
    host.dataset.shellContinuation = pendingLines.length > 0 ? 'true' : 'false';
    term.write(activePrompt());
  }

  function prompt(): void {
    if (atPrompt) return;
    startPrompt();
  }

  function setLine(value: string): void {
    buffer = Array.from(value);
    cursor = buffer.length;
    redraw();
  }

  function insertText(text: string): void {
    const chars = Array.from(text);
    if (chars.length === 0) return;
    buffer.splice(cursor, 0, ...chars);
    cursor += chars.length;
    redraw();
  }

  function cancelLine(): void {
    term.write('^C\r\n');
    buffer = [];
    cursor = 0;
    pendingLines = [];
    pendingInput = '';
    historyIndex = history.length;
    draft = '';
    startPrompt();
  }

  async function runCommand(command: string): Promise<void> {
    running = true;
    commandCount += 1;
    host.dataset.shellCommandCount = String(commandCount);
    host.dataset.shellState = 'running';
    try {
      await options.onSubmit(command);
    } catch (error) {
      writeln('\x1b[31mERROR: ' + (error instanceof Error ? error.message : String(error)) + '\x1b[0m');
    } finally {
      running = false;
      if (!atPrompt) startPrompt();
      if (pendingInput.length > 0 && enabled) {
        const queued = pendingInput;
        pendingInput = '';
        processInput(queued);
      }
      if (!running) host.dataset.shellState = 'idle';
    }
  }

  /**
   * Accept the current line. Incomplete shell constructs switch to the
   * continuation prompt; complete commands are submitted to the engine.
   * Returns true when more input from the same chunk can be processed
   * immediately, or false when a command was submitted asynchronously.
   */
  function acceptLine(): boolean {
    if (!atPrompt || running) return false;
    const lines = [...pendingLines, lineText()];
    const combined = lines.join('\n');
    term.write('\r\n');
    buffer = [];
    cursor = 0;
    if (commandNeedsContinuation(combined)) {
      pendingLines = lines;
      startPrompt();
      return true;
    }
    pendingLines = [];
    atPrompt = false;
    const command = combined.trim();
    historyIndex = history.length;
    draft = '';
    if (!command) {
      startPrompt();
      return true;
    }
    if (!command.includes('\n')) {
      history.push(command);
      if (history.length > 100) history.shift();
      historyIndex = history.length;
      options.onHistoryChange?.(history.slice());
    }
    void runCommand(command);
    return false;
  }

  function historyUp(): void {
    if (history.length === 0) return;
    if (historyIndex === history.length) draft = lineText();
    if (historyIndex > 0) {
      historyIndex -= 1;
      setLine(history[historyIndex]);
    }
  }

  function historyDown(): void {
    if (historyIndex < history.length) {
      historyIndex += 1;
      setLine(historyIndex === history.length ? draft : history[historyIndex]);
    }
  }

  function moveCursor(delta: number): void {
    const next = cursor + delta;
    if (next < 0 || next > buffer.length) return;
    cursor = next;
    term.write(delta < 0 ? '\x1b[D' : '\x1b[C');
  }

  function deleteWordBefore(): void {
    let pos = cursor;
    while (pos > 0 && buffer[pos - 1] === ' ') pos -= 1;
    while (pos > 0 && buffer[pos - 1] !== ' ') pos -= 1;
    if (pos === cursor) return;
    buffer.splice(pos, cursor - pos);
    cursor = pos;
    redraw();
  }

  function processInput(data: string): void {
    let index = 0;
    while (index < data.length) {
      if (!enabled) return;
      if (running || !atPrompt) {
        if (pendingInput.length < 1_000_000) pendingInput += data.slice(index);
        return;
      }
      const char = data[index];
      if (char === '\r' || char === '\n') {
        index += 1;
        if (char === '\r' && data[index] === '\n') index += 1;
        const keepGoing = acceptLine();
        if (!keepGoing) {
          if (index < data.length && pendingInput.length < 1_000_000) {
            pendingInput += data.slice(index);
          }
          return;
        }
        continue;
      }
      if (char === '\x1b') {
        const match = data.slice(index).match(/^\x1b(?:\[[0-9;]*[~A-Za-z]|O[A-Za-z]|.)/);
        if (!match) {
          index += 1;
          continue;
        }
        const seq = match[0];
        index += seq.length;
        switch (seq) {
          case '\x1b[A':
          case '\x1bOA':
            historyUp();
            break;
          case '\x1b[B':
          case '\x1bOB':
            historyDown();
            break;
          case '\x1b[C':
          case '\x1bOC':
            moveCursor(1);
            break;
          case '\x1b[D':
          case '\x1bOD':
            moveCursor(-1);
            break;
          case '\x1b[3~':
            if (cursor < buffer.length) {
              buffer.splice(cursor, 1);
              redraw();
            }
            break;
          case '\x1b[H':
          case '\x1b[1~':
          case '\x1b[7~':
          case '\x1bOH':
            cursor = 0;
            redraw();
            break;
          case '\x1b[F':
          case '\x1b[4~':
          case '\x1b[8~':
          case '\x1bOF':
            cursor = buffer.length;
            redraw();
            break;
          default:
            break;
        }
        continue;
      }

      const codePoint = data.codePointAt(index) ?? 0;
      const ch = String.fromCodePoint(codePoint);
      index += ch.length;

      switch (ch) {
        case '\x7f':
        case '\x08':
          if (cursor > 0) {
            buffer.splice(cursor - 1, 1);
            cursor -= 1;
            redraw();
          }
          break;
        case '\x01':
          cursor = 0;
          redraw();
          break;
        case '\x05':
          cursor = buffer.length;
          redraw();
          break;
        case '\x0b':
          if (cursor < buffer.length) {
            buffer.splice(cursor);
            redraw();
          }
          break;
        case '\x15':
          buffer = [];
          cursor = 0;
          redraw();
          break;
        case '\x17':
          deleteWordBefore();
          break;
        case '\x0c':
          term.write('\x1b[2J\x1b[H');
          redraw();
          break;
        case '\t':
          break;
        default:
          if (codePoint >= 0x20 && codePoint !== 0x7f) insertText(ch);
      }
    }
  }

  function handleData(data: string): void {
    if (data === '\x03') {
      if (running) {
        pendingInput = '';
        term.write('^C\r\n');
        void options.onInterrupt?.();
        return;
      }
      if (!enabled || !atPrompt) return;
      cancelLine();
      host.dataset.shellState = 'idle';
      return;
    }
    if (!enabled) return;
    if (running || !atPrompt) {
      if (pendingInput.length < 1_000_000) pendingInput += data;
      return;
    }
    processInput(data);
  }

  function resetScreen(lines: string[] = []): void {
    buffer = [];
    cursor = 0;
    pendingLines = [];
    pendingInput = '';
    draft = '';
    historyIndex = history.length;
    atPrompt = false;
    term.reset();
    for (const line of lines) writeln(line);
    startPrompt();
  }

  function setEnabled(value: boolean): void {
    enabled = value;
    host.dataset.shellEnabled = value ? 'true' : 'false';
  }

  function focus(): void {
    term.focus();
  }

  const dataDisposable = term.onData(handleData);
  const focusOnPointer = () => {
    if (enabled) term.focus();
  };
  host.addEventListener('pointerdown', focusOnPointer);

  return {
    write: (text: string) => term.write(text),
    writeln,
    prompt,
    focus,
    resetScreen,
    setEnabled,
    history: () => history.slice(),
    dispose: () => {
      dataDisposable.dispose();
      host.removeEventListener('pointerdown', focusOnPointer);
    },
  };
}

export function printExecEvent(term: TerminalLike, event: EngineEvent | null | undefined): void {
  if (!event || typeof event !== 'object') return;
  if (event.type === 'stdout' && typeof event.data === 'string' && event.data.length > 0) {
    term.write(event.data.replace(/\n/g, '\r\n'));
    return;
  }
  if (event.type === 'stderr' && typeof event.data === 'string' && event.data.length > 0) {
    term.write('\x1b[31m' + event.data.replace(/\n/g, '\r\n') + '\x1b[0m');
    return;
  }
  if (event.type === 'limit-hit') {
    term.writeln('[limit-hit]');
    return;
  }
  if (event.type === 'exit' && typeof event.status === 'number' && event.status !== 0) {
    term.writeln('[exit ' + event.status + ']');
  }
}

export function printExecResponse(term: TerminalLike, res: ExecResponse): void {
  if (Array.isArray(res.events) && res.events.length > 0) {
    for (const event of res.events) printExecEvent(term, event);
    return;
  }
  if (res.stdout) term.write(String(res.stdout).replace(/\n/g, '\r\n'));
  if (res.stderr) term.write('\x1b[31m' + String(res.stderr).replace(/\n/g, '\r\n') + '\x1b[0m');
  if (res.limitHit) term.writeln('[limit-hit]');
  if (typeof res.exitStatus === 'number' && res.exitStatus !== 0) {
    term.writeln('[exit ' + res.exitStatus + ']');
  }
}
