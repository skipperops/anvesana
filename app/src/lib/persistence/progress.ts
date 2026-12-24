/* Progress adapter: Local Storage only, UI-written only, and only after a
 * validated pass or an explicit lesson-completion action (plan 4.10, D-6).
 *
 * Concurrency note: Local Storage has no cross-tab transaction primitive, so
 * simultaneous writes from two tabs are last-write-wins. Each write performs a
 * read-modify-write and preserves the other map (lessons/challenges); the
 * exported backup format allows reconciliation if two tabs finish different
 * items in the same instant. Workspace state is protected separately by the
 * single-writer lock.
 */
import {
  PROGRESS_SCHEMA,
  isSafePath,
  validateProgress,
  type ProgressData,
  type StorageLike,
} from './validation';

export type { LessonRecord, ProgressData, ProgressRecord, StorageLike } from './validation';
export { PROGRESS_SCHEMA, validateProgress } from './validation';

export function emptyProgress(): ProgressData {
  return { schema: PROGRESS_SCHEMA, challenges: {}, lessons: {} };
}

function normalizeProgress(data: ProgressData): ProgressData {
  return {
    schema: PROGRESS_SCHEMA,
    challenges: data.challenges || {},
    lessons: data.lessons || {},
  };
}

export function loadProgress(storage: StorageLike): ProgressData {
  try {
    const raw = storage.getItem(PROGRESS_SCHEMA);
    if (!raw) return emptyProgress();
    const parsed = JSON.parse(raw);
    return validateProgress(parsed).ok ? normalizeProgress(parsed as ProgressData) : emptyProgress();
  } catch {
    return emptyProgress();
  }
}

export function recordValidatedPass(
  storage: StorageLike,
  challengeId: string,
  validation: { status?: string } | null | undefined,
): boolean {
  if (!validation || validation.status !== 'pass') return false;
  if (!isSafePath(challengeId)) return false;
  const data = loadProgress(storage);
  data.challenges[challengeId] = {
    passed: true,
    classification: '',
    lastStatus: 'pass',
  };
  try {
    storage.setItem(PROGRESS_SCHEMA, JSON.stringify(data));
    return true;
  } catch {
    return false;
  }
}

export function recordLessonCompleted(
  storage: StorageLike,
  lessonId: string,
  completed = true,
): boolean {
  if (!isSafePath(lessonId)) return false;
  const data = loadProgress(storage);
  const lessons = { ...(data.lessons || {}) };
  if (completed) lessons[lessonId] = { completed: true };
  else delete lessons[lessonId];
  data.lessons = lessons;
  try {
    storage.setItem(PROGRESS_SCHEMA, JSON.stringify(data));
    return true;
  } catch {
    return false;
  }
}

export function exportProgress(storage: StorageLike): string {
  return JSON.stringify(loadProgress(storage), null, 2);
}
