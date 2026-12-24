# Anvesana App

Phase 3 MVP foundation: Astro static site + shared WebAssembly engine lab UI.

## Requirements

- Node.js `>=22.23.4` (Astro 7)
- Validated PoC engine files in `../poc/harness/` and vendored xterm assets in
  `../poc/harness/vendor/xterm/` (present on this branch).
- Optional: Rust toolchain with the `wasm32-unknown-unknown` target for
  `npm run verify:engine-build`.

## Commands

```sh
npm install
npm run dev          # sync assets + Astro dev server
npm run typecheck    # sync assets + astro check / TypeScript diagnostics
npm run build        # sync assets + static build in dist/
npm run test:unit    # asset lock, content/engine, persistence, safety, engine client, workspace sync
npm run test:deploy  # build output, _headers/CSP, and production-style HTTP checks
npm run test:browser # Playwright Chromium + Firefox smoke against production-style preview
npm test             # unit + typecheck + build + deployment checks + browser
npm run preview:prod # serve dist/ with dist/_headers applied (Cloudflare-compatible)
npm run verify:engine-build # optional Rust rebuild + hash check against engine.lock.json
npm run deploy:dry-run # build + Wrangler static-assets validation without uploading
npm run deploy       # build + deploy to Cloudflare Workers static assets (needs credentials)
```

### Engine assets and supervisor

`app/engine.lock.json` pins the validated Phase 2 engine artifact (`engine.wasm` and
`engine.js`) by byte count and SHA-256. `npm run sync:assets` verifies those hashes and
copies the exact files from `../poc/harness/` into gitignored `app/public/engine/`; it
never rebuilds or mutates the validated artifact.

The worker supervisor is **app-owned** at `app/engine/worker.js` and is copied to
`app/public/engine/worker.js` by the same sync. This keeps the frozen Phase 2
`poc/harness/worker.js` untouched while the app supervisor adds crash cleanup, fixture
preservation across respawns, re-initialization after unexpected inner-worker loss, and
response-event forwarding. `npm run verify:engine-build` is an optional reproducibility
check that builds the Rust workspace and compares the resulting WASM hash with the lock
without changing `poc/harness/engine.wasm`.

Vendored xterm assets are copied from `poc/harness/vendor/xterm/` into
`app/public/vendor/xterm/`. Generated `public/` files and `dist/` are gitignored.

## Routes

- `/` — landing page, curriculum tracks, local progress summary
- `/lessons/` — lesson index grouped by track with linked labs
- `/lessons/[id]/` — lesson reader with local completion tracking and practice links
- `/challenges/` — challenge list, related lessons, progress export/import preview
- `/challenges/[id]/` — split-pane guided challenge lab: type commands directly in the
  terminal shell; the answer box only checks the submitted command (stop/reset/check)
- `/terminal/` — Full Terminal with direct shell input, incremental IndexedDB workspace
  sync, persisted command history, workspace JSON export/import preview, and writer lock
- `/404.html` — custom static not-found page served by the host for missing routes

## Runtime behavior and hardening

- **Engine lifecycle:** `src/lib/engine-client.ts` exposes typed responses and a shared
  lifecycle state, rejects pending requests on worker error/crash/termination, times out
  requests, supports worker restart, routes streamed events per request, and uses
  base-aware worker/WASM URLs. `src/lib/engine-session.ts` wraps boot/exec/validate/
  reinit/restart for both lab pages.
- **Terminal UX:** commands show a running elapsed timer, streamed events are printed
  once without duplicating the final response, command history is persisted in Local
  Storage (`anvesana.command-history.v1`) and restored across reloads, and workspace
  sync or progress-storage failures are surfaced in the page notice instead of failing
  silently.
- **Incremental workspace sync:** `WorkspaceSync` lists `/work` metadata, skips unchanged
  files, reads only changed files, and applies a single IndexedDB put/delete changeset
  per command. The cache advances only after the transaction succeeds, so failed saves
  retry on the next command.
- **Content safety:** authored challenge and lesson JSON is validated at load time by
  `src/content/schema.ts`; hints render through a plain-text inline-code tokenizer rather
  than `set:html`.
- **Shared UI state:** progress rendering and progress export/import live in shared
  modules (`src/lib/progress-ui.ts`, `src/lib/progress-transfer.ts`) rather than being
  duplicated per page. Styles are split into ordered files under `src/styles/`.

## Security and persistence boundaries

- The engine WASM artifact is unchanged from the PoC: TA, zero host imports.
- Challenge sessions use mode `challenge` with isolated in-memory fixtures; the
  IndexedDB workspace bridge is never passed to the challenge Worker.
- Progress is Local Storage written by the UI: challenge passes only after `validate`
  returns `pass`, and lesson completion only from explicit learner action. Progress
  export/import carries both maps and reports storage failures.
- Workspace files live in IndexedDB through the UI/workspace bridge; a second tab
  is read-only via the single-writer lock. Workspace export/import uses the same
  schema, path-safety, size-limit, and preview checks before replacing files.
- Hidden fixtures are bundled client-side for validation; as documented in the
  PoC plan they are a correctness check, not a security boundary.

## Base path

The default build targets `/`. Set `ANVESANA_BASE_PATH` (for example
`ANVESANA_BASE_PATH=/anvesana npm run build`) to emit a subpath build; routes, assets,
xterm links, worker/WASM URLs, and the client progress/terminal scripts use the shared
`withBase()` helper. The Cloudflare deployment config and production `_headers` remain
root-targeted.

## Deployment

- Target: Cloudflare Workers static assets (`wrangler.jsonc`, assets-only Worker serving
  `dist/`). `wrangler` is pinned in devDependencies.
- Security policy lives in `src/lib/security-headers.mjs`: the Astro layout renders the
  meta CSP and the build integration writes `dist/_headers` from the same constants.
  Headers include strict CSP (`'self'` + `'wasm-unsafe-eval'`, no remote origins),
  HSTS, `nosniff`, `X-Frame-Options: DENY`, COOP/CORP, Permissions-Policy, and immutable
  caching only for fingerprinted `/_astro/*`.
- `scripts/static-server.mjs` is a local production preview that applies `_headers` with
  Cloudflare semantics; deployment and browser tests run against it.
- CI: `.github/workflows/app.yml` runs typecheck, unit tests, build, deployment/header
  checks, and a Wrangler dry run before Chromium/Firefox browser tests.
  `.github/workflows/deploy.yml` runs the same checks and deploys `main` when
  `CLOUDFLARE_API_TOKEN` and `CLOUDFLARE_ACCOUNT_ID` secrets exist. No live deployment has
  been made yet.

See [`../docs/phase-3-mvp-foundation.md`](../docs/phase-3-mvp-foundation.md) and
[`../docs/deployment.md`](../docs/deployment.md) for scope, verification results,
deployment steps, and remaining work.
