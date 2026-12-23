import type { EngineClient } from './engine-client';
import { IndexedDbWorkspace } from './persistence';

export const STARTER_WORKSPACE: Record<string, string> = {
  'README.txt': [
    'Welcome to the Anvesana Full Terminal.',
    'This workspace lives in your browser IndexedDB and is never sent to a server.',
    'Try: echo hello > notes.txt',
    'Then: cat notes.txt',
    '',
  ].join('\n'),
  'logs/app.log': [
    'INFO boot',
    'ERROR disk full',
    'WARN retry',
    'ERROR timeout',
    'INFO ready',
    '',
  ].join('\n'),
  'notes/example.txt': 'Practice files are isolated to this browser profile.\n',
};

export async function readEngineWorkspace(client: EngineClient, base = '/work'): Promise<Record<string, string>> {
  const files: Record<string, string> = {};
  async function walk(dir: string, prefix: string): Promise<void> {
    const listing = await client.fsList(dir);
    if (listing.ok !== true || !Array.isArray(listing.entries)) return;
    for (const rawEntry of listing.entries as Array<Record<string, unknown>>) {
      const name = String(rawEntry.name ?? '');
      if (!name) continue;
      const kind = String(rawEntry.kind ?? '');
      const rel = prefix ? `${prefix}/${name}` : name;
      const abs = `${dir}/${name}`;
      if (kind === 'dir') {
        await walk(abs, rel);
      } else if (kind === 'file') {
        const read = await client.fsRead(abs);
        if (read.ok === true && typeof read.content === 'string') files[rel] = read.content;
      }
    }
  }
  await walk(base, '');
  return files;
}

export async function syncWorkspaceToIndexedDb(
  client: EngineClient,
  workspace: IndexedDbWorkspace,
): Promise<Record<string, string>> {
  const files = await readEngineWorkspace(client);
  await workspace.replaceAll(files);
  return files;
}

export async function loadPersistedWorkspace(workspace: IndexedDbWorkspace): Promise<Record<string, string>> {
  const exported = await workspace.exportAll();
  if (Object.keys(exported.files).length === 0) {
    await workspace.replaceAll(STARTER_WORKSPACE);
    return { ...STARTER_WORKSPACE };
  }
  return exported.files;
}
