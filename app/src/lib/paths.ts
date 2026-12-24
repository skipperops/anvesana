/* Base-path aware URL helper for static deploys under a subpath. */
const env = (import.meta as { env?: { BASE_URL?: string } }).env;
const BASE = typeof env?.BASE_URL === 'string' && env.BASE_URL.length > 0 ? env.BASE_URL : '/';

export function withBase(path: string): string {
  if (/^[a-z][a-z0-9+.-]*:/i.test(path) || path.startsWith('//')) return path;
  const base = BASE.endsWith('/') ? BASE : `${BASE}/`;
  const clean = path.replace(/^\/+/, '');
  return clean.length > 0 ? `${base}${clean}` : base;
}

export function basePath(): string {
  return BASE;
}
