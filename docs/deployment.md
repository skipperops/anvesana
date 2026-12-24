# Anvesana Deployment Runbook (2026-12-24)

Status: **deployment configuration and production-header verification are implemented.
No live Cloudflare deployment has been made yet** because this environment has no
Cloudflare credentials. The first deployment must run the post-deploy checklist below.

## Target

- Hosting: **Cloudflare Workers static assets** (assets-only Worker; no request-time
  Worker script, no server, no database). This matches the Phase 2 A7 zero recurring
  infrastructure cost constraint and the free `*.workers.dev` subdomain plan.
- Build output: `app/dist/` from `npm run build` (Astro static output, 15 pages including
  `404.html`, engine/xterm assets, fingerprinted `/_astro/*`, and generated `_headers`).
- Wrangler configuration: `app/wrangler.jsonc` (`name: "anvesana"`,
  `assets.directory: "./dist"`, `html_handling: "auto-trailing-slash"`,
  `not_found_handling: "404-page"`). `main` is intentionally omitted because there is no
  request-time Worker script; the browser engine worker is a static asset. Wrangler is
  pinned in `app/package.json` / `package-lock.json` (`wrangler` `4.177.0`).
- Engine assets come from `app/engine.lock.json`: `engine.wasm`/`engine.js` are verified
  against the frozen PoC hashes, while `worker.js` is the app-owned hardened supervisor
  at `app/engine/worker.js`. `npm run sync:assets` populates `dist/` inputs from these
  sources during `npm run build`.

## Security headers and CSP

The policy has one source of truth: `app/src/lib/security-headers.mjs`.

- The Astro layout renders the CSP as a `<meta http-equiv="Content-Security-Policy">`
  tag for defense in depth.
- The Astro build integration writes `dist/_headers` from the same module, so the HTML
  meta tag, the Cloudflare response header, and the local production preview cannot drift.
- The header CSP adds `frame-ancestors 'none'` (ignored in meta tags).

Headers sent on every response:

| Header | Value / purpose |
| --- | --- |
| `Content-Security-Policy` | `default-src 'self'` baseline; `script-src 'self' 'wasm-unsafe-eval'` (no `unsafe-eval`, no inline script, no remote origins); `worker-src 'self'`; `connect-src 'self'`; `style-src 'self' 'unsafe-inline'`; `img-src 'self' data:`; `font-src 'self'`; `media-src 'none'`; `object-src 'none'`; `frame-src 'none'`; `base-uri 'self'`; `form-action 'self'`; `frame-ancestors 'none'` |
| `X-Content-Type-Options` | `nosniff` |
| `X-Frame-Options` | `DENY` |
| `Referrer-Policy` | `strict-origin-when-cross-origin` |
| `Permissions-Policy` | Deny camera, microphone, geolocation, payment, USB, serial, HID, etc.; fullscreen limited to self |
| `Cross-Origin-Opener-Policy` | `same-origin` |
| `Cross-Origin-Resource-Policy` | `same-origin` |
| `X-DNS-Prefetch-Control` | `off` |
| `X-Permitted-Cross-Domain-Policies` | `none` |
| `X-XSS-Protection` | `0` |
| `Strict-Transport-Security` | `max-age=31536000; includeSubDomains` |

Notes:

- `'wasm-unsafe-eval'` is required to instantiate the engine module; the engine still has
  zero host imports and runs in a same-origin Worker.
- `style-src 'unsafe-inline'` is retained because Astro/xterm emit inline style
  attributes. Scripts remain strict.
- Fingerprinted `/_astro/*` files get `Cache-Control: public, max-age=31536000, immutable`.
  Everything else (including unhashed `engine.wasm`, `worker.js`, and xterm assets) keeps
  Cloudflare's default revalidating cache so updates are picked up without stale caches.
- `_headers` is parsed by Cloudflare and is not served as an asset.
- Routes keep Astro's trailing-slash form (`/lessons/`, `/challenges/count-errors/`,
  `/terminal/`). Workers static assets with `auto-trailing-slash` redirects directory
  paths without a slash. Missing routes serve `dist/404.html` with status `404`.
- Optional subpath builds are supported locally with `ANVESANA_BASE_PATH=/subpath`
  (links, assets, worker/WASM URLs, and progress/terminal scripts use `withBase()`).
  The committed Cloudflare config and `_headers` target the root path; a subpath deploy
  would also need its own header matching prefix and Worker route configuration.

## Local production preview

`app/scripts/static-server.mjs` serves `dist/` with Cloudflare-compatible `_headers`
semantics: rules are sorted by URL pattern, splats apply, detach directives work,
`_headers`/`_redirects` are never served, traversal is rejected, HEAD is supported, and
missing paths return the custom 404 document with `404` status.

```sh
cd app
npm run build
npm run preview:prod            # http://127.0.0.1:4321
# or choose a port:
node scripts/static-server.mjs --port 8080
```

`npm run test:deploy` starts this server on an ephemeral port and verifies the Wrangler
config, base-path helper/config/template checks, `dist/_headers`, meta/header CSP parity,
bundle isolation (each lazy challenge payload is in its own chunk, hidden fixtures never
appear in static HTML or eager scripts), security and cache headers, ETag revalidation,
WASM/xterm MIME types, route serving, custom 404 behavior, trailing-slash redirects,
traversal rejection, HEAD/405 handling, and that `_headers` is not exposed (114/114
checks).

`npm run test:subpath` builds into a temporary directory with `ANVESANA_BASE_PATH=/sub`,
serves the prefixed preview with `static-server.mjs --base /sub`, checks prefixed
routes/assets/headers/404/redirects, and runs Chromium through the challenge lab to prove
the engine loads from `/sub/engine/worker.js` + `/sub/engine/engine.wasm` and runs a
command (35/35 checks).

`npm run test:browser` also runs Playwright Chromium and Firefox against this
production-style server, asserts the CSP/security headers are received, and fails on any
console error or `securitypolicyviolation` event (71/71 checks per browser, including
persisted command history, incremental workspace sync retry, failed-command workspace
sync, and storage-failure notices).

## Cloudflare credentials and secrets

For a local deploy:

```sh
cd app
npx wrangler login          # or set CLOUDFLARE_API_TOKEN + CLOUDFLARE_ACCOUNT_ID
npm run deploy:dry-run      # full npm test, then Wrangler validation without uploading
npm run deploy              # full npm test, then wrangler deploy
```

For the GitHub deploy workflow (`.github/workflows/deploy.yml`), add repository secrets:

- `CLOUDFLARE_API_TOKEN` — a scoped API token with permission to deploy Workers
  (Workers Scripts: Edit on the target account; adjust to your least-privilege policy).
- `CLOUDFLARE_ACCOUNT_ID` — the target Cloudflare account ID.

The workflow uses the `production` GitHub environment, so required reviewers or
environment secrets can be configured there. On `main` pushes touching the app/engine
assets it runs typecheck, unit tests, build, deployment checks, the subpath preview test,
and browser tests in Chromium and Firefox, then a credential preflight, then
`npx wrangler deploy`. Manual dispatch is also enabled. Pull requests never deploy. If the
secrets are missing, the preflight fails with a clear error before Wrangler runs. The
`npm run deploy` and `npm run deploy:dry-run` scripts also run the full `npm test` suite
before invoking Wrangler, so a local CLI deploy cannot skip the gates.

The first deploy creates the assets-only Worker named `anvesana` in the account and
serves it on the account's `workers.dev` subdomain (`workers_dev: true`). If the name is
already taken in that account, change `name` in `app/wrangler.jsonc` before deploying.
No custom domain is configured in this phase.

## Post-deploy smoke checklist

Run this on the first live deployment (and after any header/config change):

1. `curl -sI https://<worker-url>/` shows `200`, `Content-Security-Policy`,
   `Strict-Transport-Security`, `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`,
   and `Cache-Control: public, max-age=0, must-revalidate`.
2. A hashed `/_astro/*.css` response shows `Cache-Control: public, max-age=31536000, immutable`.
3. `curl -sI https://<worker-url>/_headers` returns `404`.
4. A nonexistent path returns `404` with the Anvesana 404 page.
5. Open `/`, a lesson, `/challenges/count-errors/`, and `/terminal/` in Chromium and
   Firefox over HTTPS: engine reaches ready, a terminal command runs, workspace persists
   after reload, and DevTools shows no CSP violations or console errors.
6. Verify `/challenges/count-errors/` on a narrow mobile viewport has no horizontal
   overflow.
7. Safari remains an inherited unverified browser gap (Phase 2 Q-4); do not mark it
   verified from this deployment work.

## Rollback

Revert the commit on `main` and let the deploy workflow redeploy, or list deployments
with `npx wrangler deployments list` and roll back with Wrangler's rollback command
(`npx wrangler rollback --help` for the pinned version's syntax). Static assets are
versioned per deployment, so rollback restores the prior asset set and headers together.

## Honest limits

- Live Cloudflare deployment, `workers.dev` HTTPS serving, and HSTS behavior have not
  been exercised yet; they require account credentials.
- No custom domain, WAF/rate-limiting rules, or uptime monitoring are configured.
- Cloudflare's `_headers` behavior is emulated locally by `scripts/static-server.mjs`;
  `wrangler deploy --dry-run` validates the bundle/config, not live response headers.
- The committed deployment targets the site root. `ANVESANA_BASE_PATH` supports local
  subpath builds and is verified end-to-end by `npm run test:subpath`, but subpath hosting
  on Cloudflare would require matching route and header path configuration that is not
  part of this deployment.
- The app remains anonymous and local-first; there is no server-side telemetry,
  authentication, or remote command execution.
