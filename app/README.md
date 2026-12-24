# Anvesana App

Phase 3 MVP foundation: Astro static site + shared WebAssembly engine lab UI.

## Requirements

- Node.js `>=22.23.4` (Astro 7)
- Validated PoC engine files in `../poc/harness/` and vendored xterm assets in
  `../poc/harness/vendor/xterm/` (present on this branch).

## Commands

```sh
npm install
npm run dev          # sync assets + Astro dev server
npm run build        # sync assets + static build in dist/
npm run test:unit    # asset sync, content/engine validation, persistence checks
npm run test:browser # Playwright Chromium + Firefox smoke against dist/
npm test             # unit + build + browser
```

`npm run sync:assets` copies the exact validated `engine.wasm`, `engine.js`, and
`worker.js` from `poc/harness/` into `app/public/engine/`, and copies xterm from
`poc/harness/vendor/xterm/` into `app/public/vendor/xterm/`. Those generated
public files and `dist/` are gitignored.

## Routes

- `/` — landing page, curriculum tracks, local progress summary
- `/lessons/` — lesson index grouped by track with linked labs
- `/lessons/[id]/` — lesson reader with local completion tracking and practice links
- `/challenges/` — challenge list, related lessons, progress export/import preview
- `/challenges/[id]/` — split-pane guided challenge lab: type commands directly in the
  terminal shell; the answer box only checks the submitted command (stop/reset/check)
- `/terminal/` — Full Terminal with direct shell input, IndexedDB workspace
  persistence, command history, workspace JSON export/import preview, and writer lock

## Security and persistence boundaries

- The engine WASM artifact is unchanged from the PoC: TA, zero host imports.
- Challenge sessions use mode `challenge` with isolated in-memory fixtures; the
  IndexedDB workspace bridge is never passed to the challenge Worker.
- Progress is Local Storage written by the UI: challenge passes only after `validate`
  returns `pass`, and lesson completion only from explicit learner action. Progress
  export/import carries both maps.
- Workspace files live in IndexedDB through the UI/workspace bridge; a second tab
  is read-only via the single-writer lock. Workspace export/import uses the same
  schema, path-safety, size-limit, and preview checks before replacing files.
- Hidden fixtures are bundled client-side for validation; as documented in the
  PoC plan they are a correctness check, not a security boundary.

See [`../docs/phase-3-mvp-foundation.md`](../docs/phase-3-mvp-foundation.md) for
scope, verification results, and remaining work.
