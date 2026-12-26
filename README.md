# Anvesana

Anvesana is an interactive, browser-based Linux CLI learning and practice platform for DevOps, SRE, Linux administration, and software development. Learners practice real shell commands against an isolated in-memory filesystem directly in the browser — no account, no remote server, and no installation.

## Features

- **Guided lessons** with explanations, examples, and explicit completion tracking.
- **Split-pane guided challenges** with terminal, brief, hints, and flexible command validation.
- **Full Terminal** workspace for independent practice with persistent files and command history.
- **Browser-native execution** using a Rust WebAssembly engine and virtual filesystem.
- **Local-first persistence**: progress in Local Storage, workspace files in IndexedDB, and memory-only challenge sessions.
- **Static deployment** to Cloudflare Workers assets with a strict CSP and zero recurring infrastructure cost.

## Architecture

- **Engine:** Rust workspace (`anvesana-vfs`, `anvesana-engine`, `anvesana-wasm`, `anvesana-cli`) compiled to a single-threaded `wasm32-unknown-unknown` module with zero host imports.
- **Shell dialect:** `sh`, `bash`, and executable script files all run in the engine's single Bash-compatible teaching dialect (a practical POSIX/GNU subset, not full Bash). Supported script shebangs are `sh`, `bash`, `dash`, and `/usr/bin/env` forms of those shells; other interpreters fail loudly.
- **Isolation:** commands run inside a browser Web Worker against an in-memory Rust VFS with quotas, symlinks, and snapshot/restore.
- **Shared runtime:** guided challenges and Full Terminal use the same engine; modes differ only in configuration.
- **Supervisor:** a worker supervisor handles active-command limits, timeout interruption, snapshot restore, and fail-closed crash handling.
- **App:** Astro static site with TypeScript, xterm.js terminal input, and strict response headers.
- **Validation:** result-based grading accepts valid alternative solutions; hidden fixtures and reference answers are client-side correctness checks, not a security boundary.

## Getting started

```sh
cd app
npm install
npm run dev
```

Common commands:

```sh
npm run build        # static build in app/dist/
npm test             # unit, typecheck, build, deployment, subpath, and browser tests
npm run preview:prod # serve dist/ with Cloudflare-compatible headers
npm run deploy       # test, then deploy to Cloudflare Workers assets
```

See [`app/README.md`](app/README.md) for routes, runtime behaviors, and detailed commands.

## Repository layout

- `app/` — Astro application, terminal labs, content, persistence, and tests.
- `poc/engine/` — Rust engine workspace, patched `eawk`, and CLI test harnesses.
- `poc/harness/` — original browser harness, validated engine artifact, xterm assets, and tests.
- `poc/corpus/` — deterministic fixtures, catalogs, and corpus tooling.
- `poc/oracle/` — pinned Docker oracle used for test-only reference output.
- `poc/smokes/` — isolated compile/run feasibility checks.
- `docs/` — architecture, deployment, ADRs, and historical PoC evidence.

## Documentation

- [Application guide](app/README.md)
- [Architecture and runtime behavior](docs/architecture.md)
- [Deployment runbook](docs/deployment.md)
- [Phase 2 PoC plan and acceptance baseline](docs/phase-2-p0-poc-plan.md)
- [Final evidence report](docs/evidence/final-evidence-report.md)
- [Failure ledger](docs/failure-ledger.md)
- [Dependency and license audit](docs/dependency-license-audit.md)
- [Architecture decision records](docs/adr/)

## Recorded limitations and open items

- The browser artifact is the validated engine build pinned by [`app/engine.lock.json`](app/engine.lock.json); promoting its Rust build into the application workspace is a follow-up.
- `fsDiff` is not implemented in the engine, so workspace synchronization compares metadata and changed file contents.
- Hidden fixtures and reference solutions are bundled client-side because grading runs in the browser.
- Historical PoC open items remain recorded in the [failure ledger](docs/failure-ledger.md): C1/TA topology ratification, `uu_cat` TA compile gap, `awk-rs` rejection with `eawk` selected, partial TB browser WASI shim, untested Safari, and uncalibrated performance thresholds.
- A live Cloudflare deployment requires `CLOUDFLARE_API_TOKEN` and `CLOUDFLARE_ACCOUNT_ID` GitHub secrets.
