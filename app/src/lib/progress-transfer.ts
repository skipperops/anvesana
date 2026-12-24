import { exportProgress } from './persistence/progress';
import {
  PROGRESS_SCHEMA,
  parseImportJSON,
  validateProgress,
  type ProgressData,
  type StorageLike,
} from './persistence/validation';

export function downloadProgressBackup(storage: StorageLike, filename = 'anvesana-progress.json'): void {
  const text = exportProgress(storage);
  const blob = new Blob([text], { type: 'application/json' });
  const url = URL.createObjectURL(blob);
  const link = document.createElement('a');
  link.href = url;
  link.download = filename;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

export function initProgressImport(options: {
  storage: StorageLike;
  previewEl: HTMLElement;
  fileInput: HTMLInputElement;
  onImported: () => void;
}): void {
  const { storage, previewEl, fileInput, onImported } = options;
  let pendingImport: unknown = null;

  function showError(message: string): void {
    previewEl.hidden = false;
    previewEl.className = 'notice fail';
    previewEl.replaceChildren();
    previewEl.textContent = message;
  }

  fileInput.addEventListener('change', async () => {
    const file = fileInput.files?.[0];
    if (!file) return;
    pendingImport = null;
    let result;
    try {
      result = parseImportJSON(await file.text(), 'progress');
    } catch (error) {
      showError(`Import failed: ${(error as Error).message}`);
      fileInput.value = '';
      return;
    }
    if (!result.ok) {
      showError(`Import rejected: ${result.error}`);
      fileInput.value = '';
      return;
    }
    const data = result.preview.data as ProgressData;
    pendingImport = data;
    previewEl.hidden = false;
    previewEl.className = 'notice warning';
    previewEl.replaceChildren();
    const text = document.createElement('span');
    const lessonCount = data.lessons ? Object.keys(data.lessons).length : 0;
    text.textContent = `Preview: ${Object.keys(data.challenges).length} lab record(s), ${lessonCount} lesson record(s). `;
    const actions = document.createElement('div');
    actions.className = 'notice-actions';
    const confirm = document.createElement('button');
    confirm.type = 'button';
    confirm.id = 'confirm-progress-import';
    confirm.className = 'primary';
    confirm.textContent = 'Confirm import';
    confirm.addEventListener('click', () => {
      if (!validateProgress(pendingImport).ok) {
        showError('Import rejected: invalid progress data.');
        return;
      }
      try {
        storage.setItem(PROGRESS_SCHEMA, JSON.stringify(pendingImport));
      } catch (error) {
        showError(`Progress import could not be saved: ${(error as Error).message}`);
        return;
      }
      pendingImport = null;
      fileInput.value = '';
      previewEl.className = 'notice success';
      previewEl.replaceChildren();
      previewEl.textContent = 'Progress imported.';
      onImported();
    });
    const cancel = document.createElement('button');
    cancel.type = 'button';
    cancel.textContent = 'Cancel';
    cancel.addEventListener('click', () => {
      pendingImport = null;
      fileInput.value = '';
      previewEl.hidden = true;
      previewEl.replaceChildren();
    });
    actions.append(confirm, cancel);
    previewEl.append(text, actions);
  });
}
