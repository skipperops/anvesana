/* Command history adapter: Local Storage only, bounded size and count. */
import { COMMAND_HISTORY_KEY, MAX_HISTORY, type StorageLike } from './validation';

export { COMMAND_HISTORY_KEY } from './validation';

export function loadCommandHistory(storage: StorageLike, key = COMMAND_HISTORY_KEY): string[] {
  try {
    const raw = storage.getItem(key);
    if (!raw) return [];
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed
      .filter((item): item is string => typeof item === 'string' && item.length > 0 && item.length <= 4096)
      .slice(-MAX_HISTORY);
  } catch {
    return [];
  }
}

export function saveCommandHistory(
  storage: StorageLike,
  history: readonly string[],
  key = COMMAND_HISTORY_KEY,
): boolean {
  const clean = history
    .filter((item) => typeof item === 'string' && item.length > 0 && item.length <= 4096)
    .slice(-MAX_HISTORY);
  try {
    storage.setItem(key, JSON.stringify(clean));
    return true;
  } catch {
    return false;
  }
}
