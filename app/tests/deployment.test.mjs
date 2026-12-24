#!/usr/bin/env node
// Deployment hardening checks: Wrangler static-assets config, generated
// `_headers`, CSP parity with the HTML meta tag, and production-style HTTP
// responses from the built dist/ tree.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  CONTENT_SECURITY_POLICY,
  IMMUTABLE_CACHE_CONTROL,
  META_CONTENT_SECURITY_POLICY,
  SECURITY_HEADERS,
  renderHeadersFile,
} from '../src/lib/security-headers.mjs';
import { parseHeadersFile, startStaticServer } from '../scripts/static-server.mjs';
import { loadTsModule } from './ts-module.mjs';

const appRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const distRoot = path.join(appRoot, 'dist');
const checks = [];
function check(name, cond, detail) {
  checks.push({ name, pass: !!cond, detail: cond ? undefined : detail });
  if (!cond) console.error('FAIL', name, detail === undefined ? '' : JSON.stringify(detail));
}

function stripJsonComments(text) {
  return text
    .split(/\r?\n/)
    .filter((line) => !/^\s*\/\//.test(line))
    .join('\n');
}

function parseCsp(policy) {
  const map = new Map();
  for (const part of policy.split(';')) {
    const tokens = part.trim().split(/\s+/).filter(Boolean);
    if (tokens.length) map.set(tokens[0], tokens.slice(1));
  }
  return map;
}

function metaCsp(html) {
  const tag = html.match(/<meta[^>]*http-equiv=["']Content-Security-Policy["'][^>]*>/i);
  if (!tag) return null;
  const content = tag[0].match(/\bcontent="([^"]*)"/i) || tag[0].match(/\bcontent='([^']*)'/i);
  return content ? content[1] : null;
}

// 1. Wrangler config (Cloudflare Workers static assets).
const wranglerPath = path.join(appRoot, 'wrangler.jsonc');
let wrangler = null;
try {
  wrangler = JSON.parse(stripJsonComments(fs.readFileSync(wranglerPath, 'utf8')));
} catch (error) {
  check('wrangler.jsonc parses', false, String(error));
}
if (wrangler) {
  check('wrangler config parses', true);
  check('wrangler name set', wrangler.name === 'anvesana', wrangler.name);
  check(
    'wrangler compatibility date set',
    typeof wrangler.compatibility_date === 'string' && /^\d{4}-\d{2}-\d{2}$/.test(wrangler.compatibility_date),
    wrangler.compatibility_date,
  );
  check(
    'wrangler serves built static assets',
    wrangler.assets && wrangler.assets.directory === './dist',
    wrangler.assets,
  );
  check(
    'wrangler 404 handling uses generated 404 page',
    wrangler.assets && wrangler.assets.not_found_handling === '404-page',
    wrangler.assets,
  );
  check(
    'wrangler trailing-slash handling matches Astro routes',
    wrangler.assets && wrangler.assets.html_handling === 'auto-trailing-slash',
    wrangler.assets,
  );
  check(
    'wrangler config schema available after install',
    fs.existsSync(path.join(appRoot, 'node_modules', 'wrangler', 'config-schema.json')),
  );
}

// 1b. Optional base-path support and base-aware template URLs.
const pathsModule = await loadTsModule('src/lib/paths.ts', {
  define: { 'import.meta.env': '{"BASE_URL":"/sub"}' },
});
check('base path helper reports configured base', pathsModule.basePath() === '/sub', pathsModule.basePath());
check(
  'base path helper prefixes root and nested routes',
  pathsModule.withBase('/lessons/') === '/sub/lessons/' && pathsModule.withBase('/') === '/sub/',
  { lessons: pathsModule.withBase('/lessons/'), root: pathsModule.withBase('/') },
);
check(
  'base path helper leaves external and absolute URLs untouched',
  pathsModule.withBase('https://example.com/x') === 'https://example.com/x' &&
    pathsModule.withBase('//cdn.example.com/x') === '//cdn.example.com/x',
);
const astroConfigSource = fs.readFileSync(path.join(appRoot, 'astro.config.mjs'), 'utf8');
check('Astro config reads ANVESANA_BASE_PATH', astroConfigSource.includes('ANVESANA_BASE_PATH'));
const astroSourceRoot = path.join(appRoot, 'src');
const astroTemplates = [];
for (const entry of fs.readdirSync(astroSourceRoot, { recursive: true })) {
  if (String(entry).endsWith('.astro')) astroTemplates.push(path.join(astroSourceRoot, String(entry)));
}
const rootAbsoluteAssets = astroTemplates
  .filter((file) => /(?:href|src)="\/[^"]*"/.test(fs.readFileSync(file, 'utf8')))
  .map((file) => path.relative(appRoot, file));
check('Astro templates use base-aware links and assets', rootAbsoluteAssets.length === 0, rootAbsoluteAssets);

// 2. Built output and generated _headers.
const headersFile = path.join(distRoot, '_headers');
check('dist build exists', fs.existsSync(path.join(distRoot, 'index.html')));
check('dist 404 page exists', fs.existsSync(path.join(distRoot, '404.html')));
check('dist/_headers exists', fs.existsSync(headersFile));
if (fs.existsSync(headersFile)) {
  const generated = fs.readFileSync(headersFile, 'utf8');
  check('dist/_headers matches shared security policy', generated === renderHeadersFile(), generated);
  const lines = generated.split(/\r?\n/).filter((line) => line.trim());
  check('every _headers line is under 2000 characters', lines.every((line) => line.length <= 2000));
  let rules = [];
  try {
    rules = parseHeadersFile(generated);
    check('_headers file parses', true);
  } catch (error) {
    check('_headers file parses', false, String(error));
  }
  const globalRule = rules.find((rule) => rule.pattern === '/*');
  const headerNames = new Set((globalRule?.actions || []).map((action) => (action.name || '').toLowerCase()));
  check(
    'global header rule includes every security header',
    Object.keys(SECURITY_HEADERS).every((name) => headerNames.has(name.toLowerCase())),
    [...headerNames],
  );
  check(
    '_headers has immutable cache rule for hashed assets',
    rules.some(
      (rule) =>
        rule.pattern === '/_astro/*' &&
        rule.actions.some((action) => action.name === 'Cache-Control' && action.value === IMMUTABLE_CACHE_CONTROL),
    ),
  );
}

// 3. CSP policy shape and meta/header parity.
const csp = parseCsp(CONTENT_SECURITY_POLICY);
const metaCspParsed = parseCsp(META_CONTENT_SECURITY_POLICY);
check('CSP default-src is self', JSON.stringify(csp.get('default-src')) === JSON.stringify(["'self'"]), csp.get('default-src'));
check(
  'CSP script-src allows self and wasm-unsafe-eval only',
  JSON.stringify(csp.get('script-src')) === JSON.stringify(["'self'", "'wasm-unsafe-eval'"]),
  csp.get('script-src'),
);
check(
  'CSP script-src does not allow unsafe eval or inline',
  !csp.get('script-src').includes("'unsafe-eval'") && !csp.get('script-src').includes("'unsafe-inline'"),
  csp.get('script-src'),
);
check('CSP worker-src is self', JSON.stringify(csp.get('worker-src')) === JSON.stringify(["'self'"]), csp.get('worker-src'));
check('CSP object-src is none', csp.get('object-src')?.[0] === "'none'", csp.get('object-src'));
check("CSP frame-ancestors is none", csp.get('frame-ancestors')?.[0] === "'none'", csp.get('frame-ancestors'));
check("CSP base-uri is self", csp.get('base-uri')?.[0] === "'self'", csp.get('base-uri'));
check("CSP form-action is self", csp.get('form-action')?.[0] === "'self'", csp.get('form-action'));
check("CSP connect-src is self only", JSON.stringify(csp.get('connect-src')) === JSON.stringify(["'self'"]), csp.get('connect-src'));
check('meta CSP omits frame-ancestors', !metaCspParsed.has('frame-ancestors'));
check(
  'meta CSP matches header policy minus frame-ancestors',
  META_CONTENT_SECURITY_POLICY === "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'; connect-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self'; media-src 'none'; object-src 'none'; frame-src 'none'; base-uri 'self'; form-action 'self'",
  META_CONTENT_SECURITY_POLICY,
);

const builtPages = [
  'index.html',
  '404.html',
  'lessons/index.html',
  'lessons/reading-logs-with-grep/index.html',
  'challenges/index.html',
  'challenges/count-errors/index.html',
  'terminal/index.html',
];
for (const page of builtPages) {
  const file = path.join(distRoot, page);
  if (!fs.existsSync(file)) {
    check(`built page exists: ${page}`, false);
    continue;
  }
  const html = fs.readFileSync(file, 'utf8');
  check(`built page meta CSP matches policy: ${page}`, metaCsp(html) === META_CONTENT_SECURITY_POLICY, metaCsp(html));
  check(
    `built page has no remote script origin: ${page}`,
    !/<script[^>]+src=["']https?:\/\//i.test(html),
  );
}

// 3b. Client bundle isolation: each lazy challenge chunk carries only its own
// payload, no eager HTML or shared script embeds hidden fixtures, and page
// scripts do not eagerly import lazy challenge JSON chunks.
{
  const astroFiles = fs.readdirSync(path.join(distRoot, '_astro'));
  const jsFiles = astroFiles.filter((name) => name.endsWith('.js'));
  const chunks = new Map(
    jsFiles.map((name) => [name, fs.readFileSync(path.join(distRoot, '_astro', name), 'utf8')]),
  );
  const htmlFiles = [];
  for (const entry of fs.readdirSync(distRoot, { recursive: true })) {
    if (String(entry).endsWith('.html')) htmlFiles.push(path.join(distRoot, String(entry)));
  }
  const htmlTexts = htmlFiles.map((file) => ({ file, text: fs.readFileSync(file, 'utf8') }));
  const challengeDir = path.join(appRoot, 'src', 'content', 'challenges');
  const challengeSources = fs
    .readdirSync(challengeDir)
    .filter((name) => name.endsWith('.json'))
    .sort()
    .map((name) => JSON.parse(fs.readFileSync(path.join(challengeDir, name), 'utf8')));
  check('bundle has five lazy challenge payload chunks', challengeSources.length === 5, challengeSources.map((c) => c.id));

  for (const challenge of challengeSources) {
    const hiddenTexts = Object.values(challenge.fixtures.hidden);
    const markerText = hiddenTexts[0];
    const matchingChunks = [...chunks.entries()].filter(([, text]) => text.includes(markerText));
    check(
      `hidden fixture of ${challenge.id} appears in exactly one lazy chunk`,
      matchingChunks.length === 1,
      matchingChunks.map(([name]) => name),
    );
    const lazyChunkName = matchingChunks[0]?.[0];
    if (lazyChunkName) {
      const lazyChunk = chunks.get(lazyChunkName) || '';
      check(
        `lazy chunk for ${challenge.id} contains only its own challenge id`,
        lazyChunk.includes(challenge.id) &&
          challengeSources.every((other) => other.id === challenge.id || !lazyChunk.includes(other.id)),
        { lazyChunkName, ids: challengeSources.map((c) => c.id).filter((id) => lazyChunk.includes(id)) },
      );
      const eagerScriptRefs = htmlTexts.filter(({ text }) =>
        new RegExp(`<script[^>]+src=["'][^"']*${lazyChunkName.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}`).test(text),
      );
      check(
        `lazy challenge chunk ${lazyChunkName} is not referenced eagerly by HTML`,
        eagerScriptRefs.length === 0,
        eagerScriptRefs.map(({ file }) => path.relative(distRoot, file)),
      );
    }
    const leakedHtml = htmlTexts.filter(({ text }) => text.includes(markerText));
    check(
      `hidden fixture of ${challenge.id} is absent from static HTML`,
      leakedHtml.length === 0,
      leakedHtml.map(({ file }) => path.relative(distRoot, file)),
    );
  }

  const indexChunks = htmlTexts
    .filter(({ file }) => /\.html$/.test(file))
    .flatMap(({ text }) => {
      const scripts = [...text.matchAll(/<script[^>]+src=["']([^"']+)["']/g)].map((m) => m[1]);
      return scripts.map((src) => path.basename(src));
    });
  check(
    'no built HTML eagerly loads any challenge JSON payload chunk',
    indexChunks.every((name) => !/^(count-errors|extract-users|sum-column|department-report|shell-threshold)\./.test(name)),
    [...new Set(indexChunks)],
  );
}

// 4. Production-style preview server responses.
let preview = null;
try {
  preview = await startStaticServer({ root: distRoot, port: 0 });
} catch (error) {
  check('production preview server starts', false, String(error));
}

if (preview) {
  const base = preview.url;
  const get = (route, options = {}) => fetch(base + route, { redirect: 'manual', ...options });
  const headerCheck = (label, headers, headerName, expected) => {
    const actual = headers.get(headerName);
    check(label, actual === expected, { actual, expected });
  };

  const home = await get('/');
  const homeBody = await home.text();
  check('home returns 200', home.status === 200, home.status);
  check('home body rendered', homeBody.includes('Anvesana') && homeBody.includes('Study the command'));
  headerCheck('production page sends CSP header', home.headers, 'content-security-policy', CONTENT_SECURITY_POLICY);
  headerCheck('production page sends X-Content-Type-Options', home.headers, 'x-content-type-options', 'nosniff');
  headerCheck('production page sends X-Frame-Options', home.headers, 'x-frame-options', 'DENY');
  headerCheck('production page sends Referrer-Policy', home.headers, 'referrer-policy', 'strict-origin-when-cross-origin');
  headerCheck('production page sends COOP', home.headers, 'cross-origin-opener-policy', 'same-origin');
  headerCheck('production page sends CORP', home.headers, 'cross-origin-resource-policy', 'same-origin');
  headerCheck('production page sends X-DNS-Prefetch-Control', home.headers, 'x-dns-prefetch-control', 'off');
  headerCheck('production page sends HSTS', home.headers, 'strict-transport-security', 'max-age=31536000; includeSubDomains');
  check(
    'production page sends Permissions-Policy',
    (home.headers.get('permissions-policy') || '').includes('camera=()') &&
      (home.headers.get('permissions-policy') || '').includes('microphone=()'),
    home.headers.get('permissions-policy'),
  );
  headerCheck('production HTML content type', home.headers, 'content-type', 'text/html; charset=utf-8');
  check(
    'production HTML uses revalidated cache',
    home.headers.get('cache-control') === 'public, max-age=0, must-revalidate',
    home.headers.get('cache-control'),
  );
  check('production page sends ETag', /^"[0-9a-f]+"$/.test(home.headers.get('etag') || ''), home.headers.get('etag'));

  const astroDir = path.join(distRoot, '_astro');
  const cssFile = fs.existsSync(astroDir)
    ? fs
        .readdirSync(astroDir)
        .filter((name) => name.endsWith('.css'))
        .sort()[0]
    : null;
  check('hashed CSS asset built', !!cssFile, fs.existsSync(astroDir) ? fs.readdirSync(astroDir) : []);
  if (cssFile) {
    const asset = await get(`/_astro/${cssFile}`);
    check('hashed asset returns 200', asset.status === 200, asset.status);
    headerCheck('hashed asset is immutable', asset.headers, 'cache-control', IMMUTABLE_CACHE_CONTROL);
    check(
      'hashed asset keeps security headers',
      asset.headers.get('content-security-policy') === CONTENT_SECURITY_POLICY &&
        asset.headers.get('x-content-type-options') === 'nosniff',
    );
    check(
      'hashed asset content type is CSS',
      (asset.headers.get('content-type') || '').startsWith('text/css'),
      asset.headers.get('content-type'),
    );
    const etag = asset.headers.get('etag');
    const cached = await get(`/_astro/${cssFile}`, { headers: { 'If-None-Match': etag } });
    check('hashed asset revalidates with ETag', cached.status === 304, cached.status);
    await asset.arrayBuffer();
  }

  const wasm = await get('/engine/engine.wasm');
  check('engine WASM served', wasm.status === 200, wasm.status);
  headerCheck('engine WASM content type', wasm.headers, 'content-type', 'application/wasm');
  check(
    'engine WASM uses revalidated cache',
    wasm.headers.get('cache-control') === 'public, max-age=0, must-revalidate',
    wasm.headers.get('cache-control'),
  );
  const wasmBytes = await wasm.arrayBuffer();
  check(
    'engine WASM served intact',
    wasmBytes.byteLength === fs.statSync(path.join(distRoot, 'engine', 'engine.wasm')).size,
    wasmBytes.byteLength,
  );

  const xterm = await get('/vendor/xterm/xterm.js');
  check('vendored xterm JS served', xterm.status === 200, xterm.status);
  check(
    'vendored xterm JS content type',
    (xterm.headers.get('content-type') || '').startsWith('text/javascript'),
    xterm.headers.get('content-type'),
  );
  await xterm.arrayBuffer();

  for (const route of [
    '/lessons/',
    '/lessons/reading-logs-with-grep/',
    '/challenges/',
    '/challenges/count-errors/',
    '/terminal/',
  ]) {
    const page = await get(route);
    check(`built route served: ${route}`, page.status === 200, page.status);
    check(
      `built route has CSP header: ${route}`,
      page.headers.get('content-security-policy') === CONTENT_SECURITY_POLICY,
    );
    await page.text();
  }

  const missing = await get('/missing-page/');
  const missingBody = await missing.text();
  check('missing page returns 404', missing.status === 404, missing.status);
  check('missing page serves custom 404 document', missingBody.includes('data-not-found') && missingBody.includes('not in this workspace'));
  check('missing page keeps security headers', missing.headers.get('content-security-policy') === CONTENT_SECURITY_POLICY);

  const noSlash = await get('/lessons');
  check('directory without slash redirects', noSlash.status === 308, noSlash.status);
  check('directory redirect adds trailing slash', noSlash.headers.get('location') === '/lessons/', noSlash.headers.get('location'));

  const headersLeak = await get('/_headers');
  check('_headers file is not served', headersLeak.status === 404 && !(await headersLeak.text()).includes('Content-Security-Policy:'));
  const redirectsLeak = await get('/_redirects');
  check('_redirects file is not served', redirectsLeak.status === 404);
  await redirectsLeak.text();

  const traversal = await get('/..%2f..%2fpackage.json');
  check('path traversal is rejected', traversal.status === 403, traversal.status);
  await traversal.text();

  const head = await get('/', { method: 'HEAD' });
  const headBody = await head.text();
  check('HEAD request succeeds without a body', head.status === 200 && headBody === '', { status: head.status, length: headBody.length });
  check('HEAD request includes content length', Number(head.headers.get('content-length')) > 0, head.headers.get('content-length'));

  const post = await get('/', { method: 'POST' });
  check('unsupported method returns 405', post.status === 405 && post.headers.get('allow') === 'GET, HEAD', {
    status: post.status,
    allow: post.headers.get('allow'),
  });
  await post.text();

  await preview.close();
}

const summary = {
  schema: 'anvesana.app-deployment.v1',
  total: checks.length,
  passed: checks.filter((c) => c.pass).length,
  checks,
};
console.log(JSON.stringify(summary, null, 2));
if (summary.passed !== summary.total) process.exit(1);
