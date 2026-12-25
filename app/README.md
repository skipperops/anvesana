# Anvesana App

Astro static application and shared WebAssembly engine lab interface for Anvesana.

## Requirements

- Node.js `>=22.23.4` (Astro 7)
- Validated engine files in `../poc/harness/` and vendored xterm assets in `../poc/harness/vendor/xterm/` (present in the repository).
- Optional: Rust toolchain with the `wasm32-unknown-unknown` target for `npm run verify:engine-build`.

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

## Routes

- `/` — landing page, curriculum tracks, local progress summary
- `/lessons/` — lesson index grouped by track with linked practice labs
- `/lessons/[id]/` — lesson reader with local completion tracking and practice links
- `/challenges/` — challenge list, related lessons, progress export/import preview
- `/challenges/[id]/` — split-pane guided challenge lab with direct terminal shell input and check-only answer box
- `/terminal/` — Full Terminal with direct shell input, IndexedDB workspace sync, persisted command history, workspace JSON export/import preview, and writer lock
- `/404.html` — custom static not-found page served by the host for missing routes

## Engine assets

`engine.lock.json` pins the validated engine artifact (`engine.wasm` and `engine.js`) by byte count and SHA-256. `npm run sync:assets` verifies those hashes and copies the exact files from `../poc/harness/` into gitignored `public/engine/`; it never rebuilds or mutates the validated artifact.

The worker supervisor is app-owned at `engine/worker.js` and copied to `public/engine/worker.js` by the same sync. It adds single-active-exec guards, pre-exec snapshot caching and restoration, planned respawn/restore on interrupt, response-event forwarding before the final response, and fail-closed poisoning when the inner engine crashes unexpectedly. `npm run verify:engine-build` optionally rebuilds the Rust workspace and verifies the resulting WASM hash against the lock without changing `../poc/harness/engine.wasm`.

Vendored xterm assets are copied from `../poc/harness/vendor/xterm/` into `public/vendor/xterm/`. Generated `public/` files and `dist/` are gitignored.

## Runtime behavior

- **Engine lifecycle:** `src/lib/engine-client.ts` exposes typed responses and shared lifecycle state, rejects pending requests on worker error/crash/termination, times out requests, supports worker restart, routes streamed events per request, uses base-aware worker/WASM URLs, and recovers exec timeouts via supervisor interrupt/restore before rejecting. Non-exec timeouts and failed recovery fail the client. `src/lib/engine-session.ts` adds single-flight boot/exec/validate/reinit/reset/restart with explicit busy/failed/terminated states.
- **Terminal UX:** commands show a running elapsed timer, streamed events are printed once without duplicating the final response, command history is persisted in Local Storage (`anvesana.command-history.v1`) and restored across reloads, and sync or progress-storage failures are surfaced in page notices.
- **Workspace sync:** `src/lib/workspace.ts` lists `/work` metadata, verifies equal-size files at prime time by reading contents, uses the engine snapshot hash to catch same-size/same-mtime changes, skips unchanged files, reads only changed files, and applies one IndexedDB put/delete changeset per command. The cache advances only after a successful transaction, so failed saves retry on the next command. Full Terminal syncs after every settled command, including non-zero exits and recoverable error paths.
- **Shared lab runtime:** `src/lib/lab-runtime.ts` owns the engine session, xterm shell, busy/elapsed state, streaming, interrupt, and single-flight operations for both challenge and Full Terminal pages. Pages supply domain hooks for validation, workspace persistence, and backups.
- **Content loading:** `src/content/schema.ts` validates challenge and lesson JSON at load time and owns the central `TRACKS` definition; `src/content/curriculum.ts` verifies unique IDs/orders, track membership, and lesson-to-challenge references. Challenge labs lazy-load only their own JSON through `src/content/challenge-loader.ts`. Hints render through a plain-text inline-code tokenizer rather than `set:html`.
- **Persistence adapters:** `src/lib/persistence.ts` re-exports split adapters under `src/lib/persistence/` (`validation`, `progress`, `history`, `workspace-store`, `writer-lock`) so Local Storage progress/history, IndexedDB workspace storage, and tab locking stay on separate boundaries.
- **Shared UI state:** progress rendering and export/import live in `src/lib/progress-ui.ts` and `src/lib/progress-transfer.ts`. Styles are split into ordered files under `src/styles/`.

## Security and persistence boundaries

- The engine is a single-threaded WebAssembly module with zero host imports.
- Challenge sessions use mode `challenge` with isolated in-memory fixtures; the IndexedDB workspace bridge is never passed to the challenge worker.
- Progress is Local Storage written by the UI: challenge passes only after `validate` returns `pass`, and lesson completion only from explicit learner action. Progress export/import carries both maps and reports storage failures. Concurrent progress writes from two tabs are last-write-wins within each map; export/import can reconcile backups.
- Workspace files live in IndexedDB through the UI/workspace bridge; a second tab is read-only via the single-writer lock. Workspace export/import uses schema, path-safety, size-limit, and preview checks before replacing files.
- Hidden fixtures are bundled client-side for validation; they are a correctness check, not a security boundary.
- Security headers: `src/lib/security-headers.mjs` is the single source for the HTTP header policy; the layout renders the meta CSP and the build writes `dist/_headers`. The policy uses `'self'` sources plus `'wasm-unsafe-eval'`, with no `unsafe-eval`, no remote origins, and immutable caching only for fingerprinted `/_astro/*`.

## Base path

The default build targets `/`. Set `ANVESANA_BASE_PATH` (for example `ANVESANA_BASE_PATH=/anvesana npm run build`) to emit a subpath build; routes, assets, xterm links, worker/WASM URLs, and client scripts use the shared `withBase()` helper. `ANVESANA_OUT_DIR` can direct output to a temporary directory, used by `npm run test:subpath`. The Cloudflare deployment config and production `_headers` target the root path.

## Deployment

- Target: Cloudflare Workers static assets (`wrangler.jsonc`, assets-only Worker serving `dist/`). `wrangler` is pinned in devDependencies.
- `scripts/static-server.mjs` is a local production preview that applies `dist/_headers` with Cloudflare semantics; deployment and browser tests run against it.
- CI: `.github/workflows/app.yml` runs typecheck, unit tests, build, deployment/header and bundle-isolation checks, the subpath preview test, and a Wrangler dry run before Chromium/Firefox browser tests. `.github/workflows/deploy.yml` runs the same checks and deploys `main` when `CLOUDFLARE_API_TOKEN` and `CLOUDFLARE_ACCOUNT_ID` repository secrets exist.
- `npm run deploy` and `npm run deploy:dry-run` run the full `npm test` suite before invoking Wrangler, so direct CLI deploys cannot bypass the gates.

See [`../docs/architecture.md`](../docs/architecture.md) and [`../docs/deployment.md`](../docs/deployment.md) for architecture details, deployment steps, and remaining work.
