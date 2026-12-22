# Anvesana Phase 2 P0 — Dependency, License, and Maintenance Audit (T21)

Date: 2026-12-22. Machine-readable source: `docs/evidence/raw/license-audit.json`
(generated from `cargo metadata` JSON saved during audit). Lockfile:
`poc/engine/Cargo.lock`, SHA-256 `0af158c1cdbcb8490725043a63258845b69d69a6d910d15a62fe2121391d870c`.

## 1. Verdict

- **All 34 packages resolved into the shipped `anvesana-wasm` TA artifact are permissive** (MIT, Apache-2.0, Unlicense, or Unicode-3.0 alternatives). No GPL/AGPL/LGPL/copyleft dependency is linked or shipped.
- **eawk 0.1.1 (vendored patched fork) is Apache-2.0**, license file retained at `poc/engine/vendor/eawk/LICENSE`.
- **xterm.js is MIT**, unmodified, license retained at `poc/harness/vendor/xterm/LICENSE`.
- **GPL oracle tools are test/CI-only** inside Docker image `anvesana-oracle:t01`; no oracle binary or source is committed or shipped.
- Shipped source is Apache-2.0 (workspace `license = "Apache-2.0"`). Compatible with Apache-2.0 distribution.

## 2. License counts for packages linked into `anvesana-wasm`

| License expression | Packages |
| --- | ---: |
| MIT OR Apache-2.0 | 22 |
| Apache-2.0 | 4 (includes 3 Anvesana workspace crates + eawk fork) |
| MIT | 3 |
| Unlicense OR MIT | 2 |
| Apache-2.0 OR MIT | 2 |
| (MIT OR Apache-2.0) AND Unicode-3.0 | 1 |
| **Total** | **34** |

## 3. Linked package inventory

| Package | Version | License |
| --- | --- | --- |
| anvesana-engine | 0.1.0 | Apache-2.0 |
| anvesana-vfs | 0.1.0 | Apache-2.0 |
| anvesana-wasm | 0.1.0 | Apache-2.0 |
| eawk (vendored fork) | 0.1.1 | Apache-2.0 |
| awk-rs | 0.2.0 | MIT OR Apache-2.0 |
| fancy-regex | 0.20.2 | MIT |
| regex | 1.13.2 | MIT OR Apache-2.0 |
| regex-automata | 0.4.19 | MIT OR Apache-2.0 |
| regex-syntax | 0.8.12 | MIT OR Apache-2.0 |
| aho-corasick | 1.1.5 | Unlicense OR MIT |
| bit-set | 0.8.0 | Apache-2.0 OR MIT |
| bit-vec | 0.8.0 | Apache-2.0 OR MIT |
| block-buffer | 0.10.4 | MIT OR Apache-2.0 |
| cfg-if | 1.0.5 | MIT OR Apache-2.0 |
| cpufeatures | 0.2.17 | MIT OR Apache-2.0 |
| crypto-common | 0.1.7 | MIT OR Apache-2.0 |
| digest | 0.10.7 | MIT OR Apache-2.0 |
| generic-array | 0.14.7 | MIT |
| itoa | 1.0.19 | MIT OR Apache-2.0 |
| libc | 0.2.192 | MIT OR Apache-2.0 |
| memchr | 2.8.4 | Unlicense OR MIT |
| proc-macro2 | 1.0.107 | MIT OR Apache-2.0 |
| quote | 1.0.47 | MIT OR Apache-2.0 |
| serde | 1.0.230 | MIT OR Apache-2.0 |
| serde_core | 1.0.230 | MIT OR Apache-2.0 |
| serde_derive | 1.0.230 | MIT OR Apache-2.0 |
| serde_json | 1.0.157 | MIT OR Apache-2.0 |
| sha2 | 0.10.9 | MIT OR Apache-2.0 |
| syn | 3.0.10 | MIT OR Apache-2.0 |
| thiserror | 2.0.21 | MIT OR Apache-2.0 |
| thiserror-impl | 2.0.21 | MIT OR Apache-2.0 |
| typenum | 1.20.1 | MIT OR Apache-2.0 |
| unicode-ident | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 |
| zmij | 1.0.23 | MIT |

`poc/smokes/` crates (`uu_cat_smoke`, `grep_smoke`, `awkrs_smoke`) and Playwright are
evaluation/test-only and are not linked into the shipped engine. Their lockfile is
committed for reproducibility; their licenses are MIT/Apache-2.0/Unlicense permissive.

## 4. Vendored components and patches

| Component | Path | License | Change | Notes |
| --- | --- | --- | --- | --- |
| eawk 0.1.1 | `poc/engine/vendor/eawk/` | Apache-2.0 | Local fork: **636 added / 92 removed** Rust source lines across `ast,builtins,fields,interp,io,lib,parser,value` plus `Cargo.toml` | Adds host/VFS I/O hooks, WASM compatibility, AWK conformance fixes, CON builtins, deterministic clock/seed, cooperative cancellation. Diff: `docs/evidence/logs/eawk_vendor.diff`. Upstream not attempted. |
| xterm.js | `poc/harness/vendor/xterm/` | MIT | Unmodified | Browser terminal library; SHA-256 `1f991ac3b4b283ebf96e60ae23a00a52765dd3a2e46fa6fdda9f1aab032f7495`. |

## 5. Oracle-only tools (not shipped)

Pinned inside `anvesana-oracle:t01` (`poc/oracle/versions.lock.json`): `dash`, `bash`,
GNU coreutils, GNU grep, GNU sed, GNU findutils, `gawk`, `onetrue-awk`. GPL-family
licenses apply to those binaries. They are used only by the oracle container and corpus
generation/evidence tooling and are not present in the WASM artifact, harness, or
repository.

## 6. Maintenance signals and risks

| Component | Version | Signal / action |
| --- | --- | --- |
| eawk | 0.1.1 (patched) | Young 0.x crate; selected because it passes 294/294 and every gate. Local fork must be maintained or upstreamed; host I/O/cancel hooks are the main upstream discussion. Risk FL-11. |
| awk-rs | 0.2.0 | Young 0.x crate; 244/294 and fails REQ/INT/category gates; not selected for default execution. Keep behind adapter for comparison only. |
| brush-core | 0.3.5 | Active upstream project, but fails WASM build on TA/TB due `tokio::sync`/OS assumptions; rejected and not shipped. |
| regex / fancy-regex / serde / sha2 | Locked in `Cargo.lock` | Mature, widely used, maintained ecosystem crates; versions pinned. |
| xterm.js | Vendored | MIT; keep license file and update deliberately. |
| Toolchain | Rust 1.100.1; Node 20.19.2; Playwright 1.66.1 | Pinned in CI/package metadata; reproducible TA build verified. |

CI adds `cargo test`, reproducible build hash check, functional suites, and browser
checks (`.github/workflows/engine.yml`). No automated CVE scanner is configured in this
PoC; dependency pinning and license inventory are committed for the next phase.
