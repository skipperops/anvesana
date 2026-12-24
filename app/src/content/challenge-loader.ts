import { assertValidChallenge, type Challenge } from './schema';

/**
 * Client-side lazy loader for challenge runtime payloads. Vite splits each
 * challenge JSON into its own chunk through this glob, so a lab page loads
 * only its own fixtures/reference data instead of the whole catalog.
 */
const challengeModules = import.meta.glob<{ default: unknown }>('./challenges/*.json');

export async function loadChallenge(id: string): Promise<Challenge | undefined> {
  if (!/^[a-z0-9][a-z0-9-]*$/.test(id)) return undefined;
  const key = `./challenges/${id}.json`;
  const loader = challengeModules[key];
  if (!loader) return undefined;
  const mod = await loader();
  return assertValidChallenge(mod.default, `challenge ${id}`);
}
