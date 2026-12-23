# Anvesana Phase 2 P0 — Failure Ledger (T22)

Generated 2026-12-22; updated 2026-12-23 after the D2 bounded-streaming pipeline
follow-up. Frozen evidence is under `docs/evidence/`. Machine-readable form:
`docs/evidence/raw/failure-ledger.json`. This ledger records every measured failure,
partial result, deviation, and material open risk. Criteria were not relaxed.

## Summary

**The PoC satisfies every functional acceptance gate measured for Phase 2 P0, including
pipeline criteria S-B1–S-B10 under design D2 (pull-based bounded streaming).** The
C1 custom-interpreter / G1 topology governance deviation still requires explicit Product
Owner ratification. Component and comparison gaps remain recorded: `brush-core` was
rejected after failing S1 on both WASM targets, `uu_cat` does not compile on TA, `awk-rs`
fails AWK gates and is not selected, and the TB browser WASI shim was not implemented.
Safari remains untested and numeric performance thresholds remain uncalibrated.

| Status | Count | IDs |
| --- | ---: | --- |
| RESOLVED in D2 follow-up (historical FAIL retained below) | 5 | FL-01, FL-02, FL-03, FL-04, FL-05 |
| DEVIATION (PO ratification required) | 1 | FL-06 |
| REJECTED component | 1 | FL-07 |
| FAIL (component / comparison only) | 2 | FL-08, FL-09 |
| PARTIAL | 1 | FL-10 |
| RISK / UNTESTED / OPEN | 3 | FL-11, FL-12, FL-13 |
| NOTE | 1 | FL-14 |

## Pipeline criteria — resolved in D2 follow-up

The D1 baseline failures below are preserved as historical evidence. D2 replaced the
baseline with a single-threaded pull chain for simple streamable stages (`yes`, `seq`,
`cat`, `wc`, `grep`/`egrep`/`fgrep`, `cut`, `sort`, `uniq`, `head`, `tail`) using 8 KiB
chunks and a 64 KiB bounded queue budget, with early-close drain, cooperative
cancellation, and line-overflow limits. Unsupported or compound stages retain the
sequential fallback. Criteria were not relaxed.

| ID | Area / criterion | Result | Evidence | Analysis and resolution |
| --- | --- | --- | --- | --- |
| FL-01 | Pipeline S-B1 bounded streams | **RESOLVED** | Historical D1 (`pipeline-suite.json.gz`): peak RSS 114,852 KB at 10 MB vs 2,154,564 KB at 200 MB, ratio **18.759** (limit ≤1.1). Current D2 (`pipeline-suite-summary.json`): 4,768 KB at 10 MB vs 4,956 KB at 200 MB, ratio **1.039**; 2/2 outputs match oracle. | D2 streams chunks without materializing whole stages, so memory stays bounded as input grows. Output remains oracle-identical. |
| FL-02 | Pipeline S-B2 backpressure | **RESOLVED** | Historical D1: `queueCapacityDeclared: 0`, `countersAvailable: false`, peak RSS 104,236 KB on 10 MB input. Current D2: `queueCapacityDeclared: 65536`, `chunkBytes: 8192`, `countersAvailable: true`, 18 samples, bytes produced/consumed 147,456/147,456, `maxInFlightBytes: 8192`, in-flight limit 73,728, `inFlightWithinBound: true`, peak RSS 4,536 KB; `bytesAfterClose: 65536`. | Pull-based handoff bounds in-flight bytes to at most one chunk (8 KiB), well inside queue capacity + one chunk; producer and consumer byte counters are exposed in `pipelineStats`. |
| FL-03 | Pipeline S-B3 early closure | **RESOLVED** | Historical D1: 5/8 matched; pipefail probes with `yes \| head -n 1`, `seq 1 100000000 \| head -n 3`, `yes \| grep -m1 y` returned 0 instead of oracle 141. Current D2: **8/8 matched**, `earlyCloseWithinBound: true`. | Early-exit consumers stop pulling immediately. The producer drains at most the 64 KiB pipe budget: an upstream that finishes within budget exits 0, otherwise it receives broken-pipe status 141, matching bash with and without `pipefail`. |
| FL-04 | Pipeline S-B4 producer cancellation | **RESOLVED** | Historical D1 (`cancel.json`): `yes_sort` and `yes_cat_cat` exited 0 before cancellation (`cooperativeCancelled: false`). Current D2 (`cancel.json` and `pipeline-suite-summary.json`): **4/4** cooperative cases cancel with status 124, `limitHit: true`, session usable — `shell_while_true` 10.21 ms, `awk_begin_loop` 10.19 ms, `yes_sort` 26.66 ms, `yes_cat_cat` 23.23 ms. Worker kill + snapshot restore remains verified in `pipeline-browser.json` (Chromium 8/8, Firefox 8/8). | `yes` is now a genuinely unbounded streaming producer and streaming stages poll the cooperative cancel token at chunk/record boundaries. The Worker terminate/respawn path remains the hard backstop in browsers. |
| FL-05 | Pipeline S-B10 Worker interrupt responsiveness | **RESOLVED** | Historical D1 (`pipeline-browser.json`): `observedDuringExec: false` in Chromium/Firefox; interrupt queued ~239–268 ms until synchronous exec returned. Current D2: Chromium exec 55.8 ms, interrupt dispatched at 20 ms, observed after 0.6 ms; Firefox exec 116 ms, interrupt dispatched at 21 ms, observed after 1.0 ms; both `observedDuringExec: true`, status 124, `interrupted: true`, `restored: true`, session usable, browser pipeline checks 8/8 each. | The harness Worker is a supervisor that runs the engine in an inner Worker. An interrupt during active execution terminates the inner Worker immediately, acknowledges the interrupt, respawns and re-initializes it, restores the pre-exec snapshot, and resolves the original exec as interrupted status 124. Numeric timing thresholds remain calibration work (FL-13). |

## Governance deviation and rejected component

| ID | Area / criterion | Result | Evidence | Analysis and required action |
| --- | --- | --- | --- | --- |
| FL-06 | C1 custom interpreter approval / G1 topology rule | **DEVIATION** | Plan sections 2.2, 2.4, 3.3, 12; `docs/evidence/raw/topology-evidence.json`, `docs/evidence/raw/patch-inventory.json`. | `brush-core` failed S1 on both targets. A custom Rust shell interpreter (~7,959 LOC) plus VFS (~742 LOC) was implemented under the owner's broad instruction to finish the PoC, without a separately recorded Product Owner approval specifically for C1. No topology satisfied the formal G1 brush-core test; TA (single `wasm32-unknown-unknown` module, zero imports) was implemented with C1. **The Product Owner must ratify C1 and TA, or redirect the approach.** |
| FL-07 | S1 — `brush-core` builds on TA/TB | **REJECTED** | `docs/evidence/logs/brush_ta_build.log`, `docs/evidence/logs/brush_tb_build.log`; `brush-core 0.3.5` + `tokio 1.55.0` fails with `tokio::sync` private/disabled errors on both targets. | Platform audit estimates 2,000–4,000 source lines to replace processes, signals, async runtime/mutex, filesystem/descriptors, and stdio/terminal assumptions. Not shipped. |

## Component failures, partial results, risks, and open items

| ID | Area / criterion | Result | Evidence | Note |
| --- | --- | --- | --- | --- |
| FL-08 | Topology S8 — uutils `uu_cat` on TA | **FAIL** | `docs/evidence/logs/smoke_uu_cat_smoke_wasm32-unknown-unknown.log`; host and TB variants pass, TA compile fails `E0432` on `crate::platform::is_safe_overwrite`. | uutils is not linked or shipped; utilities are own Rust implementations. Only affects future uutils adoption on TA. |
| FL-09 | AWK — `awk-rs` gates | **FAIL** | `docs/evidence/raw/awk-calculation.json`, `docs/evidence/raw/awk-failure-ledger.json`; **244/294 (83.0%)**: REQ 108/120, INT 35/60, EXT 94/102, CON 7/12. Micro 90.99%, macro 91.13%, minimum category 61.11% (`records`). 45 engine bugs, 5 gawk-only CON behaviors. TA smoke also panics in `std::env::vars_os`. | Required 100% REQ/INT gates, 95% micro/macro, and 90% category floor all fail. `awk-rs` is not selected; `eawk` (294/294, all gates) is selected. All 50 failures are itemized in the AWK failure ledger. |
| FL-10 | TB browser WASI shim | **PARTIAL** | `docs/evidence/raw/tb-node-smoke.json` (19/19 Node WASI reactor); `docs/evidence/raw/wasm-inspect-tb.json` (6 `wasi_snapshot_preview1` imports). | TB builds and runs as a `wasm32-wasip1` reactor under Node WASI; no browser WASI shim or browser Worker was implemented. The inspector flags the six WASI imports against the zero-import TA policy. TB is not selected. |
| FL-11 | eawk maintenance risk | **RISK** | `docs/evidence/raw/patch-inventory.json`; `docs/evidence/logs/eawk_vendor.diff`. | Patched local fork: **636 added / 92 removed** Rust source lines across 8 source files plus `Cargo.toml`. `eawk 0.1.1` is a young 0.x crate; Apache-2.0 license confirmed. Upstream submission not attempted. |
| FL-12 | Safari | **UNTESTED** | Plan section 2.2 Q-4 permits documented absence. | Browser evidence covers Chromium and Firefox only. |
| FL-13 | Performance thresholds | **OPEN** | `docs/evidence/raw/measurements.json`, `docs/evidence/raw/respawn-measurements.json`. | Current baseline: TA 1,726,472 raw / 588,882 gzip / 410,597 brotli; TA cold median 12.69 ms, warm median 5.06 ms; TB 1,765,162 / 610,481 / 428,286; TB cold median 15.10 ms, warm median 5.34 ms; 30 respawn samples per browser (Chromium boot median 32.8 ms, Firefox 65.0 ms). Numeric thresholds remain for Product Owner calibration per plan section 6.3. |
| FL-14 | Limits `create_10000_files` snapshot | **NOTE** | `docs/evidence/raw/limits.json`. | Scenario deliberately creates files until VFS quota (`snapshotUnchanged: false`, `cleanRestore: true`). It is counted contained and restored (10/10). |

## Passed gates (for contrast; full detail in final evidence report)

- Shell conformance **288/288**, Bash extras **84/84**, utilities **349/349** (28 tools, every tool 100%).
- AWK `eawk` **294/294**: REQ 120/120, INT 60/60, EXT 102/102, CON 12/12; micro 100%, macro 100%, no category below 100%.
- VFS **88/88** native-oracle cases plus **11/11** isolation/quota probes; snapshot restore byte-identical.
- Grading **REF 20/20, VA 30/30, KIA 60/60, PAA 40/40**; workspace hash unchanged.
- Resource limits **10/10** contained and restored (including `huge_single_line` with bounded streaming limit stop and clean restore).
- Same artifact/manifest across workspace/challenge/validator; 100 challenge runs leave workspace byte-identical.
- Pipeline functional tests **S-B1 2/2, S-B2 bounded, S-B3 8/8, S-B4 4/4 cooperative, S-B5 30/30, S-B6 8/8, S-B7 1000/1000, S-B8 25/25, S-B9 20/20, S-B10 observed during exec in Chromium/Firefox** — 10/10 criteria pass under D2.
- Browser harness Chromium 27/27 + Firefox 27/27; browser persistence 9/9 + 9/9; browser pipeline 8/8 + 8/8; Node TA smoke 22/22; TB reactor smoke 19/19.
