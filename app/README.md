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
npm run test:deploy  # build output, _headers/CSP, and production-style HTTP checks
npm run test:browser # Playwright Chromium + Firefox smoke against production-style preview
npm test             # unit + build + deployment checks + browser
npm run preview:prod # serve dist/ with dist/_headers applied (Cloudflare-compatible)
npm run deploy:dry-run # build + Wrangler static-assets validation without uploading
npm run deploy       # build + deploy to Cloudflare Workers static assets (needs credentials)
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
- `/404.html` — custom static not-found page served by the host for missing routes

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
- CI: `.github/workflows/app.yml` validates deployment config and headers plus a Wrangler
  dry run; `.github/workflows/deploy.yml` deploys `main` after tests when
  `CLOUDFLARE_API_TOKEN` and `CLOUDFLARE_ACCOUNT_ID` secrets exist. No live deployment has
  been made yet.

See [`../docs/phase-3-mvp-foundation.md`](../docs/phase-3-mvp-foundation.md) and
[`../docs/deployment.md`](../docs/deployment.md) for scope, verification results,
deployment steps, and remaining work.
