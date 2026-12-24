import { EngineClient } from '../lib/engine-client';
import { IndexedDbWorkspace, acquireWriterLock } from '../lib/persistence';
import { attachShell, mountTerminal, printExecResponse, type ShellHandle } from '../lib/terminal-view';
import { STARTER_WORKSPACE, syncWorkspaceToIndexedDb } from '../lib/workspace';

const root = document.querySelector<HTMLElement>('#terminal-root');
if (root) {
  const statusEl = document.querySelector<HTMLElement>('#terminal-status')!;
  const host = document.querySelector<HTMLElement>('#terminal-host')!;
  const stopButton = document.querySelector<HTMLButtonElement>('#terminal-stop')!;
  const resetButton = document.querySelector<HTMLButtonElement>('#reset-workspace')!;
  const noticeEl = document.querySelector<HTMLElement>('#terminal-notice')!;

  const term = mountTerminal(host, 18);
  const client = new EngineClient();
  const workspace = new IndexedDbWorkspace();
  let busy = false;
  let readOnly = false;
  let writerLock: { release(): Promise<void> } | null = null;
  let shell: ShellHandle | null = null;

  function setState(state: 'booting' | 'ready' | 'busy' | 'readonly' | 'error', label: string): void {
    root!.dataset.engineState = state;
    statusEl.textContent = label;
  }

  function applyReadOnly(): void {
    if (!readOnly) return;
    resetButton.disabled = true;
    stopButton.disabled = true;
    shell?.setEnabled(false);
    noticeEl.hidden = false;
    noticeEl.textContent = 'Read-only: another tab currently owns the workspace writer lock. Close that tab, then reload this one.';
    setState('readonly', 'read-only (another tab owns the workspace)');
    term.writeln('\x1b[33mRead-only: another tab is the workspace writer.\x1b[0m');
  }

  function setBusy(value: boolean): void {
    busy = value;
    if (readOnly) return;
    resetButton.disabled = value;
    shell?.setEnabled(!value);
    if (value) setState('busy', 'running…');
    else setState('ready', 'ready');
  }

  async function runTerminalCommand(command: string): Promise<void> {
    if (busy || readOnly) return;
    setBusy(true);
    try {
      const res = await client.exec(command);
      printExecResponse(term, res);
      if (res.ok !== false) {
        await syncWorkspaceToIndexedDb(client, workspace);
      }
    } catch (error) {
      term.writeln('\x1b[31mERROR: ' + (error as Error).message + '\x1b[0m');
    } finally {
      setBusy(false);
    }
  }

  async function interruptRunningCommand(): Promise<void> {
    try {
      await client.interrupt();
    } catch (error) {
      term.writeln('\x1b[31mERROR: ' + (error as Error).message + '\x1b[0m');
    }
  }

  shell = attachShell(term, host, {
    prompt: '$ ',
    onSubmit: runTerminalCommand,
    onInterrupt: interruptRunningCommand,
  });
  shell.setEnabled(false);

  stopButton.addEventListener('click', () => {
    void interruptRunningCommand();
  });

  resetButton.addEventListener('click', async () => {
    if (busy || readOnly) return;
    if (!window.confirm('Reset the workspace to the starter files? This replaces your saved files in this browser.')) return;
    setBusy(true);
    try {
      await workspace.replaceAll(STARTER_WORKSPACE);
      await client.reset();
      await client.init({ mode: 'workspace', fixtures: STARTER_WORKSPACE });
      shell?.resetScreen(['Workspace reset to starter files.']);
    } catch (error) {
      term.writeln('\x1b[31mERROR: ' + (error as Error).message + '\x1b[0m');
    } finally {
      setBusy(false);
      shell?.focus();
    }
  });

  window.addEventListener('pagehide', () => {
    if (writerLock) void writerLock.release();
    shell?.dispose();
    client.terminate();
  });

  term.writeln('Anvesana Full Terminal');
  term.writeln('Workspace is stored locally in IndexedDB.');
  term.writeln('Type a command and press Enter. Use Up/Down for history.');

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
      term.writeln('\x1b[32mengine ready — workspace loaded\x1b[0m');
      if (!readOnly) {
        shell?.setEnabled(true);
        shell?.prompt();
        setState('ready', `ready (ABI ${ready.abi ?? '?'})`);
        shell?.focus();
      }
    } catch (error) {
      setState('error', 'engine failed to start');
      term.writeln('\x1b[31mFATAL: ' + (error as Error).message + '\x1b[0m');
    }
  })();
}
