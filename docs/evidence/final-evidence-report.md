# Anvesana Phase 2 P0 PoC — Final Evidence Report (T03–T22)

Date: 2026-12-22; updated 2026-12-23 after the D2 pipeline follow-up. Branch: `poc/phase2`.
Repository: `https://github.com/skipperops/anvesana`.
Authoritative baseline: `docs/phase-2-p0-poc-plan.md` (v3.1; approved decisions preserved).
Machine-readable failure record: `docs/failure-ledger.md` and `docs/evidence/raw/failure-ledger.json`.
All raw evidence is committed under `docs/evidence/raw/` and `docs/evidence/logs/`.

> **Honest acceptance status.** The PoC produced executable evidence for every task
> T03–T22 and now passes every functional acceptance gate measured for Phase 2 P0,
> including **all pipeline criteria S-B1–S-B10 (10/10) under D2 bounded streaming**
> (the D1 baseline failures remain in the ledger as historical evidence). Full
> sign-off still has an open governance item: `brush-core` was rejected after failing
> S1 on both WASM targets, and the custom Rust interpreter contingency **C1 was
> implemented under the owner's broad "finish the PoC" instruction without a separately
> recorded C1 approval**; C1 and the TA topology require Product Owner ratification.
> Remaining recorded gaps: `uu_cat` does not compile on TA, `awk-rs` fails AWK gates
> (eawk is selected), the topology TB browser shim was not implemented (TB is proven
> only as a Node WASI reactor), Safari is untested, and numeric performance thresholds
> remain uncalibrated. No criterion was weakened.

## 1. Constraints and architecture preserved

- Rust-only workspace: `anvesana-vfs`, `anvesana-engine`, `anvesana-wasm`, `anvesana-cli`, plus patched vendored `eawk` (`poc/engine/`).
- Browser-side WebAssembly: selected artifact TA is one `wasm32-unknown-unknown` module with **zero imports**, one linear memory, and deterministic JS glue (`poc/harness/engine.js`, `poc/harness/worker.js`).
- Rust in-memory VFS with quotas, symlinks, virtual `/dev` nodes, deterministic clock, snapshot/restore; no host filesystem, process, network, or storage imports in the browser artifact.
- One shared engine/manifest for Guided Challenges and Full Terminal; modes differ only by post-load configuration. `challenge` mode structurally refuses workspace operations and has no IndexedDB bridge.
- Web Worker isolation, killable Worker, xterm.js terminal, result-based grading with valid alternatives and hidden-variant re-runs.
- Anonymous access, Local Storage progress written only by the UI after validated pass, IndexedDB workspace behind Workspace-Only bridge, two-tab single-writer lock.
- No v86, Linux VM, Go, remote execution server, or recurring backend infrastructure introduced.
- GPL oracle tools remain test/CI-only in the pinned Docker image; nothing GPL is vendored or shipped.

## 2. Task execution summary (T03–T22)

| Task | Result | Primary evidence |
| --- | --- | --- |
| T03 Browser harness and Engine Contract stub | Done: Worker, xterm.js, raw JSON contract; Chromium + Firefox | `poc/harness/`, `docs/evidence/raw/browser-harness.json` |
| T04 Toolchain, targets, reproducible builds, manifest, X-LINK | Done; reproducible TA SHA; X-LINK rejected mixed targets | `docs/evidence/raw/toolchain.json`, `reproducible-build-hashes.txt`, `artifact-manifest-ta.json`, `logs/xlink_*.log` |
| T05 Walking skeleton TA (`Vfs`, echo/cat, snapshot, kill/respawn) | Done; VFS, modes, snapshot, 100 kill/respawn cycles | `docs/evidence/raw/vfs.json`, `login`/`node-smoke.json`, `browser-harness.json` |
| T06 Walking skeleton TB (WASI reactor) | Built and verified under Node WASI; no browser WASI shim | `docs/evidence/raw/tb-node-smoke.json`, `wasm-inspect-tb.json`, `artifact-manifest-tb.json` |
| T07 brush-core compile feasibility + platform audit (S1/S2) | **S1 fail on TA and TB**; S2 audit complete (~2k–4k LOC patch estimate) | `docs/evidence/logs/brush_*_build.log`, `topology-evidence.json` |
| T08 brush-core + VFS smoke (S3–S7) | Executed on TA via custom interpreter; **C1 deviation**; TB partial (Node reactor only) | `shell.json`, `bash-extras.json`, `parse-only.json`, `topology-evidence.json` |
| T09 Smokes + artifact identity + patch inventory (S8–S10) | eawk passes TA/TB; grep stack passes; uu_cat fails TA; awk-rs panics TA; identity/patch recorded | `poc/smokes/`, `logs/smoke_*`, `mode-identity.json`, `patch-inventory.json` |
| T10 Shell full integration | Custom interpreter passes shell corpus 288/288 and extras 84/84 | `docs/evidence/raw/shell.json`, `bash-extras.json` |
| T11 Pipeline experiment S-B1–S-B10 | D2 pull-based bounded streaming implemented; **S-B1–S-B10 all pass (10/10)**; D1 baseline failures retained as historical evidence | `docs/evidence/raw/pipeline-suite.json.gz`, `pipeline-suite-summary.json`, `pipeline-browser.json` |
| T12 Coreutils integration | 28 utilities, 349/349 cases, every tool 100% | `docs/evidence/raw/utilities.json` |
| T13 grep integration | Own regex/fancy-regex implementation; grep 142/142; ripgrep stack smoke only | `utilities.json`, `poc/smokes/grep_smoke` |
| T14 sed and find sourcing/integration | Own implementations: sed 45/45, find 20/20, xargs 16/16 | `docs/evidence/raw/utilities.json` |
| T15 `AwkEngine` + eawk adapter | Implemented; eawk 294/294 | `docs/evidence/raw/awk-eawk.json`, `awk-calculation.json` |
| T16 awk-rs adapter | Implemented; 244/294, fails gates, not selected | `docs/evidence/raw/awk-awkrs.json`, `awk-failure-ledger.json` |
| T17 AWK strata/calculation/ledger | Complete for both engines; 50 awk-rs failures individually classified | `docs/evidence/raw/awk-calculation.json`, `awk-failure-ledger.json` |
| T18 Resource limits and recovery | 10/10 abuse scenarios contained and restored | `docs/evidence/raw/limits.json` |
| T19 Grading spike REF/VA/KIA/PAA | REF 20/20, VA 30/30, KIA 60/60, PAA 40/40; workspace unchanged | `docs/evidence/raw/grading.json` |
| T20 Same-build identity, persistence, exports | Manifest identical all modes; 100 challenge runs leave workspace byte-identical; persistence/export tests pass | `mode-identity.json`, `identity.json`, `persistence-node.json`, `persistence-browser.json` |
| T21 Measurements, dependency/license/maintenance audit | Complete: 30 cold/warm/memory/respawn samples; 34 linked crates audited; permissive licenses only | `docs/evidence/raw/measurements.json`, `respawn-measurements.json`, `license-audit.json`, `docs/dependency-license-audit.md` |
| T22 Evidence report and failure ledger | Complete (this report + failure ledger + ADRs) | `docs/evidence/final-evidence-report.md`, `docs/failure-ledger.md`, `docs/adr/` |

## 3. Toolchain, topology, and artifacts

Recorded toolchain (`docs/evidence/raw/toolchain.json`): Linux x86_64, 4 CPUs, 8 GB RAM;
rustc/cargo **1.100.1** (LLVM 23.1.5); targets `wasm32-unknown-unknown`,
`wasm32-wasip1`, `x86_64-unknown-linux-gnu`; Node **v20.19.2**; Python **3.14.11**;
Docker image `anvesana-oracle:t01`.

### Selected artifact TA (`wasm32-unknown-unknown`)

| Property | Value |
| --- | --- |
| Path | `poc/harness/engine.wasm` |
| Size | **1,726,472 bytes** raw / **588,882** gzip / **410,597** brotli |
| SHA-256 | `22141537113eabc0e8f1a977008861539d4264ee177fba723e9de2e6a821d8a6` |
| Deterministic manifest SHA-256 | `cc46a95ebda465a27e5e19091d5e69a6e365d1a1667a8f1a1464bafa599a2f44` |
| Imports / exports | **0 imports**; 8 exports (`memory`, `anv_alloc`, `anv_dispatch`, `anv_free`, `anv_output_len`, `anv_output_ptr`, `anv_state`, `anv_version`) |
| Isolation inspection | `isolationPass: true`, 0 forbidden imports (`wasm-inspect-ta.json`) |
| Reproducibility | Two clean source-copy builds with separate target dirs matched committed SHA exactly (`logs/repro_build_*.log`, `reproducible-build-hashes.txt`) |

### Evaluated artifact TB (`wasm32-wasip1` reactor)

| Property | Value |
| --- | --- |
| Path | `poc/engine/target/wasm32-wasip1/release/anvesana_wasm.wasm` (built in CI; not committed) |
| Size | **1,765,162 bytes** raw / **610,481** gzip / **428,286** brotli |
| SHA-256 | `141fa05af8300305bba1cf01f290604a7752d1337306b3b5a3d39e242ce11840` |
| Manifest SHA-256 | `912f2915bc6df14898ca53083d382229cd07c02ad39342b714ebe9b40fccef72` |
| Imports | 6 `wasi_snapshot_preview1` functions: `random_get`, `environ_get`, `environ_sizes_get`, `clock_time_get`, `fd_write`, `proc_exit` |
| Runtime evidence | 19/19 Node WASI reactor smoke; no browser WASI shim implemented |

Manifest format: deterministic sorted JSON of `engine.wasm`, `engine.js`, `worker.js`
with per-file SHA-256 and no timestamps/machine data. Same manifest hash loads in
workspace, challenge, and validator modes (`mode-identity.json`).

### X-LINK experiment and binary/bitcode linking

- Cross-target link of a `wasm32-wasip1` consumer against a `wasm32-unknown-unknown` rlib fails with `E0461 couldn't find crate ta_lib with expected target triple wasm32-wasip1`; same-target control succeeds (`docs/evidence/logs/xlink_mixed_ta_rlib.log`, `xlink_control_tb_rlib.log`).
- Multi-module bundle was not adopted; TA is a single module, single target.

### Stage A smoke matrix S1–S10

| ID | TA | TB | Evidence/notes |
| --- | --- | --- | --- |
| S1 brush-core builds | **FAIL** | **FAIL** | `brush-core 0.3.5` + tokio fails `tokio::sync` on both targets (`logs/brush_*_build.log`). Component rejected. |
| S2 Platform audit | Complete | Complete | Audit table in `topology-evidence.json`; estimated 2,000–4,000 lines to adapt processes/signals/tokio/fs/stdio. |
| S3 `echo hi` streams | Pass | Partial (Node reactor only) | TA: Chromium/Firefox harness 27/27. TB: 19/19 Node reactor; no browser Worker. |
| S4 builtins echo/cat | Pass | Partial (Node reactor only) | TA: echo 6/6, cat 10/10, utilities 349/349. TB: reactor smoke only. |
| S5 redirection/minimal pipe | Pass | Partial (Node reactor only) | TA: S-B5 30/30, shell redirection, zero host access. TB: reactor `>`, `>>`, `<`, pipe smoke only. |
| S6 function/loop/`$()`/here-doc | Pass | Partial (Node reactor only) | TA: shell extras 84/84 + harness cases. TB: reactor cases only. |
| S7 parse-only tree | Pass | Partial (Node reactor only) | TA: 10/10 scripts parsed, `executed:false`, VFS hash unchanged, no files created (`parse-only.json`). TB: single reactor parse check. |
| S8 uutils/grep/eawk/awk-rs smokes | **Partial/fail** | Pass (Node reactor) | TA: `uu_cat` TA compile fails E0432 (`logs/smoke_uu_cat_smoke_wasm32-unknown-unknown.log`); grep stack TA/TB/host pass; eawk TA/TB/host pass; awk-rs TA compiles but panics in `std::env::vars_os`, TB passes. TB: all four build/run smokes. |
| S9 Artifact identity and baseline | Pass | Partial | TA manifest identical 3 modes; sizes/start recorded. TB manifest built, Node smoke only; browser Worker not run. |
| S10 Patch inventory | Recorded | Recorded | eawk fork: 636 added / 92 removed Rust source lines; C1 own interpreter 7,959 LOC + VFS 742 LOC; smokes unpatched. |

**Topology decision implemented:** TA, single `wasm32-unknown-unknown` module with zero
imports, paired with C1 custom interpreter after brush-core rejection. Formal G1 rule
was not satisfied for brush-core; see failure ledger FL-06.

## 4. Functional evidence

### 4.1 Shell and utilities

- Shell conformance (dash+bash oracle catalog): **288/288 (100%)**, 0 panics (`shell.json`).
- Bash-extras subcorpus: **84/84 (100%)**, threshold ≥98% met (`bash-extras.json`).
- Utilities: **349/349 (100%)** across 28 tools: `basename, cat, cp, cut, dirname, echo, env, false, find, grep, head, ls, mkdir, mv, printf, pwd, rm, sed, seq, sort, tail, tee, touch, tr, true, uniq, wc, xargs`; grep 142/142, sed 45/45, find 20/20, xargs 16/16 (`utilities.json`).
- Engine contract (`poc/engine/crates/anvesana-engine/src/contract.rs`): `init`, `exec`, `interrupt`, `reset`, `parse`, `validate`, workspace-only `fs.read/list/stat/write` with path-safety/size caps, `snapshot`, `restore`; modes workspace/challenge/validator.
- Parse-only B12: 10/10 scripts return AST with no execution or VFS mutation (`parse-only.json`).

### 4.2 AWK corpus and acceptance calculation (T17)

Frozen corpus denominators (`docs/evidence/raw/awk-calculation.json`; frozen `poc/corpus/catalog/awk.json`):
REQ **120**, EXT **102** (REQ+EXT 222), INT **60**, CON **12**, AMB **0**.
Every STRATUM/category/feature count uses the frozen catalog; ambiguity cap 0/222.

| Stratum / gate | Denominator | eawk | awk-rs | Gate |
| --- | ---: | ---: | ---: | --- |
| REQ | 120 | **120/120 (100%)** | 108/120 (90.0%) | 100% required |
| INT | 60 | **60/60 (100%)** | 35/60 (58.3%) | 100% required |
| EXT | 102 | **102/102 (100%)** | 94/102 (92.2%) | ≥90% floor met by both |
| CON | 12 | **12/12 (100%)** | 7/12 (58.3%) | informational; each feature reported |
| Overall micro (REQ+EXT) | 222 | **100.0%** | 90.99% | ≥95% |
| Overall macro (categories) | 11 categories | **100.0%** | 91.13% | ≥95% |
| Minimum category rate | 11 categories | **100.0%** | 61.11% (records) | ≥90% |
| All gates | — | **PASS** | **FAIL** | — |

`awk-rs` failure ledger: **50 failures** — 45 engine bugs (12 REQ, 8 EXT, 25 INT groups B:3, C:6, D:5, E:5, F:6) and 5 gawk-only CON behaviors (`gensub`, `strtonum`, regex `RS`, `bitwise`, `typeof`). Every case is itemized with expected/actual output/classification in `docs/evidence/raw/awk-failure-ledger.json`.

Conditional features supported by **eawk: all 12/12** (`gensub`, `asort`, `asorti`, `strftime`, `systime`, `mktime`, `strtonum`, `FPAT`, regex-RS, `PROCINFO`, `bitwise`, `typeof`).
`awk-rs` supports 7/12; lacks `gensub`, `strtonum`, regex-RS, `bitwise`, `typeof`.

**Selection:** `eawk` passes all gates; `awk-rs` fails REQ/INT/category/overall gates. Per plan selection rule, eawk is selected and exposed behind the shared `AwkEngine` trait; awk-rs adapter remains for comparison. Patched eawk fork is Apache-2.0 with 636 added / 92 removed source lines (`logs/eawk_vendor.diff`).

### 4.3 VFS isolation and file operations

- Native-oracle cases: **88/88** (`docs/evidence/raw/vfs.json`).
- Isolation/quota probes: **11/11** — traversal escape rejected, long/NUL path rejected, virtual `/dev/null`, per-file/total/count quotas, byte-identical snapshot restore, canonical snapshot comparison, symlink escape rejected, self-copy preserves data.
- Fixed during close-out: `isolationTotal` in CLI previously added case count to probe count; corrected to 11/11 and re-run.
- Browser artifact imports zero host filesystem functions.

### 4.4 Resource limits and recovery (T18)

**10/10** scenarios contained and cleanly restored (`docs/evidence/raw/limits.json`):
infinite loop, deep recursion, memory growth, 200 MB output, 10,000-file creation, huge
single line, deep pipeline, fork-style recursion, giant heredoc, pathological regex.
The 10,000-file case deliberately hits VFS quota (`snapshotUnchanged:false`, clean
restore true); all others leave snapshot unchanged. In-browser Worker kill/respawn
restores snapshot with no dirty leak (`pipeline-browser.json`).

### 4.5 Grading (T19)

Five challenges across shell, grep, sed, awk (`grading.json`):

| Set | Result | Requirement |
| --- | --- | --- |
| Reference (REF) | **20/20 (100%)** accepted | 100% |
| Valid alternatives (VA) | **30/30 (100%)** accepted | 100% |
| Known invalid attempts (KIA) | **60/60 (100%)** rejected, 4 categories × 12 | 100% |
| Persistence-access attempts (PAA) | **40/40 (100%)** refused | 100% |
| Workspace hash | identical before/after `4c28d682…` | unchanged |

### 4.6 Same engine, modes, identity, persistence (T20)

- Mode identity: `mode-identity.json` shows identical manifest `cc46a95e…` in workspace, challenge, validator; same command output/status and parse-only check.
- 100 challenge runs: workspace byte-identical; snapshot restored; 100 validate calls; `identity.json`.
- Persistence Node tests: 31/31 (`persistence-node.json`); browser Chromium 9/9 and Firefox 9/9 (`persistence-browser.json`): reload survival, IndexedDB, corrupt progress reset, malformed/traversal/oversize import rejection, two-tab writer lock read-only, promotion after writer closes.
- Browser harness X9: 100 Worker kill/respawn cycles clean, Chromium 27/27 and Firefox 27/27, xterm rendered, zero console errors (`browser-harness.json`).
- CSP in `poc/harness/index.html` allows `'wasm-unsafe-eval'`, `worker-src 'self'`, no cross-origin isolation/SharedArrayBuffer requirement.

### 4.7 Pipeline experiment (T11) — D2 bounded streaming acceptance

D2 pull-based bounded streaming is implemented for simple streamable stages (`yes`,
`seq`, `cat`, `wc`, `grep`/`egrep`/`fgrep`, `cut`, `sort`, `uniq`, `head`, `tail`) using
8 KiB chunks and a 64 KiB bounded queue budget, with early-close drain, cooperative
cancellation, and `max_pipe_bytes`-bounded line buffering. Unsupported or compound stages
use the sequential fallback. It remains single-threaded and zero-import on TA. Results in
`docs/evidence/raw/pipeline-suite-summary.json` and full raw `pipeline-suite.json.gz`:

| Test | Result | Detail |
| --- | --- | --- |
| S-B1 bounded streams | **Pass 2/2** | Peak RSS 4,768 KB at 10 MB vs 4,956 KB at 200 MB, ratio **1.039** (limit ≤1.1); output matches oracle. D1 historical failure was ratio 18.759. |
| S-B2 backpressure | **Pass** | Queue capacity 65,536, chunk 8,192, 18 samples, produced/consumed 147,456/147,456, `maxInFlightBytes` 8,192 vs limit 73,728, `bytesAfterClose` 65,536, peak RSS 4,536 KB. |
| S-B3 early closure | **Pass 8/8** | `earlyCloseWithinBound: true`; producer drains at most capacity + chunk and receives status 141 when unfinished within budget, matching bash with and without pipefail. |
| S-B4 producer cancellation | **Pass 4/4** | Cooperative cancel: shell while-true 10.21 ms, awk BEGIN 10.19 ms, `yes|sort` 26.66 ms, `yes|cat|cat` 23.23 ms; all status 124, `limitHit: true`, session usable. Worker kill backstop verified in Chromium/Firefox. |
| S-B10 Worker interrupt | **Pass** | Supervisor Worker terminates/respawns inner Worker on interrupt during active exec, restores pre-exec snapshot, resolves status 124 `interrupted: true`; `observedDuringExec: true` in Chromium (0.6 ms after dispatch) and Firefox (1.0 ms); session usable. |
| S-B5 stderr isolation | Pass | 30/30. |
| S-B6 large input | Pass | 8/8: 1/10/50 MB file+stream and 50 MB sort match oracle. |
| S-B7 no deadlock fuzz | Pass | 1,000/1,000 random 2–6 stage pipelines; 0 deadlocks/panics. |
| S-B8 shell constructs | Pass | 25/25. |
| S-B9 pipeline status/pipefail/PIPESTATUS | Pass | 20/20. |

Browser pipeline tests (`pipeline-browser.json`): Chromium 8/8, Firefox 8/8 assertions
(including interrupt observed during exec, kill/respawn ~51 ms / 102 ms, snapshot restore
hash match, no dirty leak). Historical D1 baseline failures are preserved in
`docs/failure-ledger.md` (FL-01–FL-05 resolved).

## 5. Measurements (T21 / X10)

Method: 30 cold samples in fresh Node child processes, 30 warm in-process samples,
30 fresh-process memory samples, Node 20.19.2 on recorded host; browser respawn 30
samples per browser in Chromium and Firefox. Raw data in
`docs/evidence/raw/measurements.json` and `respawn-measurements.json`.

| Metric | TA (`wasm32-unknown-unknown`) | TB (`wasm32-wasip1` Node reactor) |
| --- | ---: | ---: |
| Raw bytes | 1,726,472 | 1,765,162 |
| Gzip (level 9) | 588,882 | 610,481 |
| Brotli (q11) | 410,597 | 428,286 |
| Cold start median / p95 | 12.69 ms / 16.07 ms | 15.10 ms / 18.79 ms |
| Warm start median / p95 | 5.06 ms / 6.48 ms | 5.34 ms / 8.50 ms |
| Process RSS median (fresh child, includes Node) | 60,112 KB | 65,152 KB |
| WASM linear memory after init+exec | 1,572,864 bytes | 1,507,328 bytes |

TA browser Worker boot/init/respawn, 30 samples each, all init ok:

| Browser | Boot median / p95 | Ready-after-init median / p95 |
| --- | ---: | ---: |
| Chromium | 32.8 ms / 50.6 ms | 33.4 ms / 51.0 ms |
| Firefox | 65.0 ms / 136.0 ms | 65.0 ms / 137.0 ms |

Provisional performance targets (artifact <25 MiB compressed, respawn ≤1 s) are met;
numeric performance thresholds remain uncalibrated pending Product Owner decision
(plan section 6.3). Safari was not tested (documented risk per Q-4).

## 6. Dependency, license, and maintenance audit (T21)

Full details: `docs/dependency-license-audit.md` and
`docs/evidence/raw/license-audit.json`.

- 34 packages linked into `anvesana-wasm` (including 3 workspace crates and vendored eawk), all permissive: MIT, Apache-2.0, Unlicense, Unicode-3.0 alternatives; **no copyleft in shipped WASM**.
- Vendored `eawk 0.1.1` fork: **Apache-2.0** (`poc/engine/vendor/eawk/LICENSE`), 636 added / 92 removed Rust source lines; maintenance risk recorded (FL-11).
- Vendored `xterm.js`: **MIT** (`poc/harness/vendor/xterm/LICENSE`), unmodified, SHA-256 recorded.
- GPL oracle tools (`dash`, `bash`, coreutils, grep, sed, findutils, `gawk`, `onetrue-awk`) are in Docker CI/evidence only; not committed/shipped.
- Pinned reproducibility: `poc/engine/Cargo.lock` SHA-256 `0af158c1cdbcb8490725043a63258845b69d69a6d910d15a62fe2121391d870c`, `poc/smokes/Cargo.lock`, pinned Playwright 1.66.1.

## 7. CI and reproducibility

- Existing workflows `.github/workflows/oracle.yml` and `corpus.yml` unchanged.
- Added `.github/workflows/engine.yml` with three jobs:
  - **Engine:** pinned Rust 1.100.1 + Node 20.19.2, `cargo test --locked --workspace`, TA/TB/CLI builds, TA rebuild hash check against committed `poc/harness/engine.wasm`, TB import inspection (recorded 6 forbidden WASI imports), manifests, Node TA 22/22 smoke, TB WASI reactor 19/19 smoke, parse-only, persistence Node, core CLI suites (shell 288/288, Bash extras 84/84, utilities 349/349, eawk 294/294, awk-rs baseline 244/294, grading, VFS, limits 10/10, cancel 4/4, identity), mode identity, and 19 assertions in `poc/engine/scripts/check_evidence.py`.
  - **Browser:** rebuilds TA, runs Chromium + Firefox Playwright harness, persistence, and pipeline/cancellation tests, uploads fresh `pipeline-browser.json` evidence plus results/screenshots. Harness dependencies are installed with `npm ci` from committed `poc/harness/package-lock.json`.
  - **Docker-backed pipeline:** `needs: browser`, builds `anvesana-oracle:t01`, downloads fresh Chromium/Firefox browser evidence, runs the full T11 pipeline suite with `--browser-evidence`, and fails the job unless all S-B1–S-B10 criteria and 10/10 functional count are true.
- All WASM/CLI builds use `RUSTFLAGS="--remap-path-prefix=$HOME/.cargo=/cargo"` so Cargo registry absolute paths do not alter output across hosts; CI rebuilds TA and asserts it matches the committed SHA-256.
- Raw workflow artifacts (logs, CLI outputs, manifests) are uploaded by CI.

## 8. Evidence index

All files below are committed; paths are relative to repository root.

- `docs/failure-ledger.md`, `docs/evidence/raw/failure-ledger.json`
- `docs/dependency-license-audit.md`, `docs/evidence/raw/license-audit.json`, `patch-inventory.json`, `logs/eawk_vendor.diff`
- `docs/evidence/final-evidence-report.md`
- `docs/adr/ADR-011-poc-architecture-and-deviations.md`, `ADR-012-awk-engine-selection.md`, `ADR-013-pipeline-design-limitations.md`, `ADR-014-shared-engine-grading-persistence.md`
- Raw runs: `docs/evidence/raw/{shell,bash-extras,utilities,awk-eawk,awk-awkrs,awk-calculation,awk-failure-ledger,grading,vfs,limits,cancel,identity,mode-identity,node-smoke,tb-node-smoke,parse-only,persistence-node,persistence-browser,pipeline-browser,browser-harness,measurements,respawn-measurements,topology-evidence,toolchain,artifact-manifest-ta,artifact-manifest-tb,wasm-inspect-ta,wasm-inspect-tb,pipeline-suite-summary}.json`
- Raw reproducibility hashes: `docs/evidence/raw/reproducible-build-hashes.txt`
- Raw pipeline full output: `docs/evidence/raw/pipeline-suite.json.gz`
- Logs: `docs/evidence/logs/brush_{ta,tb}_build.log`, `xlink_{mixed_ta_rlib,control_tb_rlib}.log`, `repro_build_{a,b}.log`, `smoke_*`, `toolchain_final.json`
