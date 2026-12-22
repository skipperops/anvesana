# ADR-014: Shared engine modes, grading, and persistence boundaries

- Status: **PROPOSED — pending Product Owner approval at G3/M5**
- Date: 2026-12-22
- Context: Plan sections 3.2, 4.7–4.10, 6.2; tasks T18–T20

## Context

One manifest-hashed engine must serve workspace, challenge, and validator modes with no
mode-specific files or build flags. Challenge sessions must be unable to reach persistent
workspace storage. Progress stays in Local Storage written only by the UI after a
validated pass; workspace stays in IndexedDB through a workspace-only bridge; challenge
runtime is memory only.

## Evidence

- `mode-identity.json`: identical manifest `d8a75507260959330b98066276165d655e6c2a159284f716a5aa2c04752e7c76`
  in all three modes; same command output/status; parse-only works; artifact unchanged.
- `identity.json`: 100 challenge runs + 100 validations; workspace byte-identical before
  and after (`3f3e93ef…`); challenge snapshot restored.
- `grading.json`: REF 20/20, VA 30/30, KIA 60/60 (4 categories × 12), PAA 40/40 refused;
  workspace hash unchanged `4c28d682…`.
- `limits.json`: 10/10 abuse scenarios contained and cleanly restored.
- `persistence-node.json` 31/31 and `persistence-browser.json` Chromium 9/9 / Firefox 9/9:
  reload survival, IndexedDB workspace, corrupt progress reset, malformed/traversal/
  oversized import rejection, two-tab read-only lock, promotion after writer closes.
- `browser-harness.json`: Chromium 27/27 and Firefox 27/27; The harness CSP in `poc/harness/index.html` uses
  `'wasm-unsafe-eval'`, no SharedArrayBuffer/cross-origin isolation.

## Decision

1. Keep one zero-import engine module and one deterministic manifest for all modes;
   modes are configuration messages only.
2. Keep challenge sessions isolated in memory with workspace fs messages refused and
   mode-mismatched replay refused; no IndexedDB adapter is given to the Worker.
3. Keep UI-written Local Storage progress and workspace-only IndexedDB bridge with
   versioned, schema/size/path-safe exports and previews; two-tab single writer.
4. Use result-based grading with hidden-variant re-runs and AST structural checks where
   needed; hidden fixtures are correctness checks, not a security boundary.
5. Keep Safari as untested risk and numeric performance thresholds uncalibrated pending
   Product Owner approval.

## Consequences

- Positive: strong structural isolation, verified modes, grading acceptance of valid
  alternatives, persistence boundaries all pass measured tests.
- Negative / open: client-side grader/fixtures are inspectable by design; Safari untested;
  performance thresholds not yet approved.

## Related

`docs/evidence/raw/mode-identity.json`, `identity.json`, `grading.json`, `limits.json`,
`persistence-browser.json`, `browser-harness.json`.
