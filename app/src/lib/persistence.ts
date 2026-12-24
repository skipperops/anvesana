/* Persistence boundary facade (plan section 4.10, D-6).
 * Implementations are split by storage boundary:
 *   - progress.ts: Local Storage progress writes (validated pass / lesson action)
 *   - history.ts: Local Storage command history
 *   - workspace-store.ts: IndexedDB workspace store (workspace sessions only)
 *   - writer-lock.ts: single-writer tab lock
 *   - validation.ts: schemas, path safety, and versioned import validation
 */
export {
  COMMAND_HISTORY_KEY,
  MAX_FILES,
  MAX_HISTORY,
  MAX_IMPORT_BYTES,
  PROGRESS_SCHEMA,
  WORKSPACE_SCHEMA,
  isSafePath,
  parseImportJSON,
  validateProgress,
  validateWorkspace,
  type ImportPreview,
  type ImportResult,
  type LessonRecord,
  type ProgressData,
  type ProgressRecord,
  type StorageLike,
  type ValidationResult,
  type WorkspaceData,
} from './persistence/validation';
export {
  emptyProgress,
  exportProgress,
  loadProgress,
  recordLessonCompleted,
  recordValidatedPass,
} from './persistence/progress';
export { loadCommandHistory, saveCommandHistory } from './persistence/history';
export { IndexedDbWorkspace } from './persistence/workspace-store';
export { acquireWriterLock, type WriterLock } from './persistence/writer-lock';
