# Anvesana Phase 3 MVP Foundation (2026-12-23)

Status: **Foundation slice implemented on branch `mvp/foundation`**. This starts the
post-M5 roadmap item "repository foundation, engine MVP, lab UI, content, progress,
hardening, and deployment" without changing the Phase 2 PoC acceptance record, the
validated engine artifact, or the frozen corpus.

## Scope delivered

### Repository and build foundation
- New `app/` Astro 7 static application with TypeScript strict configuration, pinned
  dependencies (`astro` 7.5.3, `playwright` 1.66.1), lockfile, and CI workflow
  `.github/workflows/app.yml` (Node 24, unit tests, build, Chromium + Firefox tests).
- `app/scripts/sync-assets.mjs` copies the validated TA artifact files
  (`engine.wasm`, `engine.js`, `worker.js`) and vendored xterm assets from
  `poc/harness/` into gitignored `app/public/` directories. The app uses the exact
  committed artifact, not a divergent rebuild.
- New documentation and app bootstrap instructions (`app/README.md`, this file).

### Shared engine integration
- `app/src/lib/engine-client.ts` implements a typed client for the language-neutral
  Engine Contract over the supervised Web Worker: boot/ready, init, exec, interrupt,
  reset, snapshot/restore, validate, fs.*, parse, and terminate.
- Challenge and workspace pages use the same synced WASM artifact; mode differences
  are configuration messages only.
- `app/src/lib/persistence.ts` implements the progress and workspace boundaries:
  schema-validated Local Storage progress, validated/size-limited/path-safe import
  parsing with preview, IndexedDB workspace store with delete/replaceAll/export, and
  the single-writer lock with read-only second tab.
- `app/src/lib/workspace.ts` reads the engine `/work` tree and synchronizes files to
  IndexedDB only from workspace-mode commands.

### Content foundation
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
- `app/src/content/challenges.ts` and `app/src/content/lessons.ts` provide typed
  lookup and ordering; `app/src/content/curriculum.ts` groups lessons and labs into
  shared tracks.

### Lab UI
- `/` landing page with the ordered curriculum by track, local progress summary, and
  links into lessons, labs, and the Full Terminal.
- `/lessons/` lesson index with per-lesson progress and linked labs.
- `/lessons/[id]/` lesson reader with a sticky course sidebar, structured objectives,
  examples, key points, lesson completion (Local Storage), and links to practice labs.
- `/challenges/` list with per-challenge progress, related lessons, progress export,
  and preview-based import with schema/size validation (including lesson records).
- `/challenges/[id]/` guided lab redesigned as a split-pane workspace: an instruction
  brief (task, objectives, mounted files, hints, read-first links) beside a
  full-height terminal pane, with a pointer/keyboard-resizable divider, engine status,
  Stop (supervisor interrupt), Reset session, and a dedicated Check answer box.
  Commands are typed directly into the terminal shell (local echo, cursor editing,
  history); the check box only validates an answer command and is auto-filled from the
  last command run in the terminal. Result-based validation writes Local Storage
  progress only after a validated pass.
- `/terminal/` Full Terminal with the same workspace framing and interactive terminal
  shell input (local echo, cursor editing, history, Ctrl+C interrupt), xterm.js,
  starter workspace files, IndexedDB persistence across reloads, Stop, Reset
  workspace, and read-only second-tab behavior through the writer lock.
- Full Terminal workspace backup/restore: export `/work` as a versioned JSON file
  (`anvesana.workspace.v1`), and import with schema/path/size validation, a file/byte
  preview, explicit confirmation, and replacement of both IndexedDB and the live
  engine workspace. Imports are disabled in read-only second tabs.
- Deliberate warm-ink editorial visual system (serif display headings, mono labels,
  ember accent, flat hairline panels) with an original split-lab layout inspired by
  browser lab products rather than copied from them.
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
  pages, and production-style HTTP responses. Browser tests now run against this
  production-header server and assert received security headers and zero CSP violations.
- CI `app.yml` runs deployment checks and a Wrangler dry run. New `deploy.yml` runs the
  full test suite and deploys `main` (or manual dispatch) via `wrangler deploy` when
  `CLOUDFLARE_API_TOKEN` and `CLOUDFLARE_ACCOUNT_ID` secrets are configured. Deployment
  runbook and post-deploy smoke checklist: `docs/deployment.md`.

## Verification

Executed on 2026-12-23 before commit:

- `npm run test:assets`: **7/7** — synced engine and xterm assets byte-match PoC
  sources, and `app/public/engine/engine.wasm` matches the committed TA manifest.
- `npm run test:content`: **133/133** — challenge and lesson schema checks, lesson
  practice-reference integrity, plus every reference solution and valid alternative
  accepted by the real WASM engine on visible and hidden fixtures; wrong commands
  rejected; `echo 3` classified as `hard_coded_output` on `count-errors`.
- `npm run test:persistence`: **41/41** — path safety, schema validation (progress
  including lesson records), import preview/limits, progress write-on-pass rules,
  lesson completion/undo, corrupt storage reset, quota failure.
- `npm run build`: 15 static pages generated (including `404.html` and generated
  `dist/_headers`).
- `npm run test:deploy`: **87/87** — Wrangler config, generated `_headers` parity and
  policy shape, meta-CSP parity in every built page type, production-style HTTP checks
  for security/cache/ETag/MIME headers, all built routes, custom 404 status/body,
  trailing-slash redirect, `_headers` not served, traversal rejected, HEAD and 405
  handling. `wrangler deploy --dry-run` (Wrangler 4.177.0) also succeeds reading 52
  assets from `dist/`.
- `npm run test:browser`: **62/62 Chromium and 62/62 Firefox**, zero console errors —
  production security headers received and zero CSP violation events on home, challenge
  lab, Full Terminal, and 404 page; home/list/progress, lesson reader and completion
  persistence, 404 status and recovery links, challenge lab split-pane layout and divider
  resize, direct terminal shell input with stdout in xterm and auto-filled check box,
  failed check does not record progress, hard-coded attempt rejected, correct answer
  accepted and survives reload, Full Terminal direct shell input and command history
  recall, IndexedDB workspace survival across reload, workspace export download, unsafe
  import rejection, import preview + confirmation replacing the live workspace and
  surviving reload, second tab read-only shell disabled, import disabled, and ignoring
  typed input, then writer promotion after first tab closes, mobile no-overflow checks
  across lessons, labs, and home.

The CI workflow runs the same sequence, adds the Wrangler dry run, and uploads
`app/tests/mvp-result.json`.

## Boundaries and honest limits

- The app still consumes the PoC-built `poc/harness/engine.wasm`; promoting the Rust
  crates into an application workspace build and removing the asset sync indirection is
  a follow-up.
- Only five seed lessons and five seed challenges across four tracks (one lesson-only
  fundamentals track) exist. Content authoring templates, more advanced scenarios, and
  content review workflow are next.
- Progress export/import and workspace backup/restore UI are implemented.
- Deployment configuration, production headers/CSP, local production-parity preview,
  deployment checks, and the Cloudflare deploy workflow are implemented and tested
  locally. **A live Cloudflare deployment has not been performed yet** because no
  Cloudflare credentials are available in this environment; first-deploy smoke checks,
  custom domain, and live response-header verification remain pending. See
  `docs/deployment.md`.
- Inherited Phase 2 open items remain open and are not resolved by this app slice:
  C1/TA ratification, `uu_cat` TA compile gap, awk-rs gate outcome, TB browser shim,
  Safari untested, and uncalibrated performance thresholds.
- Hidden fixtures ship in the client bundle because grading runs client-side; this is
  documented as a correctness check, not a security boundary. Challenge sessions still
  have no persistence adapter and the engine refuses workspace fs messages in
  challenge mode.
