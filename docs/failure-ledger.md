# Anvesana Phase 2 P0 — Failure Ledger (T22)

Generated 2026-12-22 from the frozen evidence under `docs/evidence/`. Machine-readable
form: `docs/evidence/raw/failure-ledger.json`. This ledger records every measured
failure, partial result, deviation, and material open risk. Criteria were not relaxed.

## Summary

**The PoC is complete as an evidence package, but it does not satisfy every Phase 2 P0
acceptance criterion.** The blocking failures are the stream/pipeline criteria
S-B1, S-B2, S-B3, S-B4, and S-B10, plus the C1/G1 governance deviation. Most other
functional gates pass.

| Status | Count | IDs |
| --- | ---: | --- |
| FAIL | 7 | FL-01, FL-02, FL-03, FL-04, FL-05, FL-08, FL-09 |
| DEVIATION | 1 | FL-06 |
| REJECTED component | 1 | FL-07 |
| PARTIAL | 1 | FL-10 |
| RISK / UNTESTED / OPEN | 4 | FL-11, FL-12, FL-13, FL-14 |

## Blocking failure ledger

| ID | Area / criterion | Result | Evidence | Analysis and required action |
| --- | --- | --- | --- | --- |
| FL-01 | Pipeline S-B1 bounded streams | **FAIL** | `docs/evidence/raw/pipeline-suite.json.gz`; summary: peak RSS 114,852 KB at 10 MB vs 2,154,564 KB at 200 MB, ratio **18.759** (limit ≤ 1.1). Output matched the oracle. | D1 sequential buffering materializes whole stages; peak memory scales with input. Implement D2 bounded queues or obtain explicit Product Owner acceptance of a documented limitation. |
| FL-02 | Pipeline S-B2 backpressure | **FAIL** | `docs/evidence/raw/pipeline-suite.json.gz`; `queueCapacityDeclared: 0`, `countersAvailable: false`, peak RSS 104,236 KB on 10 MB input. | D1 has no pipes/queues or producer/consumer sampling; the producer finishes before the consumer. Required: bounded queues and byte counters sampled against queue capacity + one chunk. |
| FL-03 | Pipeline S-B3 early closure | **FAIL** | `docs/evidence/raw/pipeline-suite.json.gz`; **5/8** matched. With `set -o pipefail`, `yes \| head -n 1`, `seq 1 100000000 \| head -n 3`, and `yes \| grep -m1 y` return 0 instead of the oracle 141. | Producers run to completion; there is no early-close broken-pipe signal. Engine `yes` is finite, which masks infinite-producer behavior. Required: D2 early closure and pipefail/SIGPIPE status semantics. |
| FL-04 | Pipeline S-B4 producer cancellation | **FAIL** | `docs/evidence/raw/cancel.json`; `shell_while_true` and `awk_begin_loop` cooperatively cancel in ~10 ms and session stays usable. `yes_sort` and `yes_cat_cat` exit 0 before cancellation (`cooperativeCancelled: false`). Worker hard kill + snapshot restore passes in `docs/evidence/raw/pipeline-browser.json`. | Utility loops do not poll cancellation and `yes` is finite, so not all four producer cases end by cooperative cancel or Worker kill as specified. Required: cancellable utility loops/`yes` or PO acceptance of the Worker-kill backstop. |
| FL-05 | Pipeline S-B10 Worker interrupt responsiveness | **FAIL** | `docs/evidence/raw/pipeline-browser.json`: Chromium exec 267.5 ms, Firefox 239 ms; `observedDuringExec: false`; `interruptLatencyAfterDispatchMs` ≈ 0 only after exec returned; `mainThreadTimerTickDuringExecMs: 0`; reset works. | Worker `exec` is synchronous, so the main-thread interrupt message is queued behind it. Worker terminate remains the hard backstop. Timing thresholds are calibration work; the functional "observed at next yield" criterion is not met. |
| FL-08 | Topology S8 — uutils `uu_cat` on TA | **FAIL** | `docs/evidence/logs/smoke_uu_cat_smoke_wasm32-unknown-unknown.log`; host and TB variants pass, TA compile fails `E0432` on `crate::platform::is_safe_overwrite`. | uutils is not linked or shipped; utilities are own Rust implementations. Only affects future uutils adoption on TA. |
| FL-09 | AWK — `awk-rs` gates | **FAIL** | `docs/evidence/raw/awk-calculation.json`, `docs/evidence/raw/awk-failure-ledger.json`; **244/294 (83.0%)**: REQ 108/120, INT 35/60, EXT 94/102, CON 7/12. Micro 90.99%, macro 91.13%, minimum category 61.11% (`records`). 45 engine bugs, 5 gawk-only CON behaviors. TA smoke also panics in `std::env::vars_os`. | Required 100% REQ/INT gates, 95% micro/macro, and 90% category floor all fail. `awk-rs` is not selected; `eawk` (294/294, all gates) is selected. All 50 failures are itemized in the AWK failure ledger. |

## Governance deviation and rejected component

| ID | Area / criterion | Result | Evidence | Analysis and required action |
| --- | --- | --- | --- | --- |
| FL-06 | C1 custom interpreter approval / G1 topology rule | **DEVIATION** | Plan sections 2.2, 2.4, 3.3, 12; `docs/evidence/raw/topology-evidence.json`, `docs/evidence/raw/patch-inventory.json`. | `brush-core` failed S1 on both targets. A custom Rust shell interpreter (~7,959 LOC) plus VFS (~742 LOC) was implemented under the owner's broad instruction to finish the PoC, without a separately recorded Product Owner approval specifically for C1. No topology satisfied the formal G1 brush-core test; TA (single `wasm32-unknown-unknown` module, zero imports) was implemented with C1. **The Product Owner must ratify C1 and TA, or redirect the approach.** |
| FL-07 | S1 — `brush-core` builds on TA/TB | **REJECTED** | `docs/evidence/logs/brush_ta_build.log`, `docs/evidence/logs/brush_tb_build.log`; `brush-core 0.3.5` + `tokio 1.55.0` fails with `tokio::sync` private/disabled errors on both targets. | Platform audit estimates 2,000–4,000 source lines to replace processes, signals, async runtime/mutex, filesystem/descriptors, and stdio/terminal assumptions. Not shipped. |

## Partial results, risks, and open items

| ID | Area / criterion | Result | Evidence | Note |
| --- | --- | --- | --- | --- |
| FL-10 | TB browser WASI shim | **PARTIAL** | `docs/evidence/raw/tb-node-smoke.json` (19/19 Node WASI reactor); `docs/evidence/raw/wasm-inspect-tb.json` (6 `wasi_snapshot_preview1` imports). | TB builds and runs as a `wasm32-wasip1` reactor under Node WASI; no browser WASI shim or browser Worker was implemented. The inspector flags the six WASI imports against the zero-import TA policy. TB is not selected. |
| FL-11 | eawk maintenance risk | **RISK** | `docs/evidence/raw/patch-inventory.json`; `docs/evidence/logs/eawk_vendor.diff`. | Patched local fork: **636 added / 92 removed** Rust source lines across 8 source files plus `Cargo.toml`. `eawk 0.1.1` is a young 0.x crate; Apache-2.0 license confirmed. Upstream submission not attempted. |
| FL-12 | Safari | **UNTESTED** | Plan section 2.2 Q-4 permits documented absence. | Browser evidence covers Chromium and Firefox only. |
| FL-13 | Performance thresholds | **OPEN** | `docs/evidence/raw/measurements.json`, `docs/evidence/raw/respawn-measurements.json`. | Baseline sizes/start/memory/30-sample respawn recorded; numeric thresholds remain for Product Owner calibration per plan section 6.3. |
| FL-14 | Limits `create_10000_files` snapshot | **NOTE** | `docs/evidence/raw/limits.json`. | Scenario deliberately creates files until VFS quota (`snapshotUnchanged: false`, `cleanRestore: true`). It is counted contained and restored (10/10). |

## Passed gates (for contrast; full detail in final evidence report)

- Shell conformance **288/288**, Bash extras **84/84**, utilities **349/349** (28 tools, every tool 100%).
- AWK `eawk` **294/294**: REQ 120/120, INT 60/60, EXT 102/102, CON 12/12; micro 100%, macro 100%, no category below 100%.
- VFS **88/88** native-oracle cases plus **11/11** isolation/quota probes; snapshot restore byte-identical.
- Grading **REF 20/20, VA 30/30, KIA 60/60, PAA 40/40**; workspace hash unchanged.
- Resource limits **10/10** contained and restored.
- Same artifact/manifest across workspace/challenge/validator; 100 challenge runs leave workspace byte-identical.
- Pipeline functional tests S-B5 30/30, S-B6 pass (7 oracle matches plus one clean documented limit case), S-B7 1000/1000, S-B8 25/25, S-B9 20/20.
- Browser harness Chromium 27/27 + Firefox 27/27; browser persistence 9/9 + 9/9; browser pipeline 7/7 + 7/7; Node TA smoke 22/22; TB reactor smoke 19/19.
