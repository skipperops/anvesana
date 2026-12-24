#!/usr/bin/env node
/* Production-style static preview for the built app.
 * Applies dist/_headers with Cloudflare-compatible matching semantics so local
 * verification exercises the same CSP and security headers sent in production.
 */
import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const appRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const DEFAULT_ROOT = path.join(appRoot, 'dist');

const MIME_TYPES = {
  '.html': 'text/html; charset=utf-8',
  '.htm': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.wasm': 'application/wasm',
  '.json': 'application/json',
  '.map': 'application/json',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.jpg': 'image/jpeg',
  '.jpeg': 'image/jpeg',
  '.gif': 'image/gif',
  '.webp': 'image/webp',
  '.ico': 'image/x-icon',
  '.txt': 'text/plain; charset=utf-8',
  '.xml': 'application/xml',
  '.webmanifest': 'application/manifest+json',
  '.woff': 'font/woff',
  '.woff2': 'font/woff2',
};

const HEADER_NAME = /^[!#$%&'*+\-.^_`|~0-9A-Za-z]+$/;
const DEFAULT_CACHE_CONTROL = 'public, max-age=0, must-revalidate';

export function parseHeadersFile(text) {
  const rules = [];
  let current = null;
  const lines = text.split(/\r?\n/);
  for (let index = 0; index < lines.length; index += 1) {
    const raw = lines[index];
    if (raw.length > 2000) {
      throw new Error(`_headers line ${index + 1} exceeds 2000 characters`);
    }
    const trimmed = raw.trim();
    if (!trimmed || trimmed.startsWith('#')) continue;

    if (/^[ \t]/.test(raw)) {
      if (!current) throw new Error(`_headers line ${index + 1}: header without a URL rule`);
      if (trimmed.startsWith('!')) {
        if (!trimmed.startsWith('! ')) {
          throw new Error(`_headers line ${index + 1}: detach must be written "! Header-Name"`);
        }
        const name = trimmed.slice(1).trim();
        if (!HEADER_NAME.test(name)) throw new Error(`_headers line ${index + 1}: invalid header name`);
        current.actions.push({ detach: name.toLowerCase() });
        continue;
      }
      const colon = trimmed.indexOf(':');
      if (colon <= 0) throw new Error(`_headers line ${index + 1}: expected "Name: value"`);
      const name = trimmed.slice(0, colon).trim();
      const value = trimmed.slice(colon + 1).trim();
      if (!HEADER_NAME.test(name)) throw new Error(`_headers line ${index + 1}: invalid header name "${name}"`);
      if (!value) throw new Error(`_headers line ${index + 1}: empty header value`);
      current.actions.push({ name, value });
      continue;
    }

    let pattern = trimmed;
    if (pattern.startsWith('https://')) {
      pattern = new URL(pattern).pathname;
    } else if (!pattern.startsWith('/')) {
      throw new Error(`_headers line ${index + 1}: URL pattern must start with "/" or "https://"`);
    }
    if ((pattern.match(/\*/g) || []).length > 1) {
      throw new Error(`_headers line ${index + 1}: only one splat allowed in a pattern`);
    }
    current = { pattern, actions: [] };
    rules.push(current);
  }
  if (rules.length > 100) throw new Error('_headers supports at most 100 rules');
  return rules.sort((a, b) =>
    Buffer.compare(Buffer.from(a.pattern, 'utf8'), Buffer.from(b.pattern, 'utf8')),
  );
}

function patternMatches(pattern, requestPath) {
  if (!pattern.includes('*')) return pattern === requestPath;
  const [prefix, suffix] = pattern.split('*');
  return (
    requestPath.length >= prefix.length + suffix.length &&
    requestPath.startsWith(prefix) &&
    requestPath.endsWith(suffix)
  );
}

function applyRules(rules, requestPath) {
  const headers = new Map();
  const detached = new Set();
  for (const rule of rules) {
    if (!patternMatches(rule.pattern, requestPath)) continue;
    for (const action of rule.actions) {
      if (action.detach) {
        headers.delete(action.detach);
        detached.add(action.detach);
      }
    }
    for (const action of rule.actions) {
      if (action.detach) continue;
      const key = action.name.toLowerCase();
      if (headers.has(key)) {
        headers.set(key, `${headers.get(key)}, ${action.value}`);
      } else {
        headers.set(key, action.value);
        detached.delete(key);
      }
    }
  }
  return { headers, detached };
}

function resolveRequest(root, requestPath, search) {
  const rel = requestPath.replace(/^\/+/, '');
  if (rel === '_headers' || rel === '_redirects') return { kind: 'missing' };
  if (requestPath.includes('\0')) return { kind: 'forbidden' };

  const target = path.resolve(root, rel);
  if (target !== root && !target.startsWith(root + path.sep)) return { kind: 'forbidden' };

  let stat;
  try {
    stat = fs.statSync(target);
  } catch {
    return { kind: 'missing' };
  }

  if (stat.isDirectory()) {
    const indexFile = path.join(target, 'index.html');
    if (!requestPath.endsWith('/')) {
      return { kind: 'redirect', location: `${requestPath}/${search}` };
    }
    if (fs.existsSync(indexFile) && fs.statSync(indexFile).isFile()) {
      return { kind: 'file', file: indexFile };
    }
    return { kind: 'missing' };
  }
  if (stat.isFile()) return { kind: 'file', file: target };
  return { kind: 'missing' };
}

function normalizeBase(base) {
  if (!base || base === '/') return '';
  const prefixed = base.startsWith('/') ? base : `/${base}`;
  return prefixed.replace(/\/+$/, '');
}

function createHandler(root, rules, base = '') {
  const notFoundPage = path.join(root, '404.html');
  return (req, res) => {
    if (req.method !== 'GET' && req.method !== 'HEAD') {
      res.writeHead(405, { allow: 'GET, HEAD', 'content-type': 'text/plain; charset=utf-8' });
      res.end('method not allowed');
      return;
    }

    let url;
    try {
      url = new URL(req.url || '/', 'http://localhost');
    } catch {
      res.writeHead(400, { 'content-type': 'text/plain; charset=utf-8' });
      res.end('bad request');
      return;
    }

    let requestPath;
    try {
      requestPath = decodeURIComponent(url.pathname);
    } catch {
      res.writeHead(400, { 'content-type': 'text/plain; charset=utf-8' });
      res.end('bad request');
      return;
    }

    let mountPath = requestPath;
    let outsideBase = false;
    if (base) {
      if (requestPath === base) {
        mountPath = '/';
      } else if (requestPath.startsWith(base + '/')) {
        mountPath = requestPath.slice(base.length) || '/';
      } else {
        outsideBase = true;
        mountPath = requestPath;
      }
    }

    const { headers: customHeaders, detached } = applyRules(rules, mountPath);
    const baseHeaders = {
      'cache-control': DEFAULT_CACHE_CONTROL,
    };
    for (const [name, value] of customHeaders) {
      baseHeaders[name] = value;
    }
    for (const name of detached) delete baseHeaders[name];

    const resolved = outsideBase
      ? { kind: 'missing' }
      : resolveRequest(root, mountPath, url.search);
    if (resolved.kind === 'forbidden') {
      res.writeHead(403, { ...baseHeaders, 'content-type': 'text/plain; charset=utf-8' });
      res.end('forbidden');
      return;
    }
    if (resolved.kind === 'redirect') {
      const location = base ? `${base}${resolved.location}` : resolved.location;
      res.writeHead(308, { ...baseHeaders, location, 'content-type': 'text/plain; charset=utf-8' });
      res.end(`redirecting to ${location}`);
      return;
    }

    let status = 200;
    let file = resolved.file;
    if (resolved.kind === 'missing') {
      status = 404;
      file = fs.existsSync(notFoundPage) ? notFoundPage : null;
    }
    if (!file) {
      res.writeHead(404, { ...baseHeaders, 'content-type': 'text/plain; charset=utf-8' });
      res.end(req.method === 'HEAD' ? undefined : 'not found');
      return;
    }

    const body = fs.readFileSync(file);
    const etag = `"${crypto.createHash('sha256').update(body).digest('hex').slice(0, 32)}"`;
    const extension = path.extname(file).toLowerCase();
    const contentType =
      MIME_TYPES[extension] ||
      (status === 404 ? 'text/plain; charset=utf-8' : 'application/octet-stream');
    const headers = {
      ...baseHeaders,
      'content-type': contentType,
      'content-length': String(body.length),
      etag,
    };

    if (req.headers['if-none-match'] === etag) {
      res.writeHead(304, headers);
      res.end();
      return;
    }

    res.writeHead(status, headers);
    if (req.method === 'HEAD') res.end();
    else res.end(body);
  };
}

export function startStaticServer({ root = DEFAULT_ROOT, host = '127.0.0.1', port = 0, base = '' } = {}) {
  const resolvedRoot = path.resolve(root);
  const normalizedBase = normalizeBase(base);
  if (!fs.existsSync(path.join(resolvedRoot, 'index.html'))) {
    throw new Error(`built site not found at ${resolvedRoot}; run "npm run build" first`);
  }
  const headersPath = path.join(resolvedRoot, '_headers');
  if (!fs.existsSync(headersPath)) {
    throw new Error(`missing ${headersPath}; rebuild so deployment headers are generated`);
  }
  const rules = parseHeadersFile(fs.readFileSync(headersPath, 'utf8'));
  const server = http.createServer(createHandler(resolvedRoot, rules, normalizedBase));
  return new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(port, host, () => {
      const address = server.address();
      const actualPort = typeof address === 'object' && address ? address.port : port;
      resolve({
        server,
        port: actualPort,
        url: `http://${host}:${actualPort}`,
        close: () =>
          new Promise((done) => {
            server.close(() => done());
          }),
      });
    });
  });
}

async function main() {
  const args = process.argv.slice(2);
  let port = Number(process.env.PORT || 4321);
  let root = DEFAULT_ROOT;
  let base = '';
  for (let index = 0; index < args.length; index += 1) {
    if (args[index] === '--port' && args[index + 1]) port = Number(args[++index]);
    else if (args[index] === '--root' && args[index + 1]) root = path.resolve(args[++index]);
    else if (args[index] === '--base' && args[index + 1]) base = args[++index];
  }
  if (!Number.isInteger(port) || port < 0 || port > 65535) throw new Error(`invalid port: ${port}`);
  const preview = await startStaticServer({ root, port, base });
  console.log(`Anvesana production preview: ${preview.url}${normalizeBase(base)}/`);
  const stop = async () => {
    await preview.close();
    process.exit(0);
  };
  process.on('SIGINT', stop);
  process.on('SIGTERM', stop);
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main().catch((error) => {
    console.error(error instanceof Error ? error.message : String(error));
    process.exit(1);
  });
}
