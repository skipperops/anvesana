# Anvesana Architecture

Anvesana is a static Astro application that runs a Rust WebAssembly engine in the browser. This document describes the application architecture, runtime behavior, persistence boundaries, and known limits.

## Application structure

- **`app/`** — Astro 7 static site with TypeScript strict checking, xterm.js terminal input, and Cloudflare Workers assets configuration.
- **Engine assets** — `app/engine.lock.json` pins the validated `engine.wasm` and `engine.js` by byte count and SHA-256. `app/scripts/sync-assets.mjs` verifies the lock and copies those files plus vendored xterm assets into gitignored `app/public/` at dev/build time. `npm run verify:engine-build` optionally rebuilds the Rust workspace and checks the resulting WASM against the lock without modifying the frozen artifact.
- **Worker supervisor** — `app/engine/worker.js` is app-owned and copied to `app/public/engine/worker.js` during asset sync. It runs the engine in a nested worker, allows one active exec at a time, caches/invalidates pre-exec snapshots, handles interrupts by respawning and restoring the snapshot, forwards response events before the final response, and poisons the session when the inner worker crashes unexpectedly instead of reseeding stale fixtures.
- **Subpath support** — `ANVESANA_BASE_PATH` sets Astro's `base`; routes, assets, worker/WASM URLs, and client navigation use `withBase()`. `ANVESANA_OUT_DIR` directs builds to an alternate output directory.

## Engine lifecycle

- `app/src/lib/engine-client.ts` implements a typed client for boot/ready, init, exec, interrupt, reset, snapshot/restore, validate, `fs.*`, parse, and terminate over the supervised worker. It tracks lifecycle state, rejects pending requests on worker error/crash/termination, rejects readiness waiters on terminate/restart, supports restart, routes streamed events per request, and uses base-aware asset URLs.
- Exec timeouts send a supervisor interrupt and wait for restore acknowledgement before rejecting. Recovery failure hard-fails the client and terminates the worker; non-exec timeouts also fail the client.
- `app/src/lib/engine-session.ts` is the shared single-flight session wrapper: boot, exec, validate, reinit, reset, and restart are mutually exclusive, while interrupt remains available during exec. Busy, failed, and terminated states are explicit.

## Persistence and security boundaries

- `app/src/lib/persistence.ts` is a facade over adapters in `app/src/lib/persistence/`:
  - `validation.ts` — schemas, path safety, size-limited import parsing and preview.
  - `progress.ts` — Local Storage progress writes (challenge passes only after `validate` returns `pass`; lesson completion only from explicit learner action).
  - `history.ts` — bounded command history in Local Storage.
  - `workspace-store.ts` — IndexedDB workspace storage with delete/replaceAll/export and transactional `applyChanges`.
  - `writer-lock.ts` — single-writer lock with read-only second tab.
- Challenge sessions stay memory-only with isolated fixtures; the engine refuses workspace filesystem messages in challenge mode. Challenge passes are not persisted through the workspace adapter.
- `app/src/lib/workspace.ts` synchronizes `/work` to IndexedDB incrementally: it verifies equal-size files by content during prime, checks the engine snapshot hash to catch same-size/same-mtime changes, skips unchanged files, and applies one put/delete changeset per command. The cache advances only after a successful transaction so failed saves retry. Full Terminal syncs after every settled command, including non-zero exits and recoverable errors.
- Local Storage has no cross-tab transaction primitive, so concurrent progress writes from two tabs are last-write-wins within each map; progress export/import can reconcile backups. Workspace files use the separate single-writer lock.
- Hidden fixtures and reference answers are bundled client-side because validation runs in the browser. Lazy loading keeps each challenge payload in its own chunk, but this remains a correctness check, not a security boundary.

## Content and curriculum

- `app/src/content/schema.ts` validates challenge and lesson JSON at load time and defines the central track names.
- `app/src/content/curriculum.ts` validates unique lesson/challenge IDs and orders, track membership, and lesson-to-challenge references.
- Challenge labs lazy-load only their own challenge JSON through `app/src/content/challenge-loader.ts`; progress summaries derive totals from page DOM badges instead of importing full catalogs into client scripts.
- Hints render through the plain-text inline-code tokenizer in `app/src/lib/rich-text.ts`; no template uses `set:html`.

## User interface and routes

- `/` — curriculum overview by track, local progress summary, and links to lessons, labs, and Full Terminal.
- `/lessons/` and `/lessons/[id]/` — lesson index and reader with objectives, examples, key points, local completion tracking, and practice links. Storage failures are surfaced without changing the rendered completion state.
- `/challenges/` — challenge list, related lessons, progress export, and preview-based import with schema/size validation.
- `/challenges/[id]/` — split-pane guided lab with an instruction brief and resizable terminal pane, running elapsed time, Stop, Reset, and a check-only answer box auto-filled from the last terminal command. Result-based validation writes progress only after a validated pass.
- `/terminal/` — Full Terminal with direct shell input, starter workspace files, incremental IndexedDB persistence across reloads, persisted command history, elapsed timer, Stop, Reset, visible sync/persistence failure notices, read-only second-tab behavior, and workspace JSON export/import preview.
- Both labs use `app/src/lib/lab-runtime.ts` for engine session ownership, xterm shell attachment, single-flight operations, busy/elapsed state, streaming, interrupt, and DOM state attributes. Shared progress helpers live in `app/src/lib/progress-ui.ts` and `app/src/lib/progress-transfer.ts`.
- Styles are ordered files under `app/src/styles/` imported by `global.css`. The layout uses a warm-ink editorial visual system; lesson prose and lists remain readable on mobile without horizontal overflow while interactive terminals are desktop-oriented.

## Deployment and security headers

- `app/wrangler.jsonc` configures an assets-only Cloudflare Worker named `anvesana` serving `dist/` with `auto-trailing-slash` and `404-page` handling.
- `app/src/lib/security-headers.mjs` is the single source for the CSP and security headers. The layout renders the meta CSP and the Astro build integration writes `dist/_headers`. The policy uses `'self'` sources plus `'wasm-unsafe-eval'` (required to instantiate the module), no `unsafe-eval`, no remote origins, no inline scripts, and adds `frame-ancestors 'none'` in the HTTP header. Fingerprinted `/_astro/*` assets receive immutable one-year caching; unhashed HTML, engine, worker, and xterm assets revalidate.
- `app/scripts/static-server.mjs` is a local production preview applying `dist/_headers` with Cloudflare-compatible matching, splat, and detach behavior. It serves the custom 404 page, redirects directory paths to trailing slash, supports HEAD/ETag, and rejects traversal.
- `app/scripts/build-engine.mjs` backs `npm run verify:engine-build`. CI workflows run typecheck, unit tests, build, deployment checks, the subpath preview test, and Chromium/Firefox browser tests; the deploy workflow runs the same checks and deploys `main` when Cloudflare secrets are configured. See [deployment.md](deployment.md).

## Known limitations

- The application consumes the pinned engine artifact from `poc/harness/`; promoting the Rust crates into an application-owned build and removing asset sync indirection is a follow-up.
- Engine WASM is synchronous and returns command events in the final dispatch response; true mid-command streaming requires engine changes.
- `fsDiff` is empty in the current engine and is not relied on; workspace sync compares directory metadata and changed file contents.
- Only five seed lessons and five seed challenges across four tracks exist; authoring templates, more advanced scenarios, and a content review workflow are follow-ups.
- Progress export/import and workspace backup/restore are implemented.
- Live Cloudflare deployment and first-deploy smoke checks require Cloudflare credentials and remain pending.
- Historical Phase 2 open items remain recorded in the [failure ledger](failure-ledger.md): C1/TA ratification, `uu_cat` TA compile gap, `awk-rs` gate outcome with `eawk` selected, partial TB browser WASI shim, Safari untested, and uncalibrated performance thresholds.
