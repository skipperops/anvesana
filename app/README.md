# Anvesana App

Phase 3 MVP foundation: Astro static site + shared WebAssembly engine lab UI.

## Requirements

- Node.js `>=22.23.4` (Astro 7)
- Validated PoC engine files in `../poc/harness/` and vendored xterm assets in
  `../poc/harness/vendor/xterm/` (present in the repository).
- Optional: Rust toolchain with the `wasm32-unknown-unknown` target for
  `npm run verify:engine-build`.

## Commands

```sh
npm install
npm run dev          # sync assets + Astro dev server
npm run typecheck    # sync assets + astro check / TypeScript diagnostics
npm run build        # sync assets + static build in dist/
npm run test:unit    # asset lock, content/engine, persistence, safety, engine client,
                     # engine session, worker supervisor, workspace sync, lab runtime
npm run test:deploy  # build output, bundle isolation, _headers/CSP, production HTTP checks
npm run test:subpath # subpath build + prefixed preview + Chromium engine smoke
npm run test:browser # Playwright Chromium + Firefox smoke against production-style preview
npm test             # unit + typecheck + build + deployment + subpath + browser
npm run preview:prod # serve dist/ with dist/_headers applied (Cloudflare-compatible)
npm run verify:engine-build # optional Rust rebuild + hash check against engine.lock.json
npm run deploy:dry-run # full npm test, then Wrangler static-assets validation without uploading
npm run deploy       # full npm test, then deploy to Cloudflare Workers static assets (needs credentials)
```

### Engine assets and supervisor

`app/engine.lock.json` pins the validated Phase 2 engine artifact (`engine.wasm` and
`engine.js`) by byte count and SHA-256. `npm run sync:assets` verifies those hashes and
copies the exact files from `../poc/harness/` into gitignored `app/public/engine/`; it
never rebuilds or mutates the validated artifact.

The worker supervisor is **app-owned** at `app/engine/worker.js` and is copied to
`app/public/engine/worker.js` by the same sync. This keeps the frozen Phase 2
`poc/harness/worker.js` untouched while the app supervisor adds single-active-exec
guards, pre-exec snapshot caching/restoration, planned respawn/restore on interrupt,
response-event forwarding before the final response, and fail-closed poisoning when the
inner engine crashes unexpectedly (so stale init fixtures can never roll back newer
IndexedDB workspace state). `npm run verify:engine-build` is an optional reproducibility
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
  requests, supports worker restart, routes streamed events per request, has base-aware
  worker/WASM URLs, and recovers an exec timeout by sending a supervisor interrupt and
  waiting for restore acknowledgement before rejecting; non-exec timeouts and failed
  recovery hard-fail the client instead of leaving a ready client over a live command.
  `src/lib/engine-session.ts` adds single-flight boot/exec/validate/reinit/reset/restart
  with explicit busy/failed/terminated states shared by all labs.
- **Terminal UX:** commands show a running elapsed timer, streamed events are printed
  once without duplicating the final response, command history is persisted in Local
  Storage (`anvesana.command-history.v1`) and restored across reloads, and workspace
  sync or progress-storage failures are surfaced in the page notice instead of failing
  silently.
- **Incremental workspace sync:** `WorkspaceSync` lists `/work` metadata, verifies
  equal-size files at prime time by reading contents, uses the engine snapshot hash to
  catch same-size/same-mtime content changes, skips unchanged files, reads only changed
  files, and applies a single IndexedDB put/delete changeset per command. The cache
  advances only after the transaction succeeds, so failed saves retry on the next
  command. The Full Terminal synchronizes after every settled command, including non-zero
  exits and recoverable timeout/error paths, while skipping only failed/terminated
  sessions.
- **Shared lab runtime:** `src/lib/lab-runtime.ts` owns the engine session, xterm shell,
  busy/elapsed state, streaming, interrupt, and single-flight operations for both
  challenge and Full Terminal pages. Pages only supply domain hooks (validation,
  workspace persistence, backups).
- **Content safety and lazy loading:** authored challenge and lesson JSON is validated at
  load time by `src/content/schema.ts`, tracks come from one central `TRACKS` definition,
  and `src/content/curriculum.ts` verifies unique IDs/orders, track membership, and
  lesson-to-challenge references. Challenge labs lazy-load only their own challenge JSON
  through `src/content/challenge-loader.ts` (Vite emits one chunk per challenge); page
  scripts derive progress totals from DOM badges instead of importing full catalogs.
  Hidden fixtures and reference solutions still ship client-side for grading, which is a
  correctness check, not a security boundary. Hints render through a plain-text
  inline-code tokenizer rather than `set:html`.
- **Persistence adapters:** the public `src/lib/persistence.ts` facade re-exports split
  adapters under `src/lib/persistence/` (`validation`, `progress`, `history`,
  `workspace-store`, `writer-lock`) so Local Storage progress/history, IndexedDB
  workspace storage, and tab locking stay on their D-6 boundaries.
- **Shared UI state:** progress rendering and progress export/import live in shared
  modules (`src/lib/progress-ui.ts`, `src/lib/progress-transfer.ts`) rather than being
  duplicated per page. Styles are split into ordered files under `src/styles/`.

## Security and persistence boundaries

- The engine WASM artifact is unchanged from the PoC: TA, zero host imports.
- Challenge sessions use mode `challenge` with isolated in-memory fixtures; the
  IndexedDB workspace bridge is never passed to the challenge Worker.
- Progress is Local Storage written by the UI: challenge passes only after `validate`
  returns `pass`, and lesson completion only from explicit learner action. Progress
  export/import carries both maps and reports storage failures. Local Storage has no
  cross-tab transaction primitive, so concurrent progress writes from two tabs are
  last-write-wins within each map; the versioned export/import can reconcile backups.
  Workspace files are separately protected by the single-writer lock.
- Workspace files live in IndexedDB through the UI/workspace bridge; a second tab
  is read-only via the single-writer lock. Workspace export/import uses the same
  schema, path-safety, size-limit, and preview checks before replacing files.
- Hidden fixtures are bundled client-side for validation; as documented in the
  PoC plan they are a correctness check, not a security boundary.

## Base path

The default build targets `/`. Set `ANVESANA_BASE_PATH` (for example
`ANVESANA_BASE_PATH=/anvesana npm run build`) to emit a subpath build; routes, assets,
xterm links, worker/WASM URLs, and the client progress/terminal scripts use the shared
`withBase()` helper. `ANVESANA_OUT_DIR` can direct the build into a temporary directory
(used by `npm run test:subpath`, which builds under `/sub`, serves the prefixed preview,
and runs a real Chromium lab command through the prefixed worker/WASM URLs). The
Cloudflare deployment config and production `_headers` remain root-targeted.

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
  and bundle-isolation checks, the subpath preview test, and a Wrangler dry run before
  Chromium/Firefox browser tests. `.github/workflows/deploy.yml` runs the same checks and
  deploys `main` when `CLOUDFLARE_API_TOKEN` and `CLOUDFLARE_ACCOUNT_ID` secrets exist.
  `npm run deploy` and `npm run deploy:dry-run` run the full `npm test` suite first so a
  direct CLI deploy cannot bypass the gates. No live deployment has been made yet.

See [`../docs/phase-3-mvp-foundation.md`](../docs/phase-3-mvp-foundation.md) and
[`../docs/deployment.md`](../docs/deployment.md) for scope, verification results,
deployment steps, and remaining work.
