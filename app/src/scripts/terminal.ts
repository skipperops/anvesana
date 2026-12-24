import { EngineClient } from '../lib/engine-client';
import {
  IndexedDbWorkspace,
  WORKSPACE_SCHEMA,
  acquireWriterLock,
  parseImportJSON,
  validateWorkspace,
  type ImportPreview,
  type WorkspaceData,
} from '../lib/persistence';
import { attachShell, mountTerminal, printExecResponse, type ShellHandle } from '../lib/terminal-view';
import { STARTER_WORKSPACE, readEngineWorkspace, syncWorkspaceToIndexedDb } from '../lib/workspace';

const root = document.querySelector<HTMLElement>('#terminal-root');
if (root) {
  const statusEl = document.querySelector<HTMLElement>('#terminal-status')!;
  const host = document.querySelector<HTMLElement>('#terminal-host')!;
  const stopButton = document.querySelector<HTMLButtonElement>('#terminal-stop')!;
  const resetButton = document.querySelector<HTMLButtonElement>('#reset-workspace')!;
  const exportButton = document.querySelector<HTMLButtonElement>('#export-workspace')!;
  const importButton = document.querySelector<HTMLButtonElement>('#import-workspace')!;
  const importFile = document.querySelector<HTMLInputElement>('#import-workspace-file')!;
  const previewEl = document.querySelector<HTMLElement>('#workspace-import-preview')!;
  const noticeEl = document.querySelector<HTMLElement>('#terminal-notice')!;

  const term = mountTerminal(host, 18);
  const client = new EngineClient();
  const workspace = new IndexedDbWorkspace();
  let busy = false;
  let readOnly = false;
  let engineReady = false;
  let pendingImport: WorkspaceData | null = null;
  let writerLock: { release(): Promise<void> } | null = null;
  let shell: ShellHandle | null = null;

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
    noticeEl.hidden = false;
    noticeEl.textContent = 'Read-only: another tab currently owns the workspace writer lock. Close that tab, then reload this one.';
    setState('readonly', 'read-only (another tab owns the workspace)');
    term.writeln('\x1b[33mRead-only: another tab is the workspace writer.\x1b[0m');
  }

  function setBusy(value: boolean): void {
    busy = value;
    if (readOnly) {
      syncButtons();
      return;
    }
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

  async function exportWorkspace(): Promise<void> {
    if (busy || !engineReady) return;
    try {
      const files = await readEngineWorkspace(client);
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
      showBackupNotice('fail', 'Export failed: ' + (error as Error).message);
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
    if (busy || readOnly) return;
    const data = pendingImport;
    if (!data || !validateWorkspace(data).ok) {
      showBackupNotice('fail', 'Import rejected: invalid workspace data.');
      return;
    }
    const files = data.files;
    const count = Object.keys(files).length;
    clearImportPreview();
    setBusy(true);
    try {
      await workspace.replaceAll(files);
      await client.reset();
      await client.init({ mode: 'workspace', fixtures: files });
      shell?.resetScreen([`Imported ${count} file(s) into /work.`]);
      showBackupNotice('success', `Imported ${count} file(s). Workspace replaced.`);
    } catch (error) {
      showBackupNotice('fail', 'Import failed: ' + (error as Error).message);
    } finally {
      setBusy(false);
      shell?.focus();
    }
  }

  shell = attachShell(term, host, {
    prompt: '$ ',
    onSubmit: runTerminalCommand,
    onInterrupt: interruptRunningCommand,
  });
  shell.setEnabled(false);
  syncButtons();

  stopButton.addEventListener('click', () => {
    void interruptRunningCommand();
  });

  resetButton.addEventListener('click', async () => {
    if (busy || readOnly) return;
    if (!window.confirm('Reset the workspace to the starter files? This replaces your saved files in this browser.')) return;
    clearImportPreview();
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
      showBackupNotice('fail', 'Import failed: ' + (error as Error).message);
      importFile.value = '';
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
      engineReady = true;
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
      term.writeln('\x1b[31mFATAL: ' + (error as Error).message + '\x1b[0m');
    }
  })();
}
