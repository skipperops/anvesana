# ADR-011: Browser WASM architecture and Phase 2 PoC deviations

- Status: **PROPOSED — requires Product Owner ratification** (specifically C1 and TA topology)
- Date: 2026-12-22
- Deciders: Product Owner (approval), Technical Lead / coding agent (recommendation)
- Context: Phase 2 P0 PoC plan v3.1, tasks T03–T09 and T20

## Context

The approved architecture remains Rust-only browser-side WASM with a Rust VFS, one
shared engine, a killable Web Worker, xterm.js, result-based grading, anonymous access,
Local Storage progress, IndexedDB workspace, and no backend infrastructure. Stage A
required evaluating TA (`wasm32-unknown-unknown`, zero host imports) and TB
(`wasm32-wasip1` + browser WASI shim), including `brush-core` feasibility before G1.

## Evidence

- `brush-core 0.3.5` fails S1 on both TA and TB with `tokio::sync` private/disabled errors
  (`docs/evidence/logs/brush_ta_build.log`, `brush_tb_build.log`). Platform audit estimates
  2,000–4,000 source lines to adapt processes, signals, async runtime, filesystem,
  descriptors, and stdio. It is rejected and not shipped.
- X-LINK cross-target rlib link fails (`E0461` target triple mismatch); same-target control
  succeeds (`docs/evidence/logs/xlink_*.log`). No multi-module bundle was adopted.
- TA compiles to a single 1,726,472-byte WASM module with **zero imports**, deterministic
  manifest `cc46a95e…`, and reproducible SHA `22141537…` across two clean builds.
- Pipeline design D2 bounded streaming passes S-B1–S-B10 under the same zero-import TA
  artifact (see ADR-013).
- Browser harness passes Chromium 27/27 and Firefox 27/27 with xterm, CSP, snapshot,
  reset, and 100 kill/respawn cycles (`browser-harness.json`); pipeline/cancellation
  browser tests pass 8/8 in both browsers, including interrupt observed during exec
  (`pipeline-browser.json`).
- TB builds and runs 19/19 under Node WASI as a reactor, importing six
  `wasi_snapshot_preview1` functions; the browser WASI shim was not implemented.
- A custom Rust shell interpreter (syntax, executor, expression evaluator, runtime,
  utilities, contract, grading) plus VFS was implemented to proceed after brush-core
  rejection. This is contingency **C1**. It was implemented under the owner's instruction
  to complete the PoC, but without a separately recorded approval specifically for C1.

## Decision

1. Adopt **TA** (`wasm32-unknown-unknown`, single module, zero imports) as the PoC
   browser engine target.
2. Keep the custom Rust interpreter and VFS as the PoC shell/VFS/utility implementation,
   **subject to explicit Product Owner ratification of C1** and formal G1 disposition.
3. Do not ship `brush-core`, uutils, or a WASI shim in the selected artifact.
4. Keep TB as evaluated reactor evidence only (Node WASI), not as the selected browser
   topology.
5. Preserve zero-import isolation and the deterministic manifest covering `engine.wasm`,
   `engine.js`, `worker.js`; no mode-specific builds.

## Consequences

- Positive: single zero-import artifact, reproducible build, strong browser isolation and
  mode identity, all shell/utility/AWK/grading gates pass on TA.
- Negative / open: formal G1 rule did not pass for brush-core; C1 needs explicit approval;
  TB browser re-entrancy remains untested; custom shell maintenance falls to this project.

## Related

`docs/evidence/final-evidence-report.md`, `docs/failure-ledger.md` (FL-06, FL-07, FL-10),
`docs/evidence/raw/topology-evidence.json`.
