# ADR-013: Pipeline design D1 baseline and failed stream acceptance

- Status: **FAILED ACCEPTANCE — requires Product Owner decision** (implement D2 or accept documented limitation)
- Date: 2026-12-22
- Context: Plan section 4.4; task T11; T05/T06 walking skeleton

## Context

Plan section 4.4 required comparing D1 sequential buffering and D2 cooperative bounded
stream scheduler against S-B1–S-B10, without relaxing criteria. The PoC implemented D1:
each pipeline stage runs to completion into memory buffers, then the next stage runs.

## Evidence

Source: `docs/evidence/raw/pipeline-suite-summary.json`, full raw
`pipeline-suite.json.gz`, `cancel.json`, `pipeline-browser.json`.

| Criterion | Result | Measured outcome |
| --- | --- | --- |
| S-B1 bounded streams | **FAIL** | Peak RSS ratio 200 MB / 10 MB = **18.759** (limit ≤1.1); output matched oracle. |
| S-B2 backpressure | **FAIL** | No queues/counters; 10 MB producer fully buffered (peak RSS ~104 MB). |
| S-B3 early closure | **FAIL** | 5/8 matched; pipefail probes expecting 141 return 0. |
| S-B4 producer cancellation | **FAIL** | Only shell while-true and AWK BEGIN loop cooperatively cancel (~10 ms). `yes|sort` and `yes|cat|cat` finish before cancel because `yes` is finite; utility loops do not poll cancel. Worker hard kill + snapshot restore works in browser. |
| S-B10 Worker interrupt | **FAIL** | Sync Worker exec queues interrupt until command returns (`observedDuringExec:false` in Chromium/Firefox); main thread stays responsive; reset works. |
| S-B5 stderr isolation | Pass 30/30 | Descriptor semantics and stream tagging. |
| S-B6 large input | Pass | 1/10/50 MB file+stream and 50 MB sort match oracle; one clean documented limit-stop case. |
| S-B7 no-deadlock fuzz | Pass 1000/1000 | Zero deadlocks/panics. |
| S-B8 shell constructs | Pass 25/25 | Oracle-identical. |
| S-B9 status/pipefail/PIPESTATUS | Pass 20/20 | Non-infinite pipelines match bash. |

## Decision

Do not claim pipeline acceptance. The PoC ships D1 only as a measured baseline, with
these failures recorded. A follow-up decision is required: implement D2 cooperative
bounded queues and chunked streaming, or approve a documented limitation for this scope.
Worker terminate/respawn remains the hard cancellation backstop in browsers.

## Consequences

- Positive: functional pipelines, redirection, fuzz pipelines, grading, and utilities work
  deterministically for bounded inputs.
- Negative: memory scales with input; infinite producers/early closure and in-Worker
  interrupt are not handled per plan. Criteria S-B1–S-B4 and S-B10 remain unmet.

## Related

`docs/failure-ledger.md` (FL-01–FL-05), `docs/evidence/raw/pipeline-suite-summary.json`,
`docs/evidence/raw/pipeline-browser.json`.
