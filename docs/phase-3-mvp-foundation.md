# Anvesana Phase 3 MVP Foundation (2026-12-24)

Status: **Foundation slice implemented on branch `mvp/foundation`**, including the
architecture-review hardening pass. This starts the post-M5 roadmap item "repository
foundation, engine MVP, lab UI, content, progress, hardening, and deployment" without
changing the Phase 2 PoC acceptance record, the validated engine artifact, or the frozen
corpus.

## Scope delivered

### Repository and build foundation
- New `app/` Astro 7 static application with TypeScript strict configuration, pinned
  dependencies (`astro` 7.5.3, `playwright` 1.66.1, `typescript` 5.9.3,
  `@astrojs/check` 0.9.12, `esbuild` 0.28.2), lockfile, and CI workflow
  `.github/workflows/app.yml` (Node 24, typecheck, unit tests, build, deployment checks,
  Wrangler dry run, Chromium + Firefox tests).
- `app/engine.lock.json` pins the validated TA artifact (`engine.wasm`, `engine.js`) by
  bytes and SHA-256. `app/scripts/sync-assets.mjs` verifies the lock and copies the exact
  files from `poc/harness/` plus vendored xterm assets into gitignored `app/public/`.
  The app consumes the exact committed artifact, not a divergent rebuild.
- The worker supervisor is app-owned at `app/engine/worker.js` (copied to
  `app/public/engine/worker.js` during sync), so hardening the app supervisor never
  mutates the frozen Phase 2 `poc/harness/worker.js` evidence artifact.
- `app/scripts/build-engine.mjs` (optional `npm run verify:engine-build`) rebuilds the
  Rust engine and verifies the resulting WASM matches `engine.lock.json` without writing
  to the frozen PoC artifact.
- Optional subpath builds: `ANVESANA_BASE_PATH` feeds Astro's `base`, and routes, assets,
  worker/WASM URLs, and links use the shared `withBase()` helper.
- New documentation and app bootstrap instructions (`app/README.md`, this file).

### Shared engine integration and lifecycle resilience
- `app/src/lib/engine-client.ts` implements a typed client for the language-neutral
  Engine Contract over the supervised Web Worker: boot/ready, init, exec, interrupt,
  reset, snapshot/restore, validate, fs.*, parse, and terminate. It tracks lifecycle
  state, times out requests, rejects pending requests on worker error/crash/termination,
  rejects pending readiness waiters on terminate/restart, supports worker restart, routes
  response events to per-request callbacks, and builds base-aware worker/WASM URLs.
- `app/src/lib/engine-session.ts` provides the shared boot/exec/validate/reinit/restart
  lifecycle wrapper used by both lab pages.
- App-owned `app/engine/worker.js` hardens the supervisor: preserves the last session
  fixtures across respawns, drops dead inner workers and rejects their pending calls on
  crash, re-initializes after unexpected inner-worker loss, resets cleanly on
  re-init/reset, and forwards response events before the final response.
- Challenge and workspace pages use the same synced WASM artifact; mode differences
  are configuration messages only.
- `app/src/lib/persistence.ts` implements the progress and workspace boundaries:
  schema-validated Local Storage progress, validated/size-limited/path-safe import
  parsing with preview, IndexedDB workspace store with delete/replaceAll/export and
  transactional `applyChanges`, command-history load/save, and the single-writer lock
  with read-only second tab.
- `app/src/lib/workspace.ts` lists `/work` metadata and incrementally synchronizes files
  to IndexedDB: unchanged size/mtime entries skip `fsRead`, changed files use one minimal
  put/delete changeset transaction, and the cache advances only after a successful commit
  so failed saves retry on the next command.

### Content foundation and safety
- Five seed guided challenges under `app/src/content/challenges/`:
  `count-errors`, `extract-users`, `sum-column`, `department-report`, and
  `shell-threshold`.
- Each challenge includes learner metadata (title, difficulty, track, summary,
  description, objectives, progressive hints), embedded visible and hidden fixtures,
  normalization, reference solutions, and valid alternatives. Fixtures and
  expectations are carried from the frozen PoC grading catalog so existing validation
  evidence applies; learner-facing copy and structure are app-owned.
- Five seed lessons under `app/src/content/lessons/`:
  `pipes-redirection-and-exit-status`, `reading-logs-with-grep`,
  `cut-fields-and-delimiters`, `awk-records-and-totals`, and
  `shell-loops-and-tests`. Each lesson has objectives, ordered prose sections with
  command examples, callouts, key points, and links to the guided labs it prepares.
- `app/src/content/schema.ts` validates challenge and lesson JSON at load time;
  `challenges.ts` and `lessons.ts` assert validity and build base-aware paths.
- Authored hints render through the plain-text inline-code tokenizer
  (`app/src/lib/rich-text.ts`) instead of `set:html`; no Astro template uses `set:html`.

### Lab UI and terminal UX
- `/` landing page with the ordered curriculum by track, local progress summary, and
  links into lessons, labs, and the Full Terminal.
- `/lessons/` lesson index with per-lesson progress and linked labs.
- `/lessons/[id]/` lesson reader with a sticky course sidebar, structured objectives,
  examples, key points, lesson completion (Local Storage), and links to practice labs.
  Storage failures are surfaced and do not flip the rendered completion state.
- `/challenges/` list with per-challenge progress, related lessons, progress export,
  and preview-based import with schema/size validation (including lesson records).
- `/challenges/[id]/` guided lab redesigned as a split-pane workspace: an instruction
  brief (task, objectives, mounted files, hints, read-first links) beside a
  full-height terminal pane, with a pointer/keyboard-resizable divider, engine status,
  elapsed running time, Stop (supervisor interrupt), Reset session (restarts a failed
  worker), and a dedicated Check answer box. Commands are typed directly into the
  terminal shell (local echo, cursor editing, history); the check box only validates an
  answer command and is auto-filled from the last command run in the terminal.
  Result-based validation writes Local Storage progress only after a validated pass, and
  reports progress-save failure while still showing the pass.
- `/terminal/` Full Terminal with the same workspace framing and interactive terminal
  shell input (local echo, cursor editing, history, Ctrl+C interrupt), xterm.js,
  starter workspace files, incremental IndexedDB persistence across reloads, persisted
  command history, running elapsed timer, Stop, Reset workspace (restarting a failed
  worker), visible sync/persistence failure notices with retry on the next command, and
  read-only second-tab behavior through the writer lock.
- Full Terminal workspace backup/restore: export `/work` as a versioned JSON file
  (`anvesana.workspace.v1`), and import with schema/path/size validation, a file/byte
  preview, explicit confirmation, and replacement of both IndexedDB and the live
  engine workspace. Imports are disabled in read-only second tabs.
- Shared progress rendering and import/export helpers live in
  `app/src/lib/progress-ui.ts` and `app/src/lib/progress-transfer.ts`; shared DOM and
  path helpers live in `app/src/lib/dom.ts` and `app/src/lib/paths.ts`.
- Deliberate warm-ink editorial visual system (serif display headings, mono labels,
  ember accent, flat hairline panels) with an original split-lab layout inspired by
  browser lab products rather than copied from them. Styles are split into ordered files
  under `app/src/styles/` imported by `global.css`.
- Responsive layout: lesson prose and challenge lists remain usable at mobile widths
  without horizontal overflow; interactive terminals remain desktop-oriented.
- Custom static `404.html` page for missing routes.

### Deployment hardening
- Cloudflare Workers static-assets configuration (`app/wrangler.jsonc`) with the pinned
  Wrangler dev dependency, assets-only Worker serving `dist/`, trailing-slash handling,
  and `404-page` not-found handling.
- Shared security policy (`app/src/lib/security-headers.mjs`) renders both the HTML meta
  CSP and the generated `dist/_headers`: strict `default-src 'self'`, scripts limited to
  self plus `'wasm-unsafe-eval'`, same-origin workers/connect, no remote origins, no
  `unsafe-eval` or inline script, plus `frame-ancestors 'none'`, HSTS, `nosniff`,
  `X-Frame-Options: DENY`, COOP/CORP, Referrer-Policy, Permissions-Policy, and
  `_headers` suppression for `_headers`/`_redirects`.
- Immutable one-year caching only for fingerprinted `/_astro/*`; unhashed engine, worker,
  HTML, and xterm assets use revalidating cache.
- `app/scripts/static-server.mjs` production preview applies `dist/_headers` with
  Cloudflare-compatible matching/splat/detach behavior, serves the custom 404 page,
  redirects directory paths to trailing slash, supports HEAD/ETag, and rejects traversal.
- `npm run test:deploy` validates Wrangler config, generated headers, CSP parity in built
  pages, base-path helper/template checks, and production-style HTTP responses. Browser
  tests run against this production-header server and assert received security headers
  and zero CSP violations.
- CI `app.yml` runs typecheck, deployment checks, and a Wrangler dry run. `deploy.yml`
  runs the full test suite and deploys `main` (or manual dispatch) via `wrangler deploy`
  when `CLOUDFLARE_API_TOKEN` and `CLOUDFLARE_ACCOUNT_ID` secrets are configured.
  Deployment runbook and post-deploy smoke checklist: `docs/deployment.md`.

## Verification

Executed on 2026-12-24 before commit:

- `npm run test:assets`: **11/11** — locked PoC engine assets match `engine.lock.json`
  and are byte-identical in `app/public/engine/`, the synced worker matches the
  app-owned `app/engine/worker.js` and is distinct from the frozen PoC worker, xterm
  assets match sources, and `engine.wasm` matches the committed TA manifest.
- `npm run test:content`: **133/133** — challenge and lesson schema checks, lesson
  practice-reference integrity, plus every reference solution and valid alternative
  accepted by the real WASM engine on visible and hidden fixtures; wrong commands
  rejected; `echo 3` classified as `hard_coded_output` on `count-errors`.
- `npm run test:persistence`: **41/41** — path safety, schema validation (progress
  including lesson records), import preview/limits, progress write-on-pass rules,
  lesson completion/undo, corrupt storage reset, quota failure.
- `npm run test:safety`: **12/12** — all seed fixtures validate at runtime, malformed
  challenge/lesson fixtures report broken fields, assertions label errors, inline-code
  tokenizer keeps hostile markup literal and handles unmatched backticks, no `set:html`
  templates, and hints use the safe tokenizer.
- `npm run test:engine`: **38/38** — mock-Worker lifecycle coverage: boot/ready metadata,
  base-aware asset URLs, worker error/crash rejecting pending requests and marking failed,
  request timeout cleanup without poisoning the client, per-request event routing and
  orphan fallback, single fatal-id isolation, restart replacing the worker and rejecting
  old pending/readiness waiters, terminate rejection, and constructor failure.
- `npm run test:workspace`: **19/19** — nested listing/full read helpers, metadata-only
  sync for unchanged files, single changed-file read/write transaction, combined
  add+delete transaction, failed-save cache rollback and retry, and prime/reset cache
  behavior.
- `npm run typecheck`: **0 errors, 0 warnings, 0 hints** across 42 Astro/TypeScript files
  (`astro check`).
- `npm run build`: 15 static pages generated (including `404.html` and generated
  `dist/_headers`). A subpath build with `ANVESANA_BASE_PATH=/anvesana` was also verified
  to emit prefixed links, assets, and worker URLs.
- `npm run test:deploy`: **92/92** — Wrangler config, base-path helper/config/template
  checks, generated `_headers` parity and policy shape, meta-CSP parity in every built
  page type, production-style HTTP checks for security/cache/ETag/MIME headers, all built
  routes, custom 404 status/body, trailing-slash redirect, `_headers` not served,
  traversal rejected, HEAD and 405 handling. `wrangler deploy --dry-run` (Wrangler
  4.177.0) also succeeds reading 52 assets from `dist/`.
- `npm run test:browser`: **70/70 Chromium and 70/70 Firefox**, zero console errors —
  production security headers received and zero CSP violation events on home, challenge
  lab, Full Terminal, and 404 page; home/list/progress, lesson reader and completion
  persistence plus lesson-save failure surfacing, 404 status and recovery links,
  challenge lab split-pane layout and divider resize, direct terminal shell input with
  stdout in xterm and auto-filled check box, failed check does not record progress,
  hard-coded attempt rejected, correct answer accepted and survives reload plus
  challenge-save failure surfacing, Full Terminal direct shell input, command history
  persistence and restoration/execution after reload, elapsed running state, IndexedDB
  workspace survival across reload, workspace export download, unsafe import rejection,
  import preview + confirmation replacing the live workspace and surviving reload,
  simulated IndexedDB save failure surfaced and cleared after retry succeeds, second tab
  read-only shell disabled, import disabled, and ignoring typed input, then writer
  promotion after first tab closes, mobile no-overflow checks across lessons, labs, and
  home.

The CI workflows run the same sequence (typecheck included), add the Wrangler dry run,
and upload `app/tests/mvp-result.json`.

## Boundaries and honest limits

- The app still consumes the PoC-built `poc/harness/engine.wasm`; promoting the Rust
  crates into an application workspace build and removing the asset sync indirection is
  a follow-up. `npm run verify:engine-build` verifies reproducibility against the lock
  but does not replace the synced artifact.
- Engine WASM is synchronous and returns command events in the final dispatch response;
  the client/worker event plumbing can forward events as they are emitted, but true
  mid-command streaming still requires engine changes.
- `fsDiff` is empty in the current engine and is not relied on; workspace sync compares
  directory metadata and reads changed file contents.
- Hidden fixtures/reference answers ship in the client bundle because grading runs
  client-side; this is documented as a correctness check, not a security boundary.
  Challenge sessions still have no persistence adapter and the engine refuses workspace
  fs messages in challenge mode.
- Only five seed lessons and five seed challenges across four tracks (one lesson-only
  fundamentals track) exist. Content authoring templates, more advanced scenarios, and
  content review workflow are next.
- Progress export/import and workspace backup/restore UI are implemented.
- Deployment configuration, production headers/CSP, local production-parity preview,
  deployment checks, base-path support, and the Cloudflare deploy workflow are
  implemented and tested locally. **A live Cloudflare deployment has not been performed
  yet** because no Cloudflare credentials are available in this environment; first-deploy
  smoke checks, custom domain, and live response-header verification remain pending. See
  `docs/deployment.md`.
- Inherited Phase 2 open items remain open and are not resolved by this app slice:
  C1/TA ratification, `uu_cat` TA compile gap, awk-rs gate outcome, TB browser shim,
  Safari untested, and uncalibrated performance thresholds.
