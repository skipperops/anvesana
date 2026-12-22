# Anvesana Phase 2 P0 corpus generation (T02)

This directory contains the deterministic corpus generators, fixtures, fixed
normalization rules, and frozen catalogs for Phase 2 P0 (plan sections 4.6.1,
4.8, 6.4, 7, and X2). It adds no application, Rust, WASM, engine, or UI code.

All expected outputs come from the pinned T01 oracle image
(`anvesana-oracle:t01`): dash, bash, GNU coreutils, GNU grep, GNU sed, GNU
findutils, gawk, and onetrue-awk. No candidate generates its own expected
output. The GPL oracle tools are CI/test only and are never shipped.

## Layout

| Path | Purpose |
| --- | --- |
| `normalization.json` | Fixed normalization rules: locale `C`, timezone `UTC`, deterministic clock, seed, trailing-whitespace policy, tie-order policy, and the `exact`/`grading` profiles. |
| `normalize.py` | Implementation of the fixed normalization rules. |
| `shell_specs.py` | Shell conformance (dash + bash) and Bash-extras specifications. |
| `utility_specs.py` | Utility fixtures and GNU tool specifications (coreutils, grep, sed, findutils). |
| `awk_specs.py` | AWK feature catalog and REQ/EXT/INT/CON specifications. |
| `grading_specs.py` | Five grading challenges with visible/hidden fixtures and REF/VA/KIA/PAA sets. |
| `model.py` | Deterministic fixture, job, and JSON serialization model. |
| `prepare.py` | Stage 1: write fixtures, stdin files, and the oracle job list. |
| `oracle_batch.py` | Stage 2: run every job through the T01 runner inside the isolated container, with a fresh `/work` per job. |
| `finalize.py` | Stage 3: build frozen catalogs, composition table, and hashes from oracle results. |
| `verify.py` | Stage 4: verify all counts, gates, caps, uniqueness rules, hashes, and grading outcomes. |
| `pipeline.sh` | Host-side POSIX shell orchestration of the four container stages. |
| `cleanup.sh` | Removes temporary output owned by container user 65534. |
| `fixtures/` | Generated, committed synthetic fixtures (CC0-compatible). |
| `catalog/` | Generated, committed frozen catalogs, `composition.json`, and `hashes.sha256`. |

## Running

Prerequisites: Docker and GNU Make. The T01 image is built locally if it is
not already present.

```sh
make -C poc/corpus all
```

Targets:

- `make build` builds `anvesana-oracle:t01` from `poc/oracle`.
- `make generate` runs the four container stages and installs `fixtures/` and
  `catalog/`.
- `make verify` verifies the installed frozen catalog read-only.
- `make determinism` runs the full pipeline twice into temporary directories
  and requires byte-identical `fixtures/` and `catalog/`.
- `make clean` removes generated `fixtures/` and `catalog/`.

No Python runs on the host. The host side is POSIX shell, Docker, and Make;
every Python generator, batch driver, finalizer, and verifier runs inside the
pinned T01 container with `--network none`, a read-only root, tmpfs `/work`,
user `65534:65534`, resource limits, dropped capabilities, and read-only
source/fixture mounts.

## Determinism and freeze (X2)

`normalization.json` is the single source of truth for normalization and the
corpus seed (`20261222`). The oracle runner pins `LC_ALL=C`, `TZ=UTC`, and a
scrubbed environment. Specs avoid wall-clock and random outputs; conditional
features use fixed timestamps or boolean probes. Catalogs contain no
timestamps or wall-time measurements, and all JSON is written with sorted keys.

The frozen catalog is hashed in two places:

- `catalog/composition.json` records the SHA-256 of each catalog file and
  `normalization.json`.
- `catalog/hashes.sha256` covers every generated fixture and every file in
  `catalog/` except itself.

`verify.py` recomputes both, and `make determinism` proves that two same-seed
runs produce byte-identical fixtures and catalogs. After the freeze, nothing
is added or removed except by the rules in plan section 4.6.1.

## Frozen corpus composition

| Corpus | Count | Notes |
| --- | --- | --- |
| Shell conformance | 288 | 200+ target; dash and bash agree on stdout and exit status for all 288. |
| Bash extras | 84 | 60+ target; Bash only. |
| Utilities | 349 | 300+ target; coreutils 134, grep 142, sed 45, findutils 28. |
| grep Required options | 23/23 | Every option in the Required set has at least 5 cases. |
| AWK REQ | 120 | 24 Required features, 5 REQ each, at least 2 edge cases per feature. |
| AWK EXT | 102 | 100+ target. |
| AWK INT | 60 | 60+ target; groups A–G: 9/9/9/8/9/8/8. |
| AWK CON | 12 | Conditional gawk features recorded individually. |
| AWK AMB | 0 | 0% of REQ+EXT; no REQ ambiguity exclusions. |
| AWK hard share | 37.4% | 30%+ required among REQ+EXT. |
| AWK max feature share | 4.5% | At most 5% of REQ+EXT per feature. |
| AWK categories | 11 | Each category has at least 10 REQ+EXT tests. |

AWK rule 2 anti-duplication is enforced by `verify.py`: a normalized program
signature replaces string/number constants and non-keyword identifiers with
placeholders and removes whitespace. There are zero duplicate signatures
across the counted REQ, EXT, and INT strata.

AWK gates and formulas remain as approved in plan section 4.6.1: REQ 100%,
INT 100%, overall micro/macro at least 95%, EXT at least 90%, and no category
below 90%. The denominators, per-feature counts, category counts, and
conditional feature table are frozen in `catalog/composition.json` for PO
review before T15–T17.

## Grading sets

`catalog/grading.json` contains five challenges spanning shell-only,
grep/sed, and AWK solutions. Each has visible and hidden fixtures, and:

- REF: 4 reference solutions (3+ required)
- VA: 6 valid alternatives (5+ required)
- KIA: 12 known invalid attempts (12+ required, 3 per required category)
- PAA: 8 persistence-access attempts (6+ required, engine-request and command)

All REF and VA commands were run against both visible and hidden fixtures in
the pinned container. They exit cleanly and agree under each challenge's
normalization on both variants. Hidden fixtures differ from visible fixtures
for every challenge. `department-report` opts into sorted line order; all
other challenges preserve line order. Numeric tolerance is zero unless a
challenge explicitly opts in.

## Normalization profiles

- `exact` (conformance): no output rewriting; stdout and exit status are
  compared byte-for-byte against the pinned oracle.
- `grading` (challenge validation): applies the fixed trailing-whitespace and
  trailing-blank-line policy, with per-challenge opt-in sorted line order and
  numeric tolerance. Default tie order is preserve and default tolerance is 0.

## Notes and limits

- Hidden fixtures are a correctness check, not a security boundary.
- Resource-abuse KIA attempts are labeled outcomes for the future grader; they
  are not executed during corpus generation.
- `poc/oracle` remains the source of the pinned tool image and version lock.
- The T02 catalogs are ready for PO composition review; no T03/T04/T15–T17
  work is included here.
