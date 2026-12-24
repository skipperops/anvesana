import { EngineSession } from '../lib/engine-session';
import { requireElement, startElapsedTicker } from '../lib/dom';
import {
  IndexedDbWorkspace,
  WORKSPACE_SCHEMA,
  acquireWriterLock,
  loadCommandHistory,
  parseImportJSON,
  saveCommandHistory,
  validateWorkspace,
  type ImportPreview,
  type WorkspaceData,
} from '../lib/persistence';
import {
  attachShell,
  mountTerminal,
  printExecEvent,
  printExecResponse,
  type ShellHandle,
} from '../lib/terminal-view';
import {
  STARTER_WORKSPACE,
  WorkspaceSync,
  readEngineWorkspace,
} from '../lib/workspace';

const root = document.querySelector<HTMLElement>('#terminal-root');
if (root) {
  const statusEl = requireElement<HTMLElement>('#terminal-status', root);
  const host = requireElement<HTMLElement>('#terminal-host', root);
  const stopButton = requireElement<HTMLButtonElement>('#terminal-stop', root);
  const resetButton = requireElement<HTMLButtonElement>('#reset-workspace', root);
  const exportButton = requireElement<HTMLButtonElement>('#export-workspace', root);
  const importButton = requireElement<HTMLButtonElement>('#import-workspace', root);
  const importFile = requireElement<HTMLInputElement>('#import-workspace-file', root);
  const previewEl = requireElement<HTMLElement>('#workspace-import-preview', root);
  const noticeEl = requireElement<HTMLElement>('#terminal-notice', root);

  const term = mountTerminal(host, 18);
  const workspace = new IndexedDbWorkspace();
  const workspaceSync = new WorkspaceSync('/work');
  let busy = false;
  let readOnly = false;
  let engineReady = false;
  let persistenceAvailable = true;
  let syncNoticeActive = false;
  let pendingImport: WorkspaceData | null = null;
  let writerLock: { release(): Promise<void> } | null = null;
  let shell: ShellHandle | null = null;
  let session: EngineSession | null = null;

  function syncButtons(): void {
    resetButton.disabled = busy || readOnly || !engineReady;
    stopButton.disabled = readOnly || !engineReady;
    importButton.disabled = busy || readOnly || !engineReady;
    exportButton.disabled = busy || !engineReady;
  }

  function setState(state: 'booting' | 'ready' | 'busy' | 'readonly' | 'error', label: string): void {
    root!.dataset.engineState = state;
    statusEl.textContent = label;
    syncButtons();
  }

  function showTerminalNotice(kind: 'success' | 'fail' | 'warning', text: string): void {
    noticeEl.hidden = false;
    noticeEl.className = `notice ${kind}`;
    noticeEl.textContent = text;
  }

  function showSyncFailure(error: unknown, duringStartup = false): void {
    const message = error instanceof Error ? error.message : String(error);
    syncNoticeActive = !duringStartup;
    showTerminalNotice(
      'warning',
      duringStartup
        ? `IndexedDB unavailable (${message}); workspace changes will not persist after reload.`
        : `Workspace save failed: ${message}. Changes stay in this tab and retry after the next command.`,
    );
  }

  function clearSyncNotice(): void {
    if (!syncNoticeActive) return;
    syncNoticeActive = false;
    if (readOnly) return;
    noticeEl.hidden = true;
    noticeEl.className = 'notice warning';
    noticeEl.replaceChildren();
  }

  function showBackupNotice(kind: 'success' | 'fail' | 'warning', text: string): void {
    previewEl.hidden = false;
    previewEl.className = `notice ${kind}`;
    previewEl.replaceChildren();
    previewEl.textContent = text;
  }

  function clearImportPreview(): void {
    pendingImport = null;
    importFile.value = '';
    previewEl.hidden = true;
    previewEl.replaceChildren();
  }

  function applyReadOnly(): void {
    if (!readOnly) return;
    shell?.setEnabled(false);
    showTerminalNotice(
      'warning',
      'Read-only: another tab currently owns the workspace writer lock. Close that tab, then reload this one.',
    );
    setState('readonly', 'read-only (another tab owns the workspace)');
    term.writeln('\x1b[33mRead-only: another tab is the workspace writer.\x1b[0m');
  }

  function setBusy(value: boolean, label = 'running…'): void {
    busy = value;
    if (readOnly) {
      syncButtons();
      return;
    }
    const healthy =
      !session || (session.currentState !== 'failed' && session.currentState !== 'terminated');
    shell?.setEnabled(!value && healthy);
    if (value) setState('busy', label);
    else if (healthy) setState('ready', 'ready');
    else setState('error', 'engine failed — reset workspace to restart');
  }

  async function primeWorkspaceSync(files: Record<string, string>): Promise<void> {
    if (!session) return;
    try {
      await workspaceSync.primeFromEngine(session.client, files);
    } catch (error) {
      workspaceSync.prime(files);
      const message = error instanceof Error ? error.message : String(error);
      term.writeln(
        '\x1b[33mWarning: could not index workspace metadata (' + message + '); next save will rescan.\x1b[0m',
      );
    }
  }

  async function runTerminalCommand(command: string): Promise<void> {
    if (busy || readOnly || !session) return;
    setBusy(true, 'running…');
    let streamedEvents = false;
    const stopTicker = startElapsedTicker((seconds) => {
      if (busy) statusEl.textContent = `running… ${seconds.toFixed(1)}s`;
    }, 100);
    try {
      const res = await session.exec(command, {
        onEvent: (event) => {
          streamedEvents = true;
          printExecEvent(term, event);
        },
      });
      if (!streamedEvents) printExecResponse(term, res);
      if (res.ok === false) {
        term.writeln('\x1b[31mERROR: ' + (res.error || 'command failed') + '\x1b[0m');
      } else if (persistenceAvailable) {
        try {
          await workspaceSync.sync(session.client, workspace);
          clearSyncNotice();
        } catch (error) {
          showSyncFailure(error);
          const message = error instanceof Error ? error.message : String(error);
          term.writeln('\x1b[33mWarning: workspace save failed: ' + message + '\x1b[0m');
        }
      }
    } catch (error) {
      term.writeln('\x1b[31mERROR: ' + (error instanceof Error ? error.message : String(error)) + '\x1b[0m');
    } finally {
      stopTicker();
      setBusy(false);
    }
  }

  async function interruptRunningCommand(): Promise<void> {
    if (!session) return;
    try {
      await session.interrupt();
    } catch (error) {
      term.writeln('\x1b[31mERROR: ' + (error instanceof Error ? error.message : String(error)) + '\x1b[0m');
    }
  }

  async function exportWorkspace(): Promise<void> {
    if (busy || !engineReady || !session) return;
    try {
      const files = await readEngineWorkspace(session.client);
      const data: WorkspaceData = { schema: WORKSPACE_SCHEMA, files };
      const blob = new Blob([JSON.stringify(data, null, 2)], { type: 'application/json' });
      const url = URL.createObjectURL(blob);
      const link = document.createElement('a');
      link.href = url;
      link.download = 'anvesana-workspace.json';
      link.click();
      window.setTimeout(() => URL.revokeObjectURL(url), 1000);
      clearImportPreview();
      showBackupNotice('success', `Exported ${Object.keys(files).length} file(s) from /work.`);
    } catch (error) {
      showBackupNotice('fail', 'Export failed: ' + (error instanceof Error ? error.message : String(error)));
    }
  }

  function renderImportPreview(preview: ImportPreview): void {
    previewEl.hidden = false;
    previewEl.className = 'notice warning';
    previewEl.replaceChildren();
    const text = document.createElement('div');
    text.textContent = `Import preview: ${preview.files} file(s), ${preview.bytes} bytes. This replaces the current workspace.`;
    const actions = document.createElement('div');
    actions.className = 'notice-actions';
    const confirm = document.createElement('button');
    confirm.type = 'button';
    confirm.id = 'confirm-workspace-import';
    confirm.className = 'primary';
    confirm.textContent = 'Confirm import';
    confirm.addEventListener('click', () => {
      void confirmImport();
    });
    const cancel = document.createElement('button');
    cancel.type = 'button';
    cancel.id = 'cancel-workspace-import';
    cancel.textContent = 'Cancel';
    cancel.addEventListener('click', () => {
      clearImportPreview();
      shell?.focus();
    });
    actions.append(confirm, cancel);
    previewEl.append(text, actions);
  }

  async function confirmImport(): Promise<void> {
    if (busy || readOnly || !session) return;
    const data = pendingImport;
    if (!data || !validateWorkspace(data).ok) {
      showBackupNotice('fail', 'Import rejected: invalid workspace data.');
      return;
    }
    const files = data.files;
    const count = Object.keys(files).length;
    clearImportPreview();
    setBusy(true, 'importing…');
    try {
      await workspace.replaceAll(files);
      await session.reinit({ mode: 'workspace', fixtures: files });
      await primeWorkspaceSync(files);
      shell?.resetScreen([`Imported ${count} file(s) into /work.`]);
      showBackupNotice('success', `Imported ${count} file(s). Workspace replaced.`);
    } catch (error) {
      showBackupNotice('fail', 'Import failed: ' + (error instanceof Error ? error.message : String(error)));
    } finally {
      setBusy(false);
      shell?.focus();
    }
  }

  shell = attachShell(term, host, {
    prompt: '$ ',
    history: loadCommandHistory(localStorage),
    onSubmit: runTerminalCommand,
    onInterrupt: interruptRunningCommand,
    onHistoryChange: (history) => {
      if (!saveCommandHistory(localStorage, history)) {
        showTerminalNotice('warning', 'Command history could not be saved to Local Storage.');
      }
    },
  });
  shell.setEnabled(false);
  syncButtons();

  stopButton.addEventListener('click', () => {
    void interruptRunningCommand();
  });

  resetButton.addEventListener('click', async () => {
    if (busy || readOnly || !session) return;
    if (!window.confirm('Reset the workspace to the starter files? This replaces your saved files in this browser.')) return;
    clearImportPreview();
    setBusy(true, 'resetting…');
    try {
      if (persistenceAvailable) {
        try {
          await workspace.replaceAll(STARTER_WORKSPACE);
        } catch (error) {
          persistenceAvailable = false;
          showSyncFailure(error, true);
        }
      }
      if (session.currentState === 'failed') {
        await session.restart({ mode: 'workspace', fixtures: STARTER_WORKSPACE });
      } else {
        await session.reinit({ mode: 'workspace', fixtures: STARTER_WORKSPACE });
      }
      await primeWorkspaceSync(STARTER_WORKSPACE);
      clearSyncNotice();
      shell?.resetScreen(['Workspace reset to starter files.']);
    } catch (error) {
      term.writeln('\x1b[31mERROR: ' + (error instanceof Error ? error.message : String(error)) + '\x1b[0m');
    } finally {
      setBusy(false);
      shell?.focus();
    }
  });

  exportButton.addEventListener('click', () => {
    void exportWorkspace();
  });

  importButton.addEventListener('click', () => {
    if (busy || readOnly || !engineReady) return;
    importFile.value = '';
    importFile.click();
  });

  importFile.addEventListener('change', async () => {
    const file = importFile.files?.[0];
    if (!file) return;
    try {
      const result = parseImportJSON(await file.text(), 'workspace');
      if (!result.ok) {
        pendingImport = null;
        showBackupNotice('fail', `Import rejected: ${result.error}`);
        importFile.value = '';
        return;
      }
      pendingImport = result.preview.data as WorkspaceData;
      renderImportPreview(result.preview);
    } catch (error) {
      pendingImport = null;
      showBackupNotice('fail', 'Import failed: ' + (error instanceof Error ? error.message : String(error)));
      importFile.value = '';
    }
  });

  window.addEventListener('pagehide', () => {
    if (writerLock) void writerLock.release();
    shell?.dispose();
    session?.dispose();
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
        persistenceAvailable = false;
        showSyncFailure(error, true);
        const message = error instanceof Error ? error.message : String(error);
        term.writeln(
          '\x1b[33mWarning: IndexedDB unavailable (' + message + '); using memory-only workspace.\x1b[0m',
        );
      }
      if (Object.keys(files).length === 0) {
        files = { ...STARTER_WORKSPACE };
        if (!readOnly && persistenceAvailable) {
          try {
            await workspace.replaceAll(files);
          } catch (error) {
            persistenceAvailable = false;
            showSyncFailure(error, true);
          }
        }
      }

      session = new EngineSession({
        init: { mode: 'workspace', fixtures: files },
        onState: (state, error) => {
          if (state !== 'failed') return;
          const message = error?.message || 'unknown error';
          setState('error', 'engine failed — reset workspace to restart');
          shell?.setEnabled(false);
          showTerminalNotice('fail', `Engine failed: ${message}. Reset workspace to restart.`);
          if (engineReady) term.writeln('\x1b[31mFATAL: ' + message + '\x1b[0m');
        },
      });
      const ready = await session.boot({ mode: 'workspace', fixtures: files });
      engineReady = true;
      await primeWorkspaceSync(files);
      syncButtons();
      term.writeln('\x1b[32mengine ready — workspace loaded\x1b[0m');
      if (!readOnly) {
        shell?.setEnabled(true);
        shell?.prompt();
        setState('ready', `ready (ABI ${ready.abi ?? '?'})`);
        shell?.focus();
      }
    } catch (error) {
      setState('error', 'engine failed to start');
      term.writeln('\x1b[31mFATAL: ' + (error instanceof Error ? error.message : String(error)) + '\x1b[0m');
    }
  })();
}
