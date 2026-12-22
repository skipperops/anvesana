# ADR-012: AWK engine selection — eawk

- Status: **PROPOSED — pending Product Owner approval at G3**
- Date: 2026-12-22
- Context: Plan sections 4.6, 4.6.1, 5, 6.2; tasks T15–T17

## Context

Both `eawk` and `awk-rs` were evaluated against the same frozen 294-case corpus with
fixed strata and formulas: REQ 120, EXT 102, INT 60, CON 12, AMB 0. Gates: REQ 100%,
INT 100%, overall micro ≥95%, overall macro ≥95%, EXT-only ≥90%, every category ≥90%,
AMB ≤3%.

## Evidence

Source: `docs/evidence/raw/awk-calculation.json`, `awk-failure-ledger.json`,
`awk-eawk.json`, `awk-awkrs.json`.

| Engine | Total | REQ | INT | EXT | CON | Micro | Macro | Min category | Gates |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| eawk 0.1.1 (patched fork) | 294/294 | 120/120 | 60/60 | 102/102 | 12/12 | 100% | 100% | 100% | **PASS** |
| awk-rs 0.2.0 | 244/294 | 108/120 | 35/60 | 94/102 | 7/12 | 90.99% | 91.13% | 61.11% | **FAIL** |

- 50 `awk-rs` failures are fully itemized and classified: 45 engine bugs, 5 gawk-only COND
  behaviors. It fails REQ, INT, micro, macro, and category floors. Its TA smoke also
  panics on `std::env::vars_os`.
- `eawk` exposes all 12 conditional features. Patch inventory: 636 added / 92 removed
  Rust source lines across 8 source files plus Cargo.toml; Apache-2.0 license confirmed.
- Both engines sit behind the internal `AwkEngine` trait (`anvesana-engine/src/awk.rs`),
  so the choice remains swappable.

## Decision

Select **eawk** (patched local fork) as the default AWK engine. Keep the `awk-rs`
adapter compiled only as a comparison adapter; no criterion is relaxed. Record the
patch maintenance/upstream risk and pin the fork in `Cargo.lock`.

## Consequences

- Positive: 100% AWK conformance including all CON features; all gates pass on the frozen
  corpus; swappable adapter maintained.
- Negative / open: local fork of a young 0.x crate must be maintained or upstreamed
  (FL-11); upstream changes to the fork are not submitted.

## Related

`docs/evidence/raw/awk-calculation.json`, `docs/evidence/raw/awk-failure-ledger.json`,
`docs/evidence/logs/eawk_vendor.diff`, `docs/failure-ledger.md` (FL-09, FL-11).
