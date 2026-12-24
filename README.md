# Anvesana

An interactive, browser-based Linux CLI learning and practice platform for DevOps, SRE, Linux administration, and software development.

Anvesana provides a hands-on environment for exploring Linux command-line utilities, text processing, log analysis, system inspection, and troubleshooting workflows directly in the browser.

## Project Status

**Phase 2 P0 PoC executed on branch `poc/phase2` (T01–T22).** **Phase 3 MVP foundation started on branch `mvp/foundation`:** an Astro static application with lessons, a split-pane guided lab, Full Terminal, local progress, and IndexedDB workspace persistence using the validated engine artifact, plus an app-owned hardened worker supervisor, incremental workspace sync, runtime content validation, optional base-path builds, and Cloudflare Workers static-assets deployment config and production security headers (configured and tested locally; live deployment pending Cloudflare credentials).

The PoC validated a Rust-only browser WebAssembly engine with an in-memory Rust VFS, a shared engine across workspace/challenge/validator modes, a killable Web Worker + xterm.js harness, result-based grading, anonymous Local Storage progress and IndexedDB workspace persistence.

Honest close-out status: shell (288/288), Bash extras (84/84), utilities (349/349, 28 tools), AWK `eawk` (294/294, all gates), VFS (88/88 + 11/11 isolation probes), grading (REF 20/20, VA 30/30, KIA 60/60, PAA 40/40), limits (10/10), identity, persistence, Chromium/Firefox harness tests, and **all pipeline acceptance criteria S-B1–S-B10 (10/10) pass under D2 bounded streaming** (the D1 baseline failures remain recorded in the failure ledger). The pipeline suite's S-B10 check uses fresh Chromium/Firefox browser evidence. The custom Rust shell interpreter (C1) and TA topology were implemented under the owner's instruction to complete the PoC but still require explicit Product Owner ratification; `brush-core` failed WASM compile feasibility and is not shipped; `awk-rs` failed AWK gates and `eawk` was selected; `uu_cat` does not compile on TA; the TB browser WASI shim is partial; Safari is untested and performance thresholds remain uncalibrated.

- Phase 3 MVP foundation: [`docs/phase-3-mvp-foundation.md`](docs/phase-3-mvp-foundation.md) and [`app/README.md`](app/README.md)
- Deployment runbook (Cloudflare Workers static assets, headers/CSP, first-deploy checklist): [`docs/deployment.md`](docs/deployment.md)
- Evidence report: [`docs/evidence/final-evidence-report.md`](docs/evidence/final-evidence-report.md)
- Failure ledger: [`docs/failure-ledger.md`](docs/failure-ledger.md) and [`docs/evidence/raw/failure-ledger.json`](docs/evidence/raw/failure-ledger.json)
- Dependency/license audit: [`docs/dependency-license-audit.md`](docs/dependency-license-audit.md)
- Architecture decisions (proposed pending Product Owner approval): [`docs/adr/`](docs/adr/)
- Plan and approved baseline: [`docs/phase-2-p0-poc-plan.md`](docs/phase-2-p0-poc-plan.md)

## Technology Direction

- Rust workspace (`anvesana-vfs`, `anvesana-engine`, `anvesana-wasm`, `anvesana-cli`) compiled to WebAssembly.
- Selected browser artifact: one `wasm32-unknown-unknown` module with **zero host imports** (`poc/harness/engine.wasm`, 1,726,472 bytes raw / ~589 KB gzip / ~411 KB brotli; manifest `cc46a95e…`).
- Browser-side execution in a killable Web Worker with xterm.js.
- Rust in-memory Virtual Filesystem with quotas, symlinks, snapshot/restore and no host filesystem access.
- Shared execution engine and manifest for Guided Challenges, Full Terminal and validator modes; modes differ only in configuration.
- AWK via `eawk` (patched Apache-2.0 fork) behind an `AwkEngine` trait; `awk-rs` retained only as a comparison adapter.

## Project Principles

- **Anonymous access** — No account or registration required.
- **Zero monthly infrastructure budget** — Designed to operate without recurring backend infrastructure costs.
- **Beginner to Advanced** — Learning content ranging from fundamental Linux commands to advanced operational workflows.
- **Shared execution engine** — Guided Challenges and Full Terminal use the same underlying execution engine.
- **Flexible validation** — Accept valid alternative solutions rather than enforcing a single command or approach.
- **Browser-native execution** — Execute commands locally in the browser without requiring a remote Linux server.
- **Isolation by construction** — The shipped browser WASM artifact imports no host filesystem, process, network, or storage APIs.

## Learning Scope

- **Linux CLI Fundamentals** — Essential shell commands and command-line workflows.
- **Text Processing** — `grep`, `sed`, `awk`, `cut`, `sort`, `uniq`, and related utilities.
- **Log Analysis** — Searching, filtering, parsing, and analyzing application and system logs.
- **File & Data Inspection** — Working with files, structured text, and command output.
- **System Administration** — Exploring processes, disk usage, permissions, and system information.
- **Networking Utilities** — Practicing common command-line networking tools.
- **Pipelines & Shell Workflows** — Combining commands using pipes, redirection, and other Unix conventions.
- **DevOps & SRE Workflows** — Practical exercises inspired by real-world operational tasks and troubleshooting scenarios.

## Core Learning Experience

- **Guided Challenges** — Step-by-step exercises with objectives, sample data, and flexible solution validation.
- **Full Terminal** — An interactive command-line environment for independent experimentation.
- **Shared Execution Environment** — Both learning modes operate on the same execution engine and compatible virtual filesystem.
- **Progressive Difficulty** — Structured learning paths from beginner to advanced levels.

## Architecture Principles

- Rust-based execution engine compiled to WebAssembly.
- Browser-side command execution with no remote execution server.
- Isolated virtual filesystem for file operations and challenge environments.
- Result-based challenge validation with reference, valid-alternative, known-invalid, and persistence-access tests.
- Progress in Local Storage, workspace in IndexedDB, challenge sessions in isolated memory.
- Designed for extensibility as additional Linux utilities and learning modules are introduced.

## Repository Layout

- `app/` — Phase 3 Astro MVP foundation (lessons, split-pane challenge lab, Full Terminal, progress, tests).
- `poc/oracle/` — pinned Docker oracle tools (CI/test only; GPL tools never shipped).
- `poc/corpus/` — deterministic generators, fixtures, and frozen catalogs.
- `poc/engine/` — Rust workspace engine, patched `vendor/eawk`, and CLI evidence suites.
- `poc/harness/` — browser harness, Worker, xterm.js, persistence bridge, Node/Playwright tests, tools.
- `poc/smokes/` — isolated compile/run smokes for uutils, ripgrep stack, and awk-rs.
- `docs/` — plan, evidence report, failure ledger, license audit, ADRs.

## Documentation

Documentation serves as the primary reference for project architecture, implementation decisions, and PoC evidence. See `docs/phase-2-p0-poc-plan.md` and `docs/evidence/final-evidence-report.md`.
