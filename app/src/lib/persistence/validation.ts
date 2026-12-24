/* Storage boundary schemas, path rules, and import validation (plan 4.10, D-6).
 * Shared by the progress, history, workspace-store, and writer-lock adapters.
 */
export const PROGRESS_SCHEMA = 'anvesana.progress.v1';
export const WORKSPACE_SCHEMA = 'anvesana.workspace.v1';
export const COMMAND_HISTORY_KEY = 'anvesana.command-history.v1';
export const MAX_IMPORT_BYTES = 2 * 1024 * 1024;
export const MAX_FILES = 2000;
export const MAX_HISTORY = 100;
const SAFE_PATH = /^[A-Za-z0-9._/-]+$/;

export interface ProgressRecord {
  passed?: boolean;
  classification?: string;
  lastStatus?: string;
}

export interface LessonRecord {
  completed?: boolean;
}

export interface ProgressData {
  schema: typeof PROGRESS_SCHEMA;
  challenges: Record<string, ProgressRecord>;
  lessons?: Record<string, LessonRecord>;
}

export interface WorkspaceData {
  schema: typeof WORKSPACE_SCHEMA;
  files: Record<string, string>;
}

export type ValidationResult = { ok: true; files?: number; bytes?: number } | { ok: false; error: string };

export interface StorageLike {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}

export interface ImportPreview {
  kind: 'workspace' | 'progress';
  schema: string;
  files: number;
  bytes: number;
  data: unknown;
}

export type ImportResult = { ok: true; preview: ImportPreview } | { ok: false; error: string };

export function isSafePath(p: unknown): p is string {
  if (typeof p !== 'string' || p.length === 0 || p.length > 1024) return false;
  if (p.startsWith('/') || p.includes('\\') || p.includes('\0')) return false;
  if (!SAFE_PATH.test(p)) return false;
  const parts = p.split('/');
  if (parts.some((s) => s === '' || s === '.' || s === '..')) return false;
  return true;
}

export function validateProgress(obj: unknown): ValidationResult {
  if (!obj || typeof obj !== 'object' || Array.isArray(obj)) return { ok: false, error: 'not an object' };
  const data = obj as Partial<ProgressData>;
  if (data.schema !== PROGRESS_SCHEMA) return { ok: false, error: 'unsupported progress schema' };
  if (!data.challenges || typeof data.challenges !== 'object' || Array.isArray(data.challenges)) {
    return { ok: false, error: 'missing challenges' };
  }
  for (const [id, rec] of Object.entries(data.challenges)) {
    if (!isSafePath(id)) return { ok: false, error: 'unsafe challenge id' };
    if (!rec || typeof rec !== 'object' || Array.isArray(rec)) return { ok: false, error: 'bad challenge record' };
    if (rec.passed !== undefined && typeof rec.passed !== 'boolean') return { ok: false, error: 'bad passed flag' };
  }
  if (data.lessons !== undefined) {
    if (!data.lessons || typeof data.lessons !== 'object' || Array.isArray(data.lessons)) {
      return { ok: false, error: 'bad lessons map' };
    }
    for (const [id, rec] of Object.entries(data.lessons)) {
      if (!isSafePath(id)) return { ok: false, error: 'unsafe lesson id' };
      if (!rec || typeof rec !== 'object' || Array.isArray(rec)) return { ok: false, error: 'bad lesson record' };
      if (rec.completed !== undefined && typeof rec.completed !== 'boolean') {
        return { ok: false, error: 'bad completed flag' };
      }
    }
  }
  return { ok: true };
}

export function validateWorkspace(obj: unknown): ValidationResult {
  if (!obj || typeof obj !== 'object' || Array.isArray(obj)) return { ok: false, error: 'not an object' };
  const data = obj as Partial<WorkspaceData>;
  if (data.schema !== WORKSPACE_SCHEMA) return { ok: false, error: 'unsupported workspace schema' };
  if (!data.files || typeof data.files !== 'object' || Array.isArray(data.files)) {
    return { ok: false, error: 'missing files map' };
  }
  const names = Object.keys(data.files);
  if (names.length > MAX_FILES) return { ok: false, error: 'too many files' };
  let total = 0;
  for (const name of names) {
    if (!isSafePath(name)) return { ok: false, error: `unsafe path: ${name}` };
    const content = data.files[name];
    if (typeof content !== 'string') return { ok: false, error: `non-text file content: ${name}` };
    total += content.length;
    if (total > MAX_IMPORT_BYTES) return { ok: false, error: 'workspace import exceeds size limit' };
  }
  return { ok: true, files: names.length, bytes: total };
}

export function parseImportJSON(text: unknown, kind: 'workspace' | 'progress'): ImportResult {
  if (typeof text !== 'string') return { ok: false, error: 'import must be text' };
  if (new TextEncoder().encode(text).length > MAX_IMPORT_BYTES) return { ok: false, error: 'import exceeds size limit' };
  let obj: unknown;
  try {
    obj = JSON.parse(text);
  } catch (e) {
    return { ok: false, error: `invalid JSON: ${(e as Error).message}` };
  }
  const result = kind === 'workspace' ? validateWorkspace(obj) : validateProgress(obj);
  if (!result.ok) return result;
  return {
    ok: true,
    preview: {
      kind,
      schema: (obj as { schema: string }).schema,
      files: result.files || 0,
      bytes: result.bytes || text.length,
      data: obj,
    },
  };
}
