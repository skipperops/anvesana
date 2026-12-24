import { LabRuntime } from '../lib/lab-runtime';
import { requireElement } from '../lib/dom';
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
import { STARTER_WORKSPACE, WorkspaceSync, readEngineWorkspace } from '../lib/workspace';
import type { EngineSession } from '../lib/engine-session';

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

  const workspace = new IndexedDbWorkspace();
  const workspaceSync = new WorkspaceSync('/work');
  let runtime: LabRuntime | null = null;
  let readOnly = false;
  let bootCompleted = false;
  let persistenceAvailable = true;
  let syncNoticeActive = false;
  let pendingImport: WorkspaceData | null = null;
  let writerLock: { release(): Promise<void> } | null = null;

  for (const button of [resetButton, stopButton, importButton, exportButton]) button.disabled = true;

  function syncButtons(): void {
    const phase = runtime?.phase ?? 'booting';
    const busy = runtime?.isBusy ?? true;
    const ready = phase === 'ready';
    const unavailable = phase === 'terminated';
    resetButton.disabled = busy || readOnly || phase === 'booting' || unavailable;
    stopButton.disabled = readOnly || !ready;
    importButton.disabled = busy || readOnly || !ready;
    exportButton.disabled = busy || !ready;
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

  async function primeWorkspaceSync(session: EngineSession, files: Record<string, string>): Promise<void> {
    try {
      await workspaceSync.primeFromEngine(session.client, files);
    } catch (error) {
      workspaceSync.prime(files);
      const message = error instanceof Error ? error.message : String(error);
      runtime?.term.writeln(
        '\x1b[33mWarning: could not index workspace metadata (' + message + '); next save will rescan.\x1b[0m',
      );
    }
  }

  /** Persist engine workspace changes after every settled command, including failed/timeout paths. */
  async function syncWorkspaceAfterCommand(): Promise<void> {
    if (!persistenceAvailable || !runtime) return;
    const session = runtime.session;
    if (session.currentState === 'failed' || session.currentState === 'terminated') return;
    try {
      await workspaceSync.sync(session.client, workspace);
      clearSyncNotice();
    } catch (error) {
      showSyncFailure(error);
      const message = error instanceof Error ? error.message : String(error);
      runtime.term.writeln('\x1b[33mWarning: workspace save failed: ' + message + '\x1b[0m');
    }
  }

  async function exportWorkspace(): Promise<void> {
    if (!runtime || runtime.isLocked || runtime.isBusy || runtime.phase !== 'ready') return;
    try {
      const files = await runtime.runExclusive('exporting…', (session) =>
        readEngineWorkspace(session.client),
      );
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
    } finally {
      runtime?.shell.focus();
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
      runtime?.shell.focus();
    });
    actions.append(confirm, cancel);
    previewEl.append(text, actions);
  }

  async function confirmImport(): Promise<void> {
    if (!runtime || readOnly || runtime.isBusy || runtime.phase !== 'ready') return;
    const data = pendingImport;
    if (!data || !validateWorkspace(data).ok) {
      showBackupNotice('fail', 'Import rejected: invalid workspace data.');
      return;
    }
    const files = data.files;
    const count = Object.keys(files).length;
    clearImportPreview();
    try {
      await runtime.runExclusive('importing…', async (session) => {
        await workspace.replaceAll(files);
        await session.reinit({ mode: 'workspace', fixtures: files });
        await primeWorkspaceSync(session, files);
      });
      runtime.shell.resetScreen([`Imported ${count} file(s) into /work.`]);
      showBackupNotice('success', `Imported ${count} file(s). Workspace replaced.`);
    } catch (error) {
      showBackupNotice('fail', 'Import failed: ' + (error instanceof Error ? error.message : String(error)));
    } finally {
      runtime?.shell.focus();
    }
  }

  async function resetWorkspace(): Promise<void> {
    if (!runtime || readOnly || runtime.isBusy || runtime.phase === 'booting' || runtime.phase === 'terminated') return;
    if (!window.confirm('Reset the workspace to the starter files? This replaces your saved files in this browser.')) return;
    clearImportPreview();
    try {
      await runtime.runExclusive('resetting…', async (session) => {
        if (persistenceAvailable) {
          try {
            await workspace.replaceAll(STARTER_WORKSPACE);
          } catch (error) {
            persistenceAvailable = false;
            showSyncFailure(error, true);
          }
        }
        const init = { mode: 'workspace' as const, fixtures: STARTER_WORKSPACE };
        if (session.currentState === 'failed') {
          await session.restart(init);
        } else {
          await session.reinit(init);
        }
        await primeWorkspaceSync(session, STARTER_WORKSPACE);
        clearSyncNotice();
      });
      runtime.shell.resetScreen(['Workspace reset to starter files.']);
    } catch (error) {
      runtime.term.writeln('\x1b[31mERROR: ' + (error instanceof Error ? error.message : String(error)) + '\x1b[0m');
    } finally {
      runtime.shell.focus();
    }
  }

  function applyReadOnly(): void {
    if (!runtime || !readOnly) return;
    runtime.setLocked(true, 'read-only (another tab owns the workspace)');
    showTerminalNotice(
      'warning',
      'Read-only: another tab currently owns the workspace writer lock. Close that tab, then reload this one.',
    );
    runtime.term.writeln('\x1b[33mRead-only: another tab is the workspace writer.\x1b[0m');
  }

  stopButton.addEventListener('click', () => {
    void runtime?.interrupt();
  });

  resetButton.addEventListener('click', () => {
    void resetWorkspace();
  });

  exportButton.addEventListener('click', () => {
    void exportWorkspace();
  });

  importButton.addEventListener('click', () => {
    if (!runtime || runtime.isBusy || readOnly || runtime.phase !== 'ready') return;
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
    runtime?.dispose();
  });

  (async () => {
    try {
      const lock = await acquireWriterLock();
      readOnly = !lock.acquired;
      writerLock = lock;

      let files: Record<string, string> = {};
      try {
        files = (await workspace.exportAll()).files;
      } catch (error) {
        persistenceAvailable = false;
        showSyncFailure(error, true);
        const message = error instanceof Error ? error.message : String(error);
        host.dataset.initWarning = message;
      }
      if (Object.keys(files).length === 0) {
        files = { ...STARTER_WORKSPACE };
        if (!readOnly && persistenceAvailable) {
          try {
            await workspace.replaceAll(files);
          } catch (error) {
            persistenceAvailable = false;
            showSyncFailure(error, true);
            const message = error instanceof Error ? error.message : String(error);
            host.dataset.initWarning = message;
          }
        }
      }

      const bootFiles = files;
      runtime = new LabRuntime({
        root,
        statusEl,
        terminalHost: host,
        rows: 18,
        init: { mode: 'workspace', fixtures: bootFiles },
        prompt: '$ ',
        history: loadCommandHistory(localStorage),
        status: {
          booting: 'Booting engine and workspace…',
          failed: 'engine failed — reset workspace to restart',
          readonly: 'read-only (another tab owns the workspace)',
        },
        onPhaseChange: () => syncButtons(),
        onBooted: async (session) => {
          await primeWorkspaceSync(session, bootFiles);
          bootCompleted = true;
        },
        onEngineFailure: (error) => {
          showTerminalNotice('fail', `Engine failed: ${error.message}. Reset workspace to restart.`);
          syncButtons();
          if (bootCompleted) runtime?.term.writeln('\x1b[31mFATAL: ' + error.message + '\x1b[0m');
        },
        onCommandSettled: () => syncWorkspaceAfterCommand(),
        onHistoryChange: (history) => {
          if (!saveCommandHistory(localStorage, history)) {
            showTerminalNotice('warning', 'Command history could not be saved to Local Storage.');
          }
        },
      });
      if (readOnly) applyReadOnly();
      syncButtons();

      runtime.term.writeln('Anvesana Full Terminal');
      runtime.term.writeln('Workspace is stored locally in IndexedDB.');
      runtime.term.writeln('Type a command and press Enter. Use Up/Down for history.');
      if (!persistenceAvailable) {
        const message = host.dataset.initWarning || 'unavailable';
        runtime.term.writeln(
          '\x1b[33mWarning: IndexedDB unavailable (' + message + '); using memory-only workspace.\x1b[0m',
        );
      }

      try {
        await runtime.boot();
        runtime.term.writeln('\x1b[32mengine ready — workspace loaded\x1b[0m');
        syncButtons();
        if (!readOnly) runtime.shell.focus();
      } catch (error) {
        syncButtons();
        runtime.term.writeln(
          '\x1b[31mFATAL: ' + (error instanceof Error ? error.message : String(error)) + '\x1b[0m',
        );
      }
    } catch (error) {
      root!.dataset.engineState = 'error';
      statusEl.textContent = 'engine failed to start';
      syncButtons();
      const message = error instanceof Error ? error.message : String(error);
      noticeEl.hidden = false;
      noticeEl.className = 'notice fail';
      noticeEl.textContent = 'Engine failed to start: ' + message;
    }
  })();
}
