# ADR-013: Pipeline design D2 bounded streaming (D1 baseline retained)

- Status: **ACCEPTED FOR PoC — D2 passes S-B1–S-B10; timing thresholds remain for Product Owner calibration** (ADR ratification pending)
- Date: 2026-12-22; updated 2026-12-23
- Context: Plan section 4.4; task T11; T05/T06 walking skeleton

## Context

Plan section 4.4 required comparing D1 sequential buffering and D2 cooperative bounded
stream scheduling against S-B1–S-B10 without relaxing criteria. The D1 baseline was
implemented first and recorded failures for S-B1, S-B2, S-B3, S-B4, and S-B10. The
follow-up implementation adds D2 as the primary pipeline path for simple streamable
stages while retaining the sequential path as fallback for unsupported or compound
stages.

D2 is a single-threaded pull chain suitable for the browser WASM target: a downstream
stage requests at most one 8 KiB chunk from its upstream at a time, with a 64 KiB
bounded pipe budget. No OS threads are introduced and TA remains zero-import. Streaming
stages include `yes`, `seq`, `cat`, `wc`, `grep`/`egrep`/`fgrep`, `cut`, `sort`, `uniq`,
`head`, and `tail`. Line buffering is bounded by `max_pipe_bytes`; an overlong line
ends with `pipeline stream limit exceeded` and clean restore.

## Evidence

Source: `docs/evidence/raw/pipeline-suite-summary.json`, full raw
`pipeline-suite.json.gz`, `cancel.json`, `pipeline-browser.json`,
limits evidence `limits.json`.

| Criterion | Result | Measured outcome |
| --- | --- | --- |
| S-B1 bounded streams | **Pass 2/2** | Peak RSS 4,768 KB at 10 MB vs 4,956 KB at 200 MB, ratio **1.039** (limit ≤1.1); output matches oracle. Historical D1 failure was ratio **18.759**. |
| S-B2 backpressure | **Pass** | `queueCapacityDeclared: 65536`, `chunkBytes: 8192`, 18 samples; bytes produced/consumed 147,456/147,456; `maxInFlightBytes: 8192` vs in-flight limit 73,728; peak RSS 4,536 KB. Historical D1 failure had no queues/counters and ~104 MB RSS. |
| S-B3 early closure | **Pass 8/8** | `earlyCloseWithinBound: true`; producer drains at most 64 KiB after downstream close and gets status 141 when it does not finish within budget, matching bash with/without `pipefail`. Historical D1 failure was 5/8. |
| S-B4 producer cancellation | **Pass 4/4** | Cooperative cancel ends `shell_while_true` 10.21 ms, `awk_begin_loop` 10.19 ms, `yes|sort` 26.66 ms, `yes|cat|cat` 23.23 ms; all status 124, `limitHit: true`, session usable. Worker kill + snapshot restore passes in Chromium/Firefox. Historical D1 failure left the two `yes` cases uncancelled. |
| S-B5 stderr isolation | **Pass 30/30** | Descriptor semantics and stream tagging. |
| S-B6 large input | **Pass 8/8** | 1/10/50 MB file+stream and 50 MB sort match oracle. |
| S-B7 no-deadlock fuzz | **Pass 1000/1000** | Zero deadlocks/panics. |
| S-B8 shell constructs | **Pass 25/25** | Oracle-identical. |
| S-B9 status/pipefail/PIPESTATUS | **Pass 20/20** | Matches bash. |
| S-B10 Worker interrupt | **Pass** | Browser evidence Chromium 8/8, Firefox 8/8; `observedDuringExec: true` in both; interrupt latency after dispatch 0.6 ms Chromium / 1.0 ms Firefox; exec ends status 124 with `interrupted: true`, `restored: true`, session usable. Historical D1 failure queued interrupt until exec returned. |

## Decision

Adopt D2 bounded streaming for eligible pipeline stages in the PoC. Preserve the D1
sequential path as fallback for unsupported/compound stages. The historical D1 failure
outcomes remain recorded in the ledger and test evidence trail rather than being erased;
the current acceptance result is all 10 pipeline criteria passing under D2 with no
criterion weakened. Numeric timing thresholds for S-B4/S-B10 remain uncalibrated pending
Product Owner decision (FL-13).

## Consequences

- Positive: bounded memory and backpressure, early-closure/SIGPIPE and `pipefail`
  semantics, cooperative cancellation of unbounded producers and loops, and responsive
  browser interrupts during active execution.
- Negative / open: streaming covers the listed simple stages; compound or unsupported
  pipelines use the sequential fallback. Supervisor interrupt kills and respawns the
  inner Worker, so an interrupted exec loses in-flight partial output and is reported as
  a clean status-124 limit/interrupt with snapshot restored. Remaining non-pipeline gaps
  are tracked separately in `docs/failure-ledger.md`.

## Related

`docs/failure-ledger.md` (FL-01–FL-05 resolved; FL-06, FL-07, FL-10, FL-12, FL-13 open),
`docs/evidence/raw/pipeline-suite-summary.json`,
`docs/evidence/raw/pipeline-browser.json`.
