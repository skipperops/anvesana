import { EngineClient } from '../lib/engine-client';
import { IndexedDbWorkspace, acquireWriterLock } from '../lib/persistence';
import { mountTerminal, printExecResponse, writeCommand } from '../lib/terminal-view';
import { STARTER_WORKSPACE, syncWorkspaceToIndexedDb } from '../lib/workspace';

const root = document.querySelector<HTMLElement>('#terminal-root');
if (root) {
  const statusEl = document.querySelector<HTMLElement>('#terminal-status')!;
  const host = document.querySelector<HTMLElement>('#terminal-host')!;
  const form = document.querySelector<HTMLFormElement>('#terminal-form')!;
  const input = document.querySelector<HTMLInputElement>('#terminal-input')!;
  const runButton = document.querySelector<HTMLButtonElement>('#terminal-run')!;
  const stopButton = document.querySelector<HTMLButtonElement>('#terminal-stop')!;
  const resetButton = document.querySelector<HTMLButtonElement>('#reset-workspace')!;
  const noticeEl = document.querySelector<HTMLElement>('#terminal-notice')!;

  const term = mountTerminal(host, 18);
  const client = new EngineClient();
  const workspace = new IndexedDbWorkspace();
  const history: string[] = [];
  let historyIndex = 0;
  let busy = false;
  let readOnly = false;
  let writerLock: { release(): Promise<void> } | null = null;

  function setState(state: 'booting' | 'ready' | 'busy' | 'readonly' | 'error', label: string): void {
    root!.dataset.engineState = state;
    statusEl.textContent = label;
  }

  function applyReadOnly(): void {
    if (!readOnly) return;
    input.disabled = true;
    runButton.disabled = true;
    stopButton.disabled = true;
    resetButton.disabled = true;
    noticeEl.hidden = false;
    noticeEl.textContent = 'Read-only: another tab currently owns the workspace writer lock. Close that tab, then reload this one.';
    setState('readonly', 'read-only (another tab owns the workspace)');
    term.writeln('\x1b[33mRead-only: another tab is the workspace writer.\x1b[0m');
  }

  function setBusy(value: boolean): void {
    busy = value;
    if (readOnly) return;
    input.disabled = value;
    runButton.disabled = value;
    resetButton.disabled = value;
    if (value) setState('busy', 'running…');
    else setState('ready', 'ready');
  }

  form.addEventListener('submit', async (event) => {
    event.preventDefault();
    if (busy || readOnly) return;
    const command = input.value.trim();
    if (!command) return;
    setBusy(true);
    try {
      history.push(command);
      historyIndex = history.length;
      input.value = '';
      writeCommand(term, command);
      const res = await client.exec(command);
      printExecResponse(term, res);
      if (res.ok !== false) {
        await syncWorkspaceToIndexedDb(client, workspace);
      }
    } catch (error) {
      term.writeln('\x1b[31mERROR: ' + (error as Error).message + '\x1b[0m');
    } finally {
      setBusy(false);
      input.focus();
    }
  });

  stopButton.addEventListener('click', async () => {
    try {
      await client.interrupt();
    } catch (error) {
      term.writeln('\x1b[31mERROR: ' + (error as Error).message + '\x1b[0m');
    }
  });

  resetButton.addEventListener('click', async () => {
    if (busy || readOnly) return;
    if (!window.confirm('Reset the workspace to the starter files? This replaces your saved files in this browser.')) return;
    setBusy(true);
    try {
      await workspace.replaceAll(STARTER_WORKSPACE);
      await client.reset();
      await client.init({ mode: 'workspace', fixtures: STARTER_WORKSPACE });
      term.clear();
      term.writeln('Workspace reset to starter files.');
    } catch (error) {
      term.writeln('\x1b[31mERROR: ' + (error as Error).message + '\x1b[0m');
    } finally {
      setBusy(false);
      input.focus();
    }
  });

  input.addEventListener('keydown', (event) => {
    if (event.key === 'ArrowUp') {
      if (!history.length) return;
      event.preventDefault();
      historyIndex = Math.max(0, historyIndex - 1);
      input.value = history[historyIndex] || '';
    } else if (event.key === 'ArrowDown') {
      if (!history.length) return;
      event.preventDefault();
      historyIndex = Math.min(history.length, historyIndex + 1);
      input.value = history[historyIndex] || '';
    }
  });

  window.addEventListener('pagehide', () => {
    if (writerLock) void writerLock.release();
    client.terminate();
  });

  term.writeln('Anvesana Full Terminal');
  term.writeln('Workspace is stored locally in IndexedDB.');

  (async () => {
    try {
      const lock = await acquireWriterLock();
      readOnly = !lock.acquired;
      writerLock = lock;
      if (readOnly) {
        applyReadOnly();
      } else {
        setState('booting', 'Booting engine and workspace…');
      }

      let files: Record<string, string> = {};
      try {
        files = (await workspace.exportAll()).files;
      } catch (error) {
        term.writeln('\x1b[33mWarning: IndexedDB unavailable (' + (error as Error).message + '); using memory-only workspace.\x1b[0m');
      }
      if (Object.keys(files).length === 0) {
        files = { ...STARTER_WORKSPACE };
        if (!readOnly) {
          try {
            await workspace.replaceAll(files);
          } catch {
            /* memory-only fallback */
          }
        }
      }

      const ready = await client.waitForReady();
      await client.init({ mode: 'workspace', fixtures: files });
      if (!readOnly) setState('ready', `ready (ABI ${ready.abi ?? '?'})`);
      term.writeln('\x1b[32mengine ready — workspace loaded\x1b[0m');
      if (!readOnly) input.focus();
    } catch (error) {
      setState('error', 'engine failed to start');
      term.writeln('\x1b[31mFATAL: ' + (error as Error).message + '\x1b[0m');
    }
  })();
}
