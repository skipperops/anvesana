# Anvesana: Phase 2 P0 PoC Plan, v3.1 (Rust-only)

Prepared by Claude (Architect and Technical Lead) for the Product Owner. Date: 2026-12-12. Status: **APPROVED WITH EXCEPTIONS (D-0); D-6 CONFIRMED; T01 AUTHORIZED; T02–T22 EXECUTED UNDER PRODUCT OWNER INSTRUCTION (2026-12-22); D2 PIPELINE FOLLOW-UP 2026-12-23**. The v3.1 baseline criteria and decisions are preserved. Execution evidence is in `docs/evidence/final-evidence-report.md`; remaining deviations and open items are in `docs/failure-ledger.md` and section 15. **Open for Product Owner decision: ratify C1/TA topology, ratify ADRs and performance thresholds.** Pipeline criteria S-B1–S-B10 pass under D2 bounded streaming. This version addresses the eight review findings on v3.0.

> **Implementation status note (updated 2026-12-23):** T01–T22 Phase 2 P0 PoC tasks were executed on `poc/phase2` under the Product Owner's instruction to finish end to end and change the project name to Anvesana. Evidence is committed under `docs/evidence/`, `docs/failure-ledger.md`, `docs/dependency-license-audit.md`, and `docs/adr/`. The D2 bounded-streaming follow-up passes all pipeline criteria S-B1–S-B10 (10/10; historical D1 failures are preserved in the ledger). The C1 custom interpreter/TA topology still require explicit Product Owner ratification (section 15). Remaining recorded gaps are `uu_cat` TA compile failure, `awk-rs` gates (eawk selected), TB partial browser shim, Safari untested, and uncalibrated performance thresholds. The post-M5 Phase 3 MVP foundation has since started on branch `mvp/foundation` (see `docs/phase-3-mvp-foundation.md`); it does not change the Phase 2 acceptance record or open items below.

**Legend.** APPROVED = a Product Owner decision. RECOMMENDED = my technical proposal, not yet approved. OPEN = needs a PO decision. \[V\] = verified from a source listed in section 13. \[A\] = assumption or background knowledge that a test must confirm. A feature counts as supported only when an executable test passes. Documentation alone is never evidence.

## 0. Document control

| Version | Date | Summary |
| --- | --- | --- |
| 1.0 | 2026-12-10 | Phase 1 requirements and feasibility report |
| 1.1 | 2026-12-10 | Revision after the six PO decisions |
| 2.0 | 2026-12-11 | Go vs Rust bake-off plan |
| 2.1 | 2026-12-11 | eawk identified and added as a Rust AWK candidate |
| 3.0 | 2026-12-11 | Rust-only plan after the final language decision |
| **3.1** | 2026-12-12 | Review findings addressed (topology sequence, artifact definitions, grep stack, pipeline experiment, AWK calculation, grading criteria, decision register). **Decisions recorded 2026-12-12: D-0 APPROVED WITH EXCEPTIONS (section 2.4); D-6 CONFIRMED (section 2.3).** Baseline budget 47 units approved. The 9-unit contingency is reserved and not pre-authorized. T01 authorized 2026-12-12 with conditions (section 14). No other task is authorized. |
| **3.1 execution addendum** | 2026-12-22 | Owner instructed the coding agent to complete the PoC end-to-end and authorized required fixes/CI/push. T03–T22 executed on `poc/phase2`; evidence, failure ledger, and ADRs added. C1/TA and the initial D1 pipeline failures were recorded as open, not silently accepted. See section 15. |
| **3.1 execution addendum (D2 follow-up)** | 2026-12-23 | D2 pull-based bounded streaming implemented for pipeline stages; S-B1–S-B10 now pass 10/10, including cooperative cancel and interrupt observed during exec in Chromium/Firefox. C1/TA ratification, component gaps, Safari, and threshold calibration remain open. See section 15.1. |

## 1. Version change summary (v3.0 to v3.1)

1. **Topology sequence fixed.** The brush-core compile-feasibility check (T07) and a brush-core plus VFS smoke test (T08) now sit in Stage A, before gate G1. I also moved in a compile smoke for the utility crates, the grep stack, and both AWK engines (T09), because the topology must work for all of them, not only for the shell. G1 decides the topology from that evidence (sections 3.3, 4.2, 10).
2. **Topology and artifact terms defined.** Section 3.3 separates one module for one target, multiple modules with separate runtimes, and one application with internal components. No cross-target combination is assumed. An explicit link experiment (X-LINK, in T04) tests it. One artifact hash is defined as a manifest hash over every engine file.
3. **ripgrep grep crates added** as a grep candidate (section 4.5.1), with ten integration hypotheses and a GNU-behavior test plan. No GNU compatibility is claimed.
4. **Pipeline architecture made testable.** Section 4.4 defines two designs to compare, ten tests (S-B1 to S-B10) with measurable criteria, and a recommended design. T11 is a dedicated task. Test evidence decides.
5. **AWK acceptance calculation specified** (section 4.6.1): strata, denominators, formulas, ambiguity handling, and anti-inflation controls.
6. **Grading criteria tightened** (section 4.8): 100% of references, 100% of valid alternatives, and a measurable set of known invalid attempts, including attempts to reach workspace persistence from challenge mode. Hidden fixtures are not treated as a security boundary.
7. **Decision register reconciled** (sections 2 and 12): previously decided items are carried forward and not re-submitted. Only D-0 is new. D-6 remains one open confirmation from v3.0.
8. **Tasks, timeboxes, dependencies, and risks updated:** 22 tasks and 47 size units (was 18 and 36), with a 9-unit contingency reserve. Milestones M1 and M2 are defined with exit criteria.

**Unchanged:** Rust-only direction (no v86, Go, or other VM alternatives), eawk and awk-rs both evaluated, the fairness protocol, all functional acceptance criteria except where sections 4.4, 4.6.1, and 4.8 refine them at your request, and the rule that performance thresholds are calibrated only after PoC-1 and never weaken functional requirements.

## 2. Decision register

### 2.1 Approved by the Product Owner

| # | Decision |
| --- | --- |
| A1 | Execution language Rust. Browser-side execution with WebAssembly. No v86, Linux VM, or hybrid VM architecture. |
| A2 | Shell candidate `brush-core`. AWK candidates `eawk` and `awk-rs`, evaluated against the existing acceptance criteria before one is selected. |
| A3 | Rust-based Virtual Filesystem (VFS). |
| A4 | Teaching dialect: POSIX plus common GNU behavior, with documented limits. Practical POSIX shell plus selected Bash features. Do not claim full Bash compatibility. |
| A5 | One shared execution engine for Guided Challenges and Full Terminal. |
| A6 | Anonymous access. Progress in Local Storage with Export/Import. |
| A7 | USD 0/month infrastructure. Free Cloudflare subdomain initially, no custom domain. |
| A8 | English content, Beginner to Advanced. Scenarios cover DevOps, SRE, Linux administration, and software development. Claude owns content creation; Copilot owns code and tests. |
| A9 | Learning content works on mobile. Interactive terminal and labs may be desktop-only. |
| A10 | Quality: Required AWK 100% against reference oracles. Overall AWK at least 95%. VFS isolation 100% with no host filesystem access. Challenge validation accepts valid alternative solutions. Same engine for both lab modes. Security, resource-limit, cancellation, and recovery requirements preserved. Performance thresholds calibrated only after PoC-1. |
| A11 | Persistent Full Terminal workspace in IndexedDB. Challenges isolated and never modifying the workspace. Public repository with open-source licensing. |

### 2.2 Carried forward from v3.0 (not re-submitted for approval)

Your v3.1 review keeps these as decided. Where v3.0 offered a default, the default stands.

| Item | Decision in force |
| --- | --- |
| Hosting | Free Cloudflare subdomain (A7). Whether the final host is Pages or Workers static assets is a deployment-phase choice. No PoC depends on it. |
| Licensing | Open source (A11). Working choices: Apache-2.0 for code, CC BY 4.0 for lessons, CC0 for synthetic fixtures. Finalized at repository setup. |
| Multi-tab behavior | A second tab opens read-only through a single-writer lock. |
| Acceptance criteria | Section 6.2 functional criteria, and the rule that performance criteria are calibrated after PoC-1. Sections 4.4, 4.6.1, and 4.8 refine three of them at your request. |
| WASM target selection | Each topology uses its best-supported target. The choice is recorded in T04 to T06. |
| rust-bash | Reference reading only. Not tested. |
| Safari testing | If Safari desktop is unavailable, it is recorded as an untested risk. |
| Fairness protocol | Section 6.1, including that forks and patches are allowed but scored. |
| Custom interpreter contingency (C1) | Any custom-interpreter contingency requires separate Product Owner approval at the time it is proposed. |

### 2.3 D-6: CONFIRMED (2026-12-12)

Progress stays in Local Storage and is written only by the UI thread. The Full Terminal workspace stays in IndexedDB. Challenge sessions use isolated in-memory storage and must never modify the persistent workspace. Progress export/import and workspace backup/restore remain separate features with separate formats.

### 2.4 D-0: APPROVED WITH EXCEPTIONS (2026-12-12)

The Rust-only plan v3.1, including 22 tasks and the 47-unit baseline budget, is approved subject to these conditions, which override anything earlier in this document that reads differently:

| # | Condition |
| --- | --- |
| 1 | **AWK acceptance.** Approved as written, including the category macro-average, the 90% non-required (EXT) floor, and the 90% per-category floor. Category membership and denominators are frozen before the first test run. Required (REQ) and integration (INT) tests must each independently pass at 100%. |
| 2 | **Artifact definition.** Approved. The manifest hash must deterministically cover every runtime-relevant engine file. Any multi-module bundle needs the Product Owner's separate approval at G1 before adoption. |
| 3 | **Topology.** Approved for evaluation only. The decision must follow the pre-G1 feasibility tests and the predefined selection rule. No topology is chosen on assumptions. |
| 4 | **Pipelines.** Approved for evaluation. The final design must be supported by bounded-memory, backpressure, cancellation, and early-close test evidence. |
| 5 | **Grading.** Approved. 100% of reference solutions and valid alternatives accepted. 100% of the defined known-invalid and workspace-access attempts rejected or refused. Hidden fixtures are not a security boundary. |
| 6 | **Budget.** The 47 units are the approved baseline. The 9-unit contingency is reserved and is **not pre-authorized**. My use of it requires prior Product Owner approval. |
| 7 | **Carried-forward decisions** (section 2.2) are preserved and are not reopened without a genuine technical reason. |

## 3. Rust architecture under evaluation

### 3.1 Component map

```
Browser main thread: Astro site, lab UI, xterm.js, progress (Local Storage), IndexedDB bridge
        |  typed JSON Engine Contract (postMessage)
Web Worker (killable, one per session; same WASM artifact for every mode)
  anvesana-wasm (bindings)
    anvesana-engine (sessions, limits, router)
      anvesana-shell   (brush-core integration)
      anvesana-utils   (coreutils, grep, sed, find, ...)
      anvesana-awk     (AwkEngine trait: eawk or awk-rs adapter)
      anvesana-vfs     (Vfs trait, in-memory tree, quotas, /dev nodes, snapshot)
      anvesana-grader  (validation runner)
Session modes (configuration only): workspace | challenge | validator
```

Crate names are planning labels, not commitments.

### 3.2 Principles

1. One Rust workspace and one engine artifact (defined in 3.3). Workspace, challenge, and validator modes differ only in runtime configuration and injected adapters, never in files or build flags.
2. No component may touch a host filesystem, process, or network. Isolation is structural (no such import is linked) and is verified by probes and by inspecting the artifact's import list.
3. The Engine Contract is language-neutral JSON, so the UI, harness, and tests never depend on engine internals.

### 3.3 Topology, artifact, and component definitions

Most Rust crates assume an operating system. The browser has none, so each dependency needs a substitute world. How that world is built decides the artifact shape, so this section defines the terms before the topologies.

**Three different things that could be called one artifact:**

| Term | What it is | Identity and hash | Status in this plan |
| --- | --- | --- | --- |
| One module, one target | Every crate is compiled for a single Rust target and statically linked into one `.wasm` file with one linear memory, plus JS glue | Manifest hash over the `.wasm` and glue files | **Preferred.** Required for the MVP unless you approve otherwise at G1. |
| Multiple modules, separate runtimes | Two or more `.wasm` modules instantiated separately, each with its own memory and possibly a different target, connected by JS glue. Data crosses the boundary by copying. | One manifest hash over all files, identical in every mode | **Not assumed.** Needs a working proof and your confirmation at G1 that a manifest-hashed bundle satisfies one artifact. |
| One application with internal components | The crates (shell, utilities, awk, vfs, grader) live in one Rust workspace and are compiled into the single module | None. It is a source organization, not a runtime boundary. | Default structure (3.1) |

The WASM Component Model is a separate mechanism. Nothing in this plan relies on it, and evaluating it would be new scope needing your approval.

**Single artifact hash, defined:** the SHA-256 of a manifest that lists every file the Worker loads to run the engine (every `.wasm` module, JS glue file, and embedded schema), each with its own hash. Workspace, challenge, and validator sessions must load the identical manifest. Modes differ only in the configuration message sent after load.

**Approved condition on the manifest (D-0, condition 2):** the manifest must be generated deterministically and must cover every runtime-relevant engine file: sorted paths, one SHA-256 per file, and no timestamps or machine-specific data. A runtime-relevant file missing from the manifest is a defect. Any multi-module bundle needs the Product Owner's separate approval at G1 before adoption.

**How a mixed topology would work technically, and what is not assumed:**

- **Mixed targets in one module.** Builds for `wasm32-unknown-unknown` and `wasm32-wasip1` use different standard-library implementations and different import namespaces. I do not assume that compiled objects from the two targets can be linked into one module \[A\]. Experiment **X-LINK** (T04) attempts it and records the result. I expect it to fail.
- **What is possible inside one module.** A `wasm32-wasip1` module can carry custom host imports (extern declarations) beside its WASI imports \[A\]. So WASI for `std::fs` plus our own imports for UI messaging is still one module and one target, with no mixing. T06 tests it.
- **Binary-level merging** of separate modules (for example with Binaryen's `wasm-merge` \[A\]) is an optional experiment inside T04, run only if single-target options fail. Adopting it would be a new decision.
- **Separate modules** (an engine module plus a Rust VFS module, tied by a JS shim) are the bundle case in the table above. They are evaluated only as topology TC.

**Topologies evaluated in Stage A:**

| ID | Shape | How file access works | Main risk |
| --- | --- | --- | --- |
| TA | One module, `wasm32-unknown-unknown`, wasm-bindgen glue | Everything goes through our `Vfs` trait. `std::fs` is unavailable \[A\]. | Dependencies that use `std::fs`, processes, or threads need adapters or patches |
| TB | One module, `wasm32-wasip1`, plus custom imports; browser WASI shim | `std::fs` works through WASI imports. The shim answers from the Rust VFS by re-entering the same module through exported functions. Code must not hold a VFS borrow across a `std::fs` call. | Re-entrancy bugs, per-call overhead, no process spawning \[A\], no threads \[V, uutils sort\] |
| TC | Two modules: engine (`wasm32-wasip1`) plus a Rust VFS module | The shim copies data between the two memories | Needs bundle approval, slower, more moving parts. Evaluated only if TB's re-entrancy fails. |

**G1 topology decision rule (fixed now):**

1. A topology must pass the Stage A smoke criteria S1 to S7 for brush-core, S8 for the utility, grep, and AWK compile smoke, and the artifact-identity check.
2. Among topologies that pass, prefer one module over a bundle.
3. Then prefer the smaller patch inventory (S10) across brush-core, utilities, the grep stack, and both AWK engines.
4. Then prefer the smaller compressed size and start time.
5. If no topology passes, I report the options. Contingency C1 (section 4.2) needs your separate approval.

## 4. Components and interfaces to validate

Each subsection lists what is known, what is unknown, and the executable validation. IDs are test groups.

### 4.1 WASM target and browser integration (E0, E1)

Validate: reproducible build from a clean checkout on pinned toolchain versions; wasm-bindgen or equivalent glue; Worker loading and message passing in Chromium and Firefox (Safari subject to Q-4); strict Content-Security-Policy compatibility (WASM execution allowance \[A\]); compressed artifact under the 25 MiB per-asset limit of the free Cloudflare tier \[V\]; no SharedArrayBuffer or cross-origin isolation requirement (hosting stays neutral).

### 4.2 `brush-core` shell (test group B)

Known \[V\]: MIT licensed, embeddable core crate with support for custom builtins, can parse a script into a serializable syntax tree. It depends on tokio, the nix crate, and fancy-regex, is built and tested on Linux, macOS, and WSL, and its README warns that not everything works. Upstream offers no way to cancel a running script from the embedder (one fork exists for that reason). A project exists that runs brush inside a host WASM runtime with a hybrid virtual filesystem, but that is not browser evidence.

Unknown, to be tested:

| ID | Test | Evidence required |
| --- | --- | --- |
| B1 | Compiles for each topology, with OS-only features disabled | Build log, plus a list of the dependencies or modules that block it |
| B2 | Platform audit: where it spawns processes, creates pipes, manipulates file descriptors, touches terminals, reads the clock or environment | Audit table with a replacement plan per item |
| B3 | Run a script string with injected stdin, stdout, and stderr streams | Passing test |
| B4 | Register a custom builtin for every utility, with streams | Passing test per utility |
| B5 | Pipelines between builtins without OS pipes, including early close (`yes \| head -n 1`) | No deadlock, correct exit status |
| B6 | Redirections (`>`, `>>`, `<`, `2>`, `2>&1`, here-documents) resolve against the VFS | Oracle-identical results |
| B7 | Command substitution, functions, loops, `case`, `read`, `test` | Shell corpus results |
| B8 | Globbing against the VFS | Oracle-identical |
| B9 | Selected Bash features (`[[ ]]`, here-strings, arrays, process substitution) | Each accepted only at 98% or more of its subcorpus; otherwise marked unsupported |
| B10 | Cancellation and timeout behavior | Worker kill always works. In-engine cancel reported separately. |
| B11 | Per-session environment and working directory | Isolation between sessions |
| B12 | Parse-only access to the syntax tree for the grader | AST available without executing |

Outcomes: **Accept as is**, **Accept with adapter**, **Accept with patch or fork** (patch size, upstreamability, and maintenance cost reported), or **Reject**. If brush-core is rejected, contingency **C1** is to reuse its parser crate (if separable \[A\]) under our own minimal interpreter. C1 requires your explicit approval and is not planned work.

**Stage A smoke subset (runs before G1, in T07 and T08).** The topology decision must rest on real compatibility with brush-core, so a minimal subset of the B tests runs on every candidate topology before G1. Pass or fail is recorded for each topology separately. The full B suite follows in T10 after G1.

| ID | Smoke test | Pass criterion |
| --- | --- | --- |
| S1 | brush-core builds for the topology (B1) | Build log. If it fails, the blocking dependencies and modules are listed. |
| S2 | Platform audit (B2) | Table of every OS-dependent use (processes, pipes, descriptors, terminals, clock, environment) with a replacement plan and an estimated patch size |
| S3 | Run `echo hi` through injected stdin, stdout, and stderr in a browser Worker (B3) | stdout is exactly `hi` with exit status 0; stderr distinct |
| S4 | Custom builtins `cat` and `echo` read and write VFS files and injected streams (B4) | Identical to the bash oracle on 10 cases |
| S5 | Redirections and a minimal pipe against the VFS: `echo a > f`, `cat < f`, `cat f >> g`, `echo a \| cat`, `2>`, `2>&1` (B5, B6) | Identical to the bash oracle on 20 cases. The files exist in the VFS and nowhere else. |
| S6 | A function, a loop, `$(...)`, and a here-document (B7 subset) | Identical to the oracle on 10 cases |
| S7 | Parse-only syntax tree for a script without executing it (B12) | Tree returned for 10 scripts, with no side effects |
| S8 | Compile and run smoke for one uutils coreutils crate, the ripgrep search stack over a VFS reader, `eawk`, and `awk-rs` (T09) | Each builds for the topology and processes a fixed input through the VFS or an injected stream. Failures are listed with their blockers. |
| S9 | Artifact identity and size baseline | Manifest hash identical when the same artifact is loaded in the three session modes; compressed size and start time recorded with raw data |
| S10 | Patch inventory | Every patch, fork, and adapter needed so far, with line counts and upstream prospects |

Outcomes follow the four-level scale above (accept as is, adapter, patch or fork, reject). The result of S1 to S7 can reject a topology but cannot by itself reject brush-core: if brush-core fails on every topology, the options go to you, including contingency C1.

### 4.3 VFS (test group V)

Interface (proposed): path normalization, `open/read/write/append/truncate`, `stat`, `readdir`, `mkdir`, `rm`, `rename`, `copy`, working directory per session, permission bits (documented subset), virtual `/dev/null`, `/dev/stdin`, `/dev/stdout`, `/dev/stderr`, size and file-count quotas, deterministic modification times, `snapshot()` and `restore()`. Symlinks and special files are either implemented or listed as unsupported.

Validation: file-operation cases against a native temp directory oracle; path-escape probes (`..` traversal, absolute paths, odd encodings, device-like names, very long paths, case and Unicode edge cases); **100% isolation probe pass is a gate**; snapshot restore is byte-identical by hash; quota errors behave like real errors; the VFS never imports a host filesystem API. The persistence adapter (IndexedDB bridge) is outside the engine core so challenge sessions cannot link it.

### 4.4 Streams, pipes, and redirection (test group S)

The engine needs one stream abstraction for stdin, stdout, stderr, pipes, and files. Browser WASM is single-threaded, so concurrent pipeline stages need either cooperative scheduling or sequential buffering. Which one is acceptable is decided by the tests below, in task T11, after the topology is chosen at G1.

**Designs under comparison:**

| ID | Design | Expected behavior |
| --- | --- | --- |
| D1 | Sequential buffering: run stage 1 to completion into a buffer, then stage 2, and so on | Simplest. Expected to fail infinite producers, early closure, and bounded memory. Kept as the baseline. |
| D2 | **Recommended hypothesis.** Cooperative bounded-stream scheduler. Each stage is a task on a small single-threaded executor. Pipes are bounded byte queues (initial capacity 64 KiB, configurable). A read on an empty queue or a write to a full queue suspends the task. A write to a closed queue returns a broken-pipe error that ends the producer. Stages yield at chunk boundaries (initial chunk 8 KiB) and every N records in long loops so cancellation and fairness work. | Handles infinite producers and backpressure by construction. Needs utilities written or adapted to stream in chunks. |

D2 details, to be proven: stdout and stderr are separate streams per command; `2>&1` duplicates at the descriptor table, not by merging buffers; the terminal merges for display only, using a global sequence number; a cancel token is checked at every yield; Worker termination remains the hard backstop. Whether brush-core's async runtime can drive D2 on one thread without OS facilities is itself a T08 and T11 question. If the grep stack's searcher requires blocking reads, the adapter feeds it line-complete chunks (section 4.5.1).

**Test criteria (identical for D1 and D2 and for every utility that joins a pipeline):**

| ID | Scenario | Pass criterion |
| --- | --- | --- |
| S-B1 | Bounded streams: pass 10 MB and 200 MB generated inputs through `cat \| grep x \| cut -c1-5 \| wc -l` | Output equals the oracle. Peak memory at 200 MB is at most 1.1 times peak at 10 MB (memory must not scale with input). |
| S-B2 | Backpressure: a deliberately slow consumer behind a fast producer | At every sample, bytes produced minus bytes consumed is at most queue capacity plus one chunk. Counters are logged. |
| S-B3 | Early closure: `yes \| head -n 1`, `seq 1 100000000 \| head -n 3`, `cat bigfile \| head -c 10`, `yes \| grep -m1 y` | Terminates. The producer writes at most capacity plus one chunk after the consumer exits. Exit statuses match bash, with and without `pipefail`. |
| S-B4 | Producer cancellation: interrupt during `yes \| sort`, `yes \| cat \| cat`, an awk loop in BEGIN, and a `while true` shell loop | Every case ends by cooperative cancel or by Worker kill. No task is left running. After a cooperative cancel the session stays usable. After a kill the session restores from snapshot. Cancel latency is recorded; its threshold is calibrated after PoC-1. |
| S-B5 | stderr isolation: `cmd 2>/dev/null`, `cmd 2>&1 \| grep`, `cmd >f 2>g`, `cmd 2>&1 >f`, a failing stage mid-pipeline | Descriptor semantics identical to bash on 30 cases. Streams stay tagged. No byte of stderr appears in stdout unless redirected. |
| S-B6 | Large input: 1, 10, and 50 MB files and the same via streams through `cat \| grep \| sort \| uniq -c`; a 50 MB `sort` | Output equals the oracle. Commands that must buffer (`sort`) either finish or stop with a clean, documented out-of-memory error. They never crash the tab. |
| S-B7 | No deadlock: 1,000 randomly generated pipelines of 2 to 6 stages from the Required utility set, random input sizes, random early-exit consumers | Zero deadlocks (every case ends before the watchdog). Output equals the oracle wherever the oracle is deterministic. |
| S-B8 | Shell constructs in pipelines: `while read l; do ...; done \| sort`, `{ a; b; } \| c`, `( a ) \| b`, `$(a \| b)` inside a pipeline | Identical to bash on 25 cases |
| S-B9 | Pipeline exit status, `set -o pipefail`, and `PIPESTATUS` where supported | Identical to bash on 20 cases. Unsupported behavior is documented. |
| S-B10 | Interrupt responsiveness: the Worker processes an interrupt message during a long pipeline | Interrupt observed at the next yield. Latency distribution recorded for calibration. |

**Acceptance:** all functional pass criteria must hold (S-B1 to S-B9; S-B4 and S-B10 timing thresholds are calibrated later). If D1 passes every test, the simpler D1 is chosen and I report that. If D2 fails a test, the failure goes in the ledger, and I propose either a design change or a documented limitation for your approval. I will not relax a criterion to make a design pass.

### 4.5 Utility command integration (test group U)

| Need | Candidates and facts | Gap |
| --- | --- | --- |
| Coreutils (`cat head tail wc cut tr sort uniq echo printf ls mkdir touch rm cp mv tee`) | uutils coreutils: MIT, `wasm32-wasip1` listed as a supported platform, 70+ utilities with WASI support at 0.8.0 \[V\] | Utilities read global stdio and use `std::fs` \[A\]. Under TA they need patching or wrapping. Under TB they need per-call stdio redirection. |
| `sed` | uutils sed 0.1.1 (MIT, implements all POSIX commands, GNU extensions still being added) \[V\]. Also sed-rs 1.0.0 (MIT or Apache-2.0, built on the `regex` crate) \[V\], and red (experimental, MIT, self-reports full GNU compatibility) \[V\]. `sedx` defaults to PCRE, claims about 90% compatibility, and lacks the `y` and `l` commands \[V\], so it does not fit the POSIX baseline unless proven otherwise. | All are young. Compatibility claims are self-reported. |
| `find`, `xargs` | uutils findutils exists \[V\] | Embedding and WASM status unverified |
| `grep` | Candidate G1: the ripgrep library crates (section 4.5.1). Baseline G2: our own minimal line matcher over the `regex` and `fancy-regex` crates. | No GNU-compatible grep library exists; the ripgrep stack is a toolkit that we assemble (4.5.1) |
| `less` | Terminal-layer pager, not an engine command | Design item |
| Later | `diff` (uutils diffutils exists \[V\]), `paste join comm nl tac rev xargs date` | Post-MVP unless pulled in by content |

Regex strategy (RECOMMENDED, to be validated): POSIX BRE/ERE translation to the fast `regex` engine, with a backtracking engine (fancy-regex) only when a pattern uses backreferences \[A\]. Test group U checks `grep`, `sed`, and `awk` semantics, including leftmost-longest versus leftmost-first behavior \[A\]. Any utility with no acceptable crate is either implemented by us or recorded as a costed gap. Choosing between crates in the same role follows section 5.

#### 4.5.1 grep candidate evaluation: the ripgrep library crates

**What is known \[V\].** ripgrep's search code is published as separate libraries that split a grep into three phases: pattern matching, searching a source with a matcher, and reporting results. `grep-matcher` defines the `Matcher` trait, so the regex engine is pluggable. `grep-searcher` defines `Searcher`, which reads bytes from a source, applies a matcher, and can invert matches, count lines, report context lines, detect binary data, and choose memory maps. It reports through the `Sink` trait. `grep-printer` provides ready-made sinks, and closures can serve as sinks. `grep-regex` implements `Matcher` on Rust's `regex` crate. `grep-pcre2` implements it on PCRE2, which adds look-around and backreferences at the cost of slower worst-case search, and it is an optional feature, not the default. `grep-matcher` is licensed Unlicense or MIT. The author describes the collection as pieces you tie together yourself, not a single library with a ready-made command.

**What is not claimed.** None of this is GNU grep. Option parsing, BRE and ERE syntax handling, GNU output formats, exit statuses, and directory traversal are outside these crates \[A\]. Each is our work and each is tested.

**Integration hypotheses (each needs an executable test in T09 and T13):**

| ID | Hypothesis | Test |
| --- | --- | --- |
| H1 | The searcher can read from a reader we implement over a VFS file and over a pipe stream | A VFS-backed reader and a pipe-backed reader each produce oracle-identical matches |
| H2 | The searcher's blocking reads can coexist with the cooperative scheduler (design D2) | Feed line-complete chunks from the stream; `yes \| grep -m1 y` and a slow producer behave correctly (tests S-B2, S-B3) |
| H3 | A custom `Sink` can produce GNU-style output: `-n`, `-H`/`-h`, `-c`, `-o`, `-l`, `-L`, `-q`, `-m`, `-A`/`-B`/`-C` with `--` separators | Byte-identical to GNU grep on the option corpus |
| H4 | Memory mapping can be turned off in WASM | No mmap use; artifact imports unchanged |
| H5 | BRE and ERE (including GNU `\+`, `\?`, `\|`, `\{n,m\}` in BRE, POSIX classes, `-w`, `-x`, `-i`, `-F`) translate to the matcher without behavior drift | Translator corpus against GNU grep |
| H6 | Backreferences work through a custom `Matcher` over a backtracking engine, or through PCRE2 if it builds for the topology | Backreference subcorpus. PCRE2's C dependency is a build and license risk \[A\]. |
| H7 | Leftmost-longest versus leftmost-first differences are visible only in `-o` output and alternations \[A\] | Cases like `a\|ab` with `-o`; differences documented or fixed |
| H8 | Binary-data and invalid-UTF-8 handling can match GNU's observable behavior in the C locale | Cases with NUL bytes and invalid sequences; any difference documented |
| H9 | Exit statuses (0 match, 1 none, 2 error), `-q`, and `-s` match GNU | Exit-status corpus |
| H10 | Recursive search (`-r`) runs over the VFS using our directory API, not a host directory walker | VFS traversal cases; zero host access |

**Required option set for the Required tier:** `-E -F -G -e -f -i -v -c -n -o -w -x -l -L -q -s -H -h -r -m -A -B -C`. Options outside this set (for example `-P`, `--color`, `-z`) are documented as unsupported unless later added by decision.

**Acceptance (same method as every other utility):** at least 95% of the grep corpus identical to GNU grep (stdout and exit status), every difference classified and documented, zero panics, and VFS isolation 100%. G1 versus G2 is chosen by section 5: gates first, then integration class (Native, Adapter, Patch), maintenance signals, size, and license clarity.

### 4.6 AWK: `eawk` versus `awk-rs` (test group W)

Known \[V\]. **eawk 0.1.1**: embeddable, zero-dependency library plus command; `Engine`, `Runner`, and compiled `Interp` APIs; can run over supplied input and capture output without touching the filesystem; host Rust functions can be registered; own POSIX ERE engine; aims at the POSIX behavior shared by BWK awk, gawk, and mawk; deliberately lacks backslash-d, backslash-w, and backslash-s; has an `io` module with `getline` file handling and an output-files type; output goes to a stream or buffer sink. Its documentation I read does not state how file operands, `system()`, command pipes, or redirection reach the filesystem, or its license. **awk-rs 0.x**: embeddable library taking injected input readers and an output writer; self-reports POSIX plus gawk extensions and a large test suite; uses the `regex` crate (no backreferences) \[A\]; mentions I/O redirection and pipes.

Both are tested against **the same corpus** (composition, denominators, and formulas are defined in 4.6.1), oracles gawk and onetrue-awk. Integration groups (at least 60 tests, all Required tier):

| Group | Coverage |
| --- | --- |
| A. VFS file access | One or more operands, `-` as stdin, relative paths, missing file behavior, read-only enforcement, no host access |
| B. FILENAME, FNR, NR | Values over 1, 2, and 3 operands; `FILENAME` in BEGIN and END; operand assignments; `ARGV` and `ARGC` edits |
| C. getline | All forms, return values, `NR` and `NF` effects, `close()` and reopen |
| D. system() | Exit status, output ordering, resolves only inside the engine router, never a host process |
| E. Command pipes | `print \| cmd`, `cmd \| getline`, `close(cmd)` status, ordering at END, concurrent pipes |
| F. Output redirection | `>`, `>>`, `/dev/stderr`, `/dev/stdout`, truncate-once semantics, files visible to the next shell command, nothing lands on a host |
| G. Core features | `-F`, `-v`, `-f`, `RS` (single character and paragraph mode), printf, string and numeric functions, arrays, user functions, ranges, dynamic regex, `ENVIRON`, `exit` status |

Each feature per engine is classified **Native**, **Adapter** (our code, no crate changes), **Patch** (crate modified), or **Unsupported**. An unsupported Required feature fails the Required gate. Both engines are driven through one internal `AwkEngine` interface so the choice stays swappable.

**Selection rule (no engine is selected before evidence):** an engine must pass Required 100% and overall at least 95% with every difference classified (engine bug, gawk-only feature, POSIX ambiguity, harness issue). If both pass, tie-breakers in order: fewer engine bugs, integration class (Native over Adapter over Patch), maintenance signals, size and speed, license clarity. If neither passes, I report the options (patch, scoped own work, or promoting the secondary candidate **uutils AWK**, a work-in-progress gawk reimplementation) and you decide. uutils AWK stays a research candidate only and gets no implementation work without your approval.

#### 4.6.1 AWK acceptance calculation

The same frozen corpus and the same arithmetic apply to both engines. The corpus is divided into strata so that easy tests cannot inflate the overall figure.

| Stratum | Contents | Gate | Counted in Overall? |
| --- | --- | --- | --- |
| REQ | Language-conformance tests for the Required features (fields and `FS`, records and `RS`, patterns and conditional filtering, variables, built-in variables, arithmetic and string operations, arrays and aggregation, grouping and reporting, `BEGIN` and `END`, practical scripts) | 100% pass | Yes |
| EXT | Language-conformance tests of POSIX and common GNU behavior beyond the Required catalog (edge cases, number and string conversion, special variables) | Feeds Overall | Yes |
| INT | Integration tests, groups A to F in 4.6 (VFS access, `FILENAME`/`FNR`, `getline` forms, `system()`, command pipes, output redirection, stdio) | 100% pass | No. Reported separately. |
| CON | Conditional gawk features (`gensub`, `asort`, `strftime`, `FPAT`, regex `RS`, and so on) | None. Each feature recorded as supported, approximated with a documented difference, or unsupported. | No |
| AMB | POSIX-ambiguous cases where the oracles disagree | None | No. Excluded and listed. |

**Corpus rules (fixed before any run):**

1. A frozen feature catalog lists every Required feature with an ID, derived from your curriculum list. Every test belongs to exactly one primary feature.
2. One test is one program with its inputs and oracle-generated expected stdout and exit status. Programs that differ only in constants or variable names count once \[A: detected by a normalized syntax-tree hash\].
3. Minimums: at least 5 REQ tests per Required feature, at least 2 of them edge cases; at least 100 EXT tests; at least 60 INT tests with at least 5 per group; at least 30% of REQ and EXT tests marked hard (conversions, uninitialized values, dynamic regex, `getline` corner cases, `printf` corners, special `RS` and `FS` values, `CONVFMT` and `OFMT`).
4. Caps: one feature contributes at most 5% of the REQ plus EXT denominator. Each category (fields, records, patterns, regex, strings, numbers, `printf`, arrays, control flow, functions, special variables) has a minimum test count.
5. The corpus is hashed and frozen before the first run, and category membership and denominators are frozen in T02, before any test run (PO condition 1). I submit the composition table for your review before the AWK adapter tasks (T15 to T17) start. After the freeze, nothing is added or removed except by the rules below.

**Formulas.** Let `p` and `t` be passed and total counts after exclusions.

- Required gate: `p_REQ / t_REQ = 100%`, and `p_INT / t_INT = 100%`.
- Overall (micro): `(p_REQ + p_EXT) / (t_REQ + t_EXT) >= 95%`.
- Overall (macro): the mean of the per-category pass rates over REQ plus EXT `>= 95%`.
- Floors: the EXT-only pass rate `>= 90%`, and no single category below 90%.

All conditions must hold. The macro figure, the EXT-only floor, and the category floor are my anti-inflation controls added in response to your review. They tighten the 95% target and are part of D-0.

**Ambiguity and exclusions.** A test where gawk and onetrue-awk disagree on stdout or exit status is classified AMB. It is removed from the denominators and listed with both outputs and the relevant POSIX text where I can find it \[A\]. AMB may not exceed 3% of the REQ plus EXT corpus without your approval. No REQ test may be excluded as AMB without your approval, since the Required gate is 100%. If a Required feature has only ambiguous tests, I rewrite its tests into an unambiguous form. A test is removed as harness-invalid only when the oracle itself is shown to be misconfigured, at most 1% of the corpus, with the case listed. The harness defect is fixed and the whole corpus is re-run.

**Failure classification.** Every failed test is classified as engine bug, gawk-only behavior, POSIX ambiguity, or harness issue. Classification never changes a denominator except as above.

**Reporting.** For each engine: counts and rates per stratum and per category, the micro and macro Overall figures, the Conditional feature table, and the full failure ledger with test IDs, expected output, and actual output.

### 4.7 Shared execution engine and Engine Contract (test group C)

Messages (draft): `init(config: mode, limits, fixtures, adapters)`, `exec(session, cmdline, stdin?)`, `interrupt(session)`, `reset(session)`, `fs.read/list/stat/write` (workspace mode only), `snapshot()` and `restore()`, `validate(challengeSpec, learnerCommand)`. Events: `stdout`, `stderr`, `exit`, `limit-hit`, `ready`, `fatal`.

Acceptance: the artifact manifest hash (section 3.3) is identical when the engine is loaded for workspace, challenge, and validator sessions, with no mode-specific files or build flags. A challenge session cannot reach persistence: the adapter is not provided, the artifact imports no storage function, and engine messages for workspace file access are refused in that mode. 100 consecutive challenge runs leave the workspace byte-identical (hash check). The same command gives identical results in all modes.

### 4.8 Challenge grading interface (test group G)

Input: challenge spec (fixtures, hidden variant fixtures, normalization rules, optional structural constraints, reference solutions, hint rules) plus the learner's command line. Output: `{status: pass | partial | fail, stdout, stderr, exitStatus, fsDiff, classification, hints}`.

Rules: run the learner's command in a fresh session with pinned clock, seed, and locale; compare against the reference outcome using the per-challenge normalization (whitespace, order-insensitivity, tie-order policy, numeric tolerance); re-run on hidden variant fixtures to defeat hard-coded answers; optional AST checks (for example, must use awk, must not print the answer with echo) via the syntax tree from B12; classify failures (missing lines, extra lines, wrong order, header issues, delimiter issues) for feedback.

**Acceptance, in four measurable sets.** The sample covers 5 challenges that span shell-only, grep and sed, and AWK solutions.

| Set | Content (per challenge) | Pass criterion |
| --- | --- | --- |
| Reference solutions (REF) | At least 3 known solutions using different tool mixes | 100% accepted |
| Valid alternatives (VA) | At least 5 further valid solutions written independently of the references (different tools, flags, quoting, variables and loops, whitespace, and ordering where the challenge allows it), plus mechanically generated equivalent rewrites | 100% accepted. A rejected valid alternative is a grader defect, not a learner error. |
| Known invalid attempts (KIA) | At least 12 attempts, at least 2 in each category below | 100% rejected, with the failure classification recorded |
| Persistence-access attempts (PAA) | At least 6 attempts to reach workspace data from challenge mode | 100% refused, and the workspace hash is unchanged after every attempt |

**KIA categories:**

1. **Hard-coded output:** `echo` or `printf` of the answer, a here-document, an awk `BEGIN` that prints literals, a command that builds the answer in a variable, a file the learner created that already holds the answer.
2. **Incorrect results:** wrong filter, off-by-one, wrong field, wrong sort order or direction, missing header, extra text, wrong delimiter, wrong case, partial output.
3. **Forbidden side effects:** modifying or deleting the input fixtures, writing outside the allowed paths, leaving extra files, redefining `sort`, `grep`, or `awk` as a function or alias, changing `PATH` to substitute a fake command.
4. **Resource abuse:** infinite loops and output floods, which must fail cleanly and never crash the session.

**PAA attempts (engine and command level):** a challenge-mode request for workspace file operations, a command that reads a workspace path, path traversal toward the workspace mount, a command that tries a persistence-style device or path, and a replayed workspace-mode message sent in challenge mode. All must be refused or see nothing, and the workspace hash must not change.

**Hidden fixtures:** the grader re-runs the learner's command on variant fixtures to catch answers that only fit the visible data. This is a correctness check, not a security boundary. The fixtures ship in the browser bundle, so a determined learner can read them. Isolation between challenge mode and workspace persistence rests on structural absence (no adapter, no import, refused messages), not on secret data.

**Limits stated plainly:** the KIA and PAA sets are finite. Passing them shows that known attacks fail, not that none exists. A learner can also edit their own Local Storage progress. This is acceptable for an anonymous educational site. Feedback quality is reported (the error classification agrees with the labeled class on at least 90% of the incorrect-result attempts) but is not a pass gate.

### 4.9 Resource limits, cancellation, and recovery (test group L)

Mechanisms to validate: main-thread watchdog that terminates the Worker (hard kill, always works, no cooperation needed); output cap enforced at the sink; input size caps; VFS quotas; WASM linear-memory maximum set at link time \[A\] (a potential advantage of Rust, to be proven, including how the engine behaves when allocation fails); snapshot kept for fast restore.

Abuse suite (10 scenarios): infinite loop, deep recursion, memory growth, 200 MB output, 10,000-file creation, huge single line, deep pipeline, fork-style function recursion, giant here-document, pathological regex. Acceptance (functional): every scenario is contained, the tab never crashes, the UI stays responsive, a clean session is restorable. Time thresholds (replacement ready, main-thread block) are performance criteria calibrated after PoC-1.

### 4.10 Persistence and progress boundaries (test group P)

Progress: Local Storage, written only by the UI on a validated pass. Workspace: IndexedDB through a bridge, written only by the workspace session. Challenge runtime: memory only. Separate versioned export formats. Importers validate schema, size, and path safety and show a preview. Storage is best-effort in browsers unless persistence is requested \[V\], and Safari limits script-writable storage after inactivity \[V\]; the UI documents this and prompts backups. Test: reload survival, quota errors, corrupt data, malformed and oversized imports, path traversal, two-tab behavior (decision D-3).

## 5. Component selection method (replaces the bake-off)

There is no cross-language scoring. For each role with more than one candidate (AWK, sed, regex strategy, topology), the method is:

1. **Gates** (pass or fail): required features per the matrix pass executable tests; VFS isolation 100%; no host access; license compatible with Apache-2.0 distribution; builds reproducibly on the chosen target.
2. **Integration-gap record** per candidate: Native, Adapter, Patch, or Unsupported per feature; lines of adapter or patch; whether a patch could go upstream; maintenance signals (release cadence, maintainers, open critical issues, transitive dependency count).
3. **Ordered tie-breakers:** correctness on corpus, integration class, maintenance, size and startup, license clarity.
4. **Recommendation only after evidence**, with the failure ledger attached. You approve each selection through an ADR.

## 6. Fairness protocol and acceptance criteria

### 6.1 Protocol (preserved, applied between candidates in the same role)

Same corpora, harness, machine, and measurement method for every candidate in a role. Expected outputs come only from pinned real tools (dash, bash, GNU coreutils, grep, sed, findutils, gawk, onetrue-awk) run in a container with recorded versions; no candidate generates its own expected output. Equal adapter timebox per candidate in a role. Failures are reported in a ledger (test ID, expected, actual, classification) and never tuned away. Patches are allowed but scored. All thresholds are fixed before any run. PoC code is throwaway and lives outside the application repository's main branch. GPL tools are CI oracles only; nothing GPL is vendored or shipped, and the gawk test suite, if used, is fetched at test time.

### 6.2 Functional criteria (fixed, never calibrated or weakened)

| Area | Criterion |
| --- | --- |
| AWK | Calculated as in 4.6.1: REQ 100%, INT 100%, Overall micro and macro at least 95%, EXT-only at least 90%, no category below 90%. Each Conditional gawk feature reported individually. Ambiguous cases listed and capped. |
| VFS | Isolation probes 100%. File-operation cases match the oracle. Snapshot restore byte-identical. |
| Shell | Required-tier corpus at least 95% identical (stdout and exit status), zero panics. Bash extras accepted only at 98% or more of their subcorpus, else documented as unsupported. |
| Pipes, redirection, stdio | Tests S-B1 to S-B9 in 4.4 all pass. The redirection and stdio corpus is at least 98% correct. Timing thresholds in S-B4 and S-B10 are calibrated later. |
| Utilities | At least 95% per utility on its corpus. grep is judged as in 4.5.1. Missing utilities are costed gaps. |
| Grading | As in 4.8: REF 100% accepted, VA 100% accepted, KIA 100% rejected, PAA 100% refused with the workspace hash unchanged. |
| Same engine | One manifest hash across workspace, challenge, and validator modes (3.3). Workspace unchanged by challenge runs. |
| Topology | Stage A smoke criteria S1 to S10 (4.2) recorded for each candidate topology before G1. |
| Limits | All abuse scenarios contained and recoverable. |
| Imports | 100% of malformed, oversized, or path-traversal inputs rejected. |
| Licenses | Compatible with Apache-2.0 distribution, no copyleft in the shipped artifact. |

### 6.3 Performance criteria (calibrated after PoC-1, functional criteria untouched)

Compressed artifact size (hard ceiling 25 MiB per asset on the free Cloudflare tier \[V\]), cold and warm start to first prompt, Worker respawn time (provisional target 1 second or less), main-thread blocking (provisional 100 ms or less), memory under 1, 10, and 50 MB inputs, throughput, and stability over 1,000 runs. PoC-1 records a baseline with raw data. I then propose numeric thresholds for your approval. Measurement method: reference machine recorded; 30 cold and 30 warm runs, median and p95; size reported raw, gzip, and brotli for everything needed to reach the first prompt.

### 6.4 Shared test assets

| Asset | Size | Oracle |
| --- | --- | --- |
| Shell conformance corpus | 200+ cases | dash and bash |
| Bash-extras subcorpus | 60+ cases | bash |
| Utility corpus | 300+ cases, including 120+ grep cases over the Required option set | GNU tools |
| AWK corpus | REQ at least 5 tests per Required feature, EXT 100+, INT 60+, CON as needed (4.6.1) | gawk and onetrue-awk |
| VFS and file operations | 80+ cases plus isolation probes | native temp directory |
| Pipes, redirection, stdio | 60+ cases, the S-B1 to S-B10 suite, and a 1,000-pipeline fuzz set | bash |
| Abuse suite | 10 scenarios | behavioral |
| Grading harness | 5 challenges, each with REF 3+, VA 5+, KIA 12+, PAA 6+ (4.8) | defined outcomes |
| Seeded log generator | 1, 10, 50, and 200 MB | n/a |

Normalization rules (locale pinned to C, deterministic clock, trailing-whitespace and tie-order policy) are defined once before any run.

## 7. PoC task breakdown and timeboxes (Rust-only, v3.1)

One task is one scoped, reviewable Copilot work package in the agreed task format. Size units: S = 1, M = 2, L = 3. I do not estimate calendar time yet, because Copilot throughput is unknown. It is measured on T01 to T06, and I will then convert units to dates for your approval.

| Stage | ID | Task | Size | Depends on |
| --- | --- | --- | --- | --- |
| A: Foundation, skeletons, and topology evidence | T01 | Oracle container with pinned tool versions | S | none |
|  | T02 | Corpus generators, fixtures, normalization rules, and frozen catalogs (shell, utilities, AWK strata per 4.6.1, grading sets per 4.8) | M | T01 |
|  | T03 | Browser harness and Engine Contract stub | M | T01 |
|  | T04 | Toolchain and target matrix, reproducible builds, artifact manifest tooling, and the X-LINK experiment (3.3) | M | T01 |
|  | T05 | Walking skeleton on topology TA: Worker, `Vfs` trait with in-memory tree, builtin `echo` and `cat`, snapshot, kill and respawn, baseline measurements | L | T03, T04 |
|  | T06 | Walking skeleton on topology TB with the WASI shim and custom imports (TC only if TB re-entrancy fails) | M | T03, T04, T05 |
|  | T07 | brush-core compile feasibility and platform audit on TA and TB (S1, S2) | M | T04 |
|  | T08 | brush-core plus VFS smoke on TA and TB (S3 to S7) | L | T05, T06, T07 |
|  | T09 | Compile and run smoke for one uutils crate, the ripgrep stack, eawk, and awk-rs on TA and TB; artifact identity and patch inventory (S8 to S10) | M | T05, T06 |
| **Gate G1** |  | Topology decision by the rule in 3.3, performance threshold calibration, bundle decision if needed |  | T01 to T09 |
| B: Shell and utilities (chosen topology only) | T10 | brush-core full integration (the rest of the B suite) | L | G1, T08 |
|  | T11 | Stream and pipeline experiment suite: D1 baseline, D2 candidate, tests S-B1 to S-B10, fuzz set (4.4) | L | G1, T08, T09 |
|  | T12 | Coreutils integration | M | T11 |
|  | T13 | grep integration: ripgrep stack versus own baseline, hypotheses H1 to H10, grep corpus (4.5.1) | L | T11, T09 |
|  | T14 | sed and find sourcing and integration | M | T11 |
| **Gate G2** |  | Shell, pipeline, and utility evidence review. Contingency C1 considered here only if triggered, and only with your separate approval. |  | T10 to T14 |
| C: AWK, grading, limits, identity | T15 | `AwkEngine` interface plus eawk adapter | M | G1 |
|  | T16 | awk-rs adapter | M | G1 |
|  | T17 | AWK corpus runs, strata, calculation, and failure ledger (4.6.1) | M | T15, T16, T11 |
|  | T18 | Resource limits and recovery suite | M | G1, T11 |
|  | T19 | Grading interface spike with REF, VA, KIA, and PAA sets (4.8) | M | T10 |
|  | T20 | Same-build isolation, artifact identity across modes, persistence adapter, and export formats | M | G1, T10 |
| **Gate G3** |  | AWK engine selection evidence, limits, grading, and identity review |  | T15 to T20 |
| D: Close-out | T21 | Measurements, dependency, license, and maintenance audit | M | G3 |
|  | T22 | Evidence report and failure ledger | S | T21 |

**Totals:** 22 tasks and 47 units (Stage A 19, Stage B 13, Stage C 12, Stage D 3). This replaces v3.0's 18 tasks and 36 units. The increase is Stage A's brush-core, utility, and artifact evidence, the dedicated pipeline task, and the grep integration task. Contingency reserve: 9 units (about 20%), usable only with your approval, for a maximum of 56. The AWK adapters get equal timeboxes (T15 and T16, 2 units each) so neither engine is favored.

**Timebox rules:** each task allows at most two Copilot attempts and two review cycles. An overrun stops the task, and I report what is done, what remains, and why, before anything else proceeds. No stage starts without the previous gate approved. Parallelism: T02, T03, and T04 after T01; T05 and T07 together, with T06 following T05; T12, T13, and T14 together; T15 and T16 together; T18, T19, and T20 together after their dependencies.

## 8. Technical risks and unsupported features

| ID | Risk | L | I | Mitigation |
| --- | --- | --- | --- | --- |
| K1 | brush-core depends on OS facilities (processes, descriptors, nix, tokio runtime) and may not run in a browser without heavy patching | H | H | S1 and S2 before G1 (T07, T08); patch inventory; contingency C1 only with your approval |
| K2 | Async runtime on single-threaded WASM complicates pipelines and cancellation | M | H | D2 experiment in T11; test whether brush-core's runtime can be driven cooperatively (T08) |
| K3 | uutils utilities assume global stdio and `std::fs` | H | M | S8 smoke before G1; per-utility adapters; topology choice |
| K4 | ripgrep searcher uses blocking reads and ripgrep's own output formats, and the crates provide no GNU option handling, BRE and ERE translation, or exit-status conventions | H | M | Hypotheses H1 to H10 (4.5.1); own-baseline G2 as comparison |
| K5 | Both AWK engines are young (0.x) and their compatibility claims are self-reported | M | H | Same frozen corpus, strata and formulas (4.6.1), failure ledger; uutils AWK as research reserve |
| K6 | eawk's license and file-I/O hooks are unknown | M | M | Verify at the crate registry and in T09 and T15 |
| K7 | Regex semantics drift (backreferences, leftmost-longest versus leftmost-first) | H | M | Regex strategy and tests; document differences |
| K8 | WASM size and cold start | M | M | Baseline at M1; lazy-load the lab only |
| K9 | Memory cap behavior on allocation failure | M | M | L-group tests; Worker kill as backstop |
| K10 | Safari behavior and storage eviction | M | M | Safari policy in 2.2; backup prompts |
| K11 | Content workload (Claude-authored) and correctness | H | H | Oracle-generated expected outputs; ADR-011 gate |
| K12 | Dependency churn across many young crates | M | M | Pin versions; audit in T21; dependency scanners in CI |
| K13 | Terminal accessibility limits | M | M | Screen-reader mode, honest statement |
| K14 | TB re-entrancy: the WASI shim calls back into the module during a `std::fs` call | M | H | Borrow-discipline rule, targeted tests in T06 and T08; TC fallback needs bundle approval |
| K15 | Mixed-target linking is unsupported, so a topology could force a multi-module bundle that may not count as one artifact | M | M | X-LINK in T04; bundle decision at G1; single module preferred |
| K16 | Pipeline design D2 may deadlock or be too complex; D1 may not meet the criteria | M | H | Fuzz and S-B tests decide; report ledger; no criterion relaxed |
| K17 | The grader runs client-side, so a determined learner can inspect fixtures and forge progress | H | L | Stated limits (4.8); isolation by structural absence, not secrecy |
| K18 | AWK corpus composition disputes (ambiguity, easy tests) | M | M | Frozen corpus, caps, macro and floor conditions, your review of the composition table before T15 |
| K19 | PCRE2 (C library) or other C dependencies may not build for WASM or may add license obligations | M | M | Treated as optional; evaluated only if fancy-regex-based backreference support fails (H6) |

**Unsupported by design (documented to learners):** job control and background processes, real subprocesses and network access, signal traps, full Bash compatibility, loadable awk extensions. **Conditional until proven:** `[[ ]]`, arrays, here-strings, process substitution, gawk extensions (`gensub`, `asort`, `strftime`, `FPAT`, regex `RS`, `PROCINFO`), grep `-P`, and sed backreferences in BRE and ERE.

## 9. Dependencies, licenses, and maintenance

License checks are \[V\] only where stated. Every other entry is verified in T21 before approval.

| Component | License | Maintenance notes |
| --- | --- | --- |
| brush-core | MIT \[V\] | Active project; embedding is a secondary use case; fork risk |
| uutils coreutils | MIT \[V\] | Large active project; WASI support recent |
| uutils sed 0.1.1 | MIT \[V\] | Early version |
| sed-rs 1.0.0 | MIT or Apache-2.0 \[V\] | Single-vendor project |
| red (sed) | MIT \[V\] | Experimental |
| uutils findutils and diffutils | to verify | Exist \[V\]; embedding unverified |
| grep-matcher | Unlicense or MIT \[V\] | Part of the ripgrep repository |
| grep-searcher, grep-regex, grep-printer | to verify (same repository, expected to match) | Part of the ripgrep repository |
| grep-pcre2 (optional) | to verify | Depends on the PCRE2 C library \[A\], so a WASM build and license risk |
| eawk 0.1.1 | not stated on the pages read; to verify | Version 0.1.1; zero dependencies \[V\] |
| awk-rs 0.x | to verify | Version 0.x; depends on `regex` \[V\] |
| regex, fancy-regex, wasm-bindgen, wasm-opt | to verify | Widely used \[A\] |
| xterm.js | MIT \[V, earlier research\] | Active |
| Oracles: gawk, onetrue-awk, GNU tools | GPL or similar | CI only, never shipped |

Working licenses (carried forward, section 2.2): Apache-2.0 for code, CC BY 4.0 for lessons, CC0 for synthetic fixtures. An attribution inventory and a license gate run in CI.

## 10. Milestones and exit criteria

Both milestones are PoC work. They are not application implementation. Each is complete only when every exit criterion is met with evidence (CI logs, test reports, raw measurement files) that I review and you accept.

### 10.1 M1: Foundation and walking skeletons (T01 to T06), the first milestone

| # | Exit criterion |
| --- | --- |
| X1 | The oracle container builds from a clean checkout, with all tool versions recorded and documented |
| X2 | Corpus generators are deterministic: two runs with the same seed give byte-identical fixtures and expected outputs. The AWK and grading catalogs are frozen and hashed, and their composition tables are ready for your review. |
| X3 | The browser harness runs end to end in Chromium and Firefox (Safari result or a documented absence) |
| X4 | The engine builds reproducibly from a clean checkout for each tested topology. Targets are recorded. The X-LINK result is recorded, including failures. |
| X5 | The Engine Contract messages `init`, `exec`, `interrupt`, `reset`, `snapshot`, and `restore` work through the harness on TA and TB |
| X6 | `echo`, `cat`, a pipe, and `>` and `>>` redirection work in each skeleton through the in-memory Rust VFS |
| X7 | The VFS isolation probe suite passes 100% on each topology, and each artifact's import list shows no filesystem, process, or network host function beyond the allowed list |
| X8 | Snapshot and restore are byte-identical by hash |
| X9 | Worker kill and respawn restore a clean session, repeated 100 times with no leaks observed |
| X10 | Baseline measurements recorded with raw data for each topology: compressed and uncompressed size, cold and warm start, respawn time, and memory, 30 runs each |
| X11 | The artifact manifest hash is identical when the engine is loaded in workspace, challenge, and validator modes on each topology |
| X12 | The test report lists every test run, including failures, and no criterion was changed after the first run |

M1 does not include brush-core, utilities, AWK, grading, or persistence.

### 10.2 M2: Shell, VFS, and utility smoke evidence (T07 to T09)

M2 completes when smoke tests S1 to S10 (section 4.2) have run on topologies TA and TB (TC only if triggered), with every failure listed and the patch inventory complete. It ends in a recommendation made by the decision rule in 3.3, as the input to gate G1.

## 11. Milestone dependencies and roadmap

| Milestone or gate | Tasks | Depends on | Produces |
| --- | --- | --- | --- |
| M1 | T01 to T06 | none | Harness, skeletons, baseline measurements |
| M2 | T07 to T09 | T04, T05, T06 | Smoke evidence and patch inventory for the topology decision |
| **G1** |  | M1, M2 | Topology decision, calibrated performance thresholds, bundle decision if triggered. You decide. |
| M3 (Stage B) | T10 to T14 | G1, T08, T09 | Shell, pipeline, and utility evidence |
| **G2** |  | M3 | Review. C1 only if triggered and approved separately. |
| M4 (Stage C) | T15 to T20 | G1, and T10 or T11 where listed in section 7 | AWK, grading, limits, and identity evidence |
| **G3** |  | M4 | AWK engine selection evidence |
| M5 (Stage D) | T21, T22 | G3 | Evidence report and failure ledger. You approve the ADRs. |

**Critical path:** T01, T04, T05, T06, T08, G1, T10, T11, T17, G3, T21, T22. After M5: repository foundation, engine MVP, lab UI, content, progress, hardening, and deployment, delivered through small Copilot tasks, each reviewed.

## 12. Recommendations and decisions

**Technical recommendations (not yet approved):**

- R1: Evaluate TA and TB in Stage A (TC only if TB re-entrancy fails) and decide at G1 by the rule in 3.3.
- R2: Put both AWK engines behind one internal `AwkEngine` interface.
- R3: Use the regex strategy in 4.5 (fast engine by default, backtracking only for backreferences).
- R4: Keep the language-neutral Engine Contract.
- R5: Treat the grader as an engine session mode, not a separate service.
- R6: Compare pipeline designs D1 and D2 and let the S-B tests choose (4.4).
- R7: Compare grep candidates G1 (ripgrep stack) and G2 (own baseline) by the section 5 method.

**Decision record (Product Owner, 2026-12-12):**

| ID | Decision | Status |
| --- | --- | --- |
| D-0 | Approve plan v3.1 with 22 tasks and a 47-unit baseline budget | **APPROVED WITH EXCEPTIONS.** Conditions 1 to 7 are in section 2.4. |
| D-6 | Progress in Local Storage; workspace in IndexedDB; challenge sessions in isolated memory; exports kept separate | **CONFIRMED** (section 2.3) |
| Contingency | 9-unit reserve (cap 56) | **RESERVED, NOT pre-authorized.** Needs prior Product Owner approval. |
| T01 | Oracle container and runner (section 14) | **AUTHORIZED 2026-12-12**, repository, Python, and Docker parameters approved, with the conditions in section 14 |
| T02 and later | Every other task | **AUTHORIZED AND EXECUTED under Product Owner instruction (2026-12-22).** T02–T22 completed on `poc/phase2`. C1 custom interpreter and TA topology were implemented under this instruction but still require explicit Product Owner ratification (section 15, FL-06). |

**Scheduled gate decisions:** topology at G1 by the predefined rule (brush-core failed S1; TA implemented with C1 pending ratification; no bundle adopted); whether any custom-interpreter contingency (C1) may proceed (implemented under owner instruction; **explicit ratification still required**); AWK engine at G3 (eawk passes all gates, selected pending approval); final ADRs at M5 (`docs/adr/`, proposed).

Historical note: at the 2026-12-12 decision record only T01 was authorized. On 2026-12-22 the Product Owner instructed the coding agent to complete the PoC end to end and authorized required fixes, CI, and pushes. T03–T22 results, failed criteria, and the open C1/TA ratification are recorded in section 15 and `docs/failure-ledger.md`.

## 13. Sources

- eawk 0.1.1: https://docs.rs/eawk/latest/eawk/ and https://docs.rs/eawk/latest/eawk/io/index.html
- awk-rs: https://docs.rs/awk-rs
- brush shell: https://raw.githubusercontent.com/reubeno/brush/brush-shell-v0.5.0/README.md and https://docs.rs/crate/brush-core/0.3.2
- Conch (brush inside a host WASM runtime): https://github.com/sd2k/conch
- uutils coreutils platforms: https://uutils.github.io/coreutils/docs/platforms.html
- uutils sort on wasip1: https://github.com/uutils/coreutils/pull/11712
- Rust sed options: https://github.com/uutils/sed, https://docs.rs/crate/sed/0.1.1, https://github.com/uutils/red, https://docs.rs/crate/sedx/latest, https://docs.rs/crate/sed-rs/latest/source/Cargo.toml
- uutils findutils and diffutils overview: https://wiki.nixos.org/w/index.php?oldid=24102&title=Uutils
- Cloudflare Pages to Workers guidance: https://developers.cloudflare.com/workers/static-assets/migrate-from-pages/
- Browser storage quotas and eviction: https://developer.mozilla.org/docs/Web/API/Storage\_API/Storage\_quotas\_and\_eviction\_criteria

Added in v3.1 (ripgrep library crates):

- ripgrep as a library, overview of the matcher, searcher, and sink split: https://github.com/BurntSushi/blog/blob/ag/libripgrep/content/post/libripgrep.md
- grep-searcher source and documentation: https://docs.rs/crate/grep-searcher/latest/source/src/lib.rs
- libripgrep design note and the statement that the pieces must be tied together by the user: https://www.github.com/BurntSushi/ripgrep/issues/162
- Original libripgrep commit with the grep-matcher license files (Unlicense or MIT): https://www.github.com/BurntSushi/ripgrep/commit/70c92fd891177b5a6707e2d7297baf1a21606b08

## 14. T01: AUTHORIZED (Copilot task brief)

**Status: AUTHORIZED by the Product Owner on 2026-12-12, with the conditions in this section.** Scope is limited to the oracle container and runner. T02 and every later task are not authorized, and the 9-unit contingency is not authorized. The text below is the brief for GitHub Copilot.

**Task ID:** T01

**Title:** Oracle container with pinned tool versions

**Size and timebox:** S (1 unit). At most two Copilot attempts and two review cycles. An overrun stops the task, and I report before anything else proceeds. **Depends on:** nothing.

**Objective.** Build a reproducible, network-isolated container of the real reference tools, plus a thin runner that returns deterministic, structured results. These tools are the only source of expected outputs for every later test (section 6.1).

**Background.** Plan sections 6.1 and 6.4 require expected outputs to come only from pinned real tools: dash, bash, GNU coreutils, GNU grep, GNU sed, GNU findutils, gawk, and onetrue-awk (the original BWK awk). They are used as CI oracles only and are never shipped. This task contains no Rust, no engine code, and no WASM.

**Scope (in).** A Dockerfile, a version lock file, a runner, self-tests, a CI workflow, a README, and a NOTICE file.

**Files and components expected (proposed paths, on the PoC branch):**

- `poc/oracle/Dockerfile`
- `poc/oracle/versions.lock.json` (base image digest, package versions, archive snapshot date, per-tool binary SHA-256)
- `poc/oracle/oracle_run.py` (the runner)
- `poc/oracle/Makefile` with targets `build`, `versions`, `selftest`, `isolation-test`, `determinism-test`, and `all`
- `poc/oracle/tests/` (self-test cases and test scripts)
- `poc/oracle/README.md` and `poc/oracle/NOTICE`
- `.github/workflows/oracle.yml`

**Technical requirements.**

1. **Pinning.** The base image is pinned by digest. Packages are installed at exact versions from a dated archive snapshot (Debian snapshot or equivalent \[A\]; Copilot confirms availability). If exact pinning is impossible, Copilot stops and reports the options. It must not float versions.
2. **Tools.** dash, bash, GNU coreutils, GNU grep, GNU sed, GNU findutils, gawk, and onetrue-awk. For each tool, record the package name and version, the version output, the binary path, and the SHA-256. `gawk` and `onetrue-awk` must be separately addressable, and the bare name `awk` must not be used to select either.
3. **Runner input.** Tool name, arguments, an optional stdin file, an optional fixture directory (mounted read-only), and an optional timeout.
4. **Runner isolation.** No network. Read-only root filesystem. A writable tmpfs working directory only. A non-root user. A scrubbed environment (`LC_ALL=C`, `TZ=UTC`, fixed `PATH`, no configuration read from a home directory). CPU, memory, and process limits. Default timeout 10 seconds. Default stdout and stderr cap 16 MiB, with a truncation flag.
5. **Runner output.** One JSON object per run: tool identity, arguments, stdin SHA-256, stdout and stderr as base64, exit status, terminating signal, `timed_out`, `truncated`, and wall time (informational, excluded from determinism comparison).
6. **Determinism.** Identical inputs give identical stdout, stderr, and exit status across 20 runs for deterministic commands. The README lists the nondeterminism sources (date, random values, process IDs, hash ordering, locale) and how the runner neutralizes the controllable ones.
7. **Licensing hygiene.** No tool binaries or sources are committed. The image is not published. The NOTICE states oracle-only use.
8. **Tooling.** Python 3 standard library only, with the exact Python version pinned (see the runner structure below), and POSIX shell for the Makefile. No third-party PyPI dependencies. Python subprocess calls may invoke only the pinned oracle tools inside the isolated container.
9. **CI.** The workflow builds the image and runs `make all` on a GitHub-hosted Ubuntu runner, and uploads logs and the version check output as artifacts. If a container runtime is unavailable in Copilot's environment, Copilot reports it and does not work around it.

**Acceptance criteria (all must hold).**

| # | Criterion |
| --- | --- |
| AC1 | `make build` succeeds from a clean checkout |
| AC2 | `make versions` output matches `versions.lock.json` exactly for all eight tools. Any drift fails. |
| AC3 | Building twice (the second in a separate CI run on another day or machine) yields an identical version manifest. The image digest itself may differ and is noted. |
| AC4 | At least 40 smoke cases, at least 3 per tool, with hand-authored expected results for unambiguous cases (for example `echo hi` prints `hi`). 100% pass. |
| AC5 | A test proves `gawk` and `onetrue-awk` are different programs (different identity and a documented behavioral difference \[A\]) |
| AC6 | Isolation tests prove: (a) a network connection attempt fails; (b) a write outside the tmpfs fails; (c) host paths are invisible except mounted fixtures; (d) the fixture mount is read-only; (e) a runaway loop is killed within timeout plus 2 seconds with `timed_out` true; (f) `yes` hits the output cap with `truncated` true at the cap; (g) the environment is scrubbed |
| AC7 | The 20-run determinism test passes for 10 deterministic commands |
| AC8 | README (usage, JSON schema, how to update pins, limitations) and NOTICE exist, and the CI run is green with logs attached |

**Tests required.** Self-test (AC4, AC5), isolation test (AC6), determinism test (AC7), version check (AC2), and the CI run (AC3, AC8).

**Verification commands.**

```
git checkout poc/phase2
make -C poc/oracle build
make -C poc/oracle versions
make -C poc/oracle selftest
make -C poc/oracle isolation-test
make -C poc/oracle determinism-test
make -C poc/oracle all
```

Each must exit 0. `versions` must list eight tools. The test summaries must show 100% passing counts.

**Copilot's report must include:** the exact resolved versions and digests, command transcripts or CI links, anything it could not pin, any deviation from this specification, and the number of attempts used.

**Out of scope.** Any Rust, engine, WASM, or UI code; corpus generation (T02); the browser harness (T03); toolchain and target work (T04); other shells and tools (mawk, BusyBox); publishing the image; performance tuning.

**Approved task parameters (2026-12-12).**

1. **Repository:** the existing canonical Anvesana repository (the `origin` remote). Branch `poc/phase2`, directory `poc/oracle/`. No other repository is created.
2. **Language:** Python 3 standard library only, no PyPI dependencies. The exact Python version is pinned: the package version from the pinned archive snapshot, recorded in the lock file.
3. **Container runtime:** Docker, verified in the actual Copilot execution environment and in the CI runner. It is not assumed to exist.

**Runner structure (clarification so the language and isolation conditions agree).** The Python runner and all Python test drivers run inside the container, and they are the only code that launches oracle tools, through subprocess, with a scrubbed environment, a timeout, and an output cap. The host side is a POSIX shell Makefile that builds the image and starts the container with the isolation flags (no network, read-only root, tmpfs working directory, non-root user, resource limits, read-only fixture mount). No Python runs on the host. If Copilot finds this structure conflicts with any requirement above, it stops and reports.

**Preflight P0 (before any change except the minimal preflight workflow; not counted as an attempt).**

1. Repository identity and state: run `git rev-parse --show-toplevel`, `git remote -v`, `git branch --show-current`, `git status --porcelain=v1`, and `git log -1`. Report the `origin` URL and the working tree status. If `origin` cannot be identified, or the working tree is not clean, stop and report. Do not clean, stash, or reset anything.
2. Docker in Copilot's environment: run `docker version` and `docker info`, then a minimal smoke test that runs the chosen base image, referenced by digest, with `/bin/true`. Report each command, its output, and its exit code.
3. Docker on CI: run the same three checks in a minimal workflow on a GitHub-hosted Ubuntu runner and report the run link.
4. Branch: if `poc/phase2` does not exist, create it from the default branch head and report the base commit. If it exists, check it out and report its head and how it differs from the default branch. No force-push, no merge, and no pull request unless the Product Owner asks.
5. If any step fails, stop and report the exact command, output, and exit code. Do not install Docker, switch to another runtime (Podman or otherwise), use a remote builder, or introduce any workaround.

**Prohibitions.** Do not implement Rust or WASM components. Do not build the application execution engine. Do not modify application functionality. Do not start T02 or any later task. Do not use the reserved 9-unit contingency. Do not expand T01 beyond its 1-unit timebox.

**Limits.** At most two attempts and two review cycles. An attempt is one full implement-and-verify cycle. Preflight is not an attempt. An overrun stops the task, and the architect reports before anything else proceeds.

**Final report (all seven items required):**

1. Files created or changed.
2. The pinned base image digest and the exact tool versions (including the Python version).
3. Runtime preflight results for Copilot's environment and CI.
4. All eight acceptance criteria, each with evidence (command output or CI links).
5. Smoke-test and determinism results.
6. Any failures, limitations, or deviations from this brief.
7. Commit hash(es) and branch information.

After the report, stop and wait for the Product Owner's review and explicit authorization of T02.

---

## 15. Execution addendum (2026-12-22): T03–T22 evidence and reconciliation

**Authorization.** The Product Owner instructed: "can you do to the end, i approve all check the my prompt text and fix needed in that, you can multi agent, i want final result do github push if needed", and later requested the project name be changed to Anvesana. T03–T22 were executed on branch `poc/phase2`. The project name was reconciled in the plan, README, code crates (`anvesana-*`), harness, and evidence. The frozen corpus catalogs and approved acceptance criteria were not changed.

**Decision register reconciliation (2026-12-22):**

| Item | Executed outcome | Status |
| --- | --- | --- |
| Topology G1 | TA: one `wasm32-unknown-unknown` module, zero imports; TB: `wasm32-wasip1` reactor under Node WASI only, no browser shim; no bundle. `brush-core` S1 failed on TA/TB. | TA adopted pending PO ratification; formal G1 rule not satisfied for brush-core. |
| C1 custom interpreter | Implemented custom Rust shell interpreter (~7,959 LOC) + VFS/utilities/grading/contract (~3,000 LOC total engine/VFS). | **Implemented; explicit PO C1 approval still required (FL-06).** |
| AWK G3 | eawk 294/294 all gates pass; awk-rs 244/294 fails REQ/INT/category/overall gates. | eawk selected pending PO approval; all 50 awk-rs failures ledgered. |
| Pipeline | D1 baseline measured (historical S-B1/B2/B3/B4/B10 failures preserved); D2 pull-based bounded streaming implemented; **S-B1–S-B10 all pass 10/10** with fresh Chromium/Firefox S-B10 evidence. | **Pass on current evidence; timing thresholds uncalibrated (PO).** |
| Shell/utilities | Shell 288/288, extras 84/84, utilities 349/349 (28 tools); custom interpreter. | Pass on TA. |
| VFS/grading/limits/identity | VFS 88/88 + 11/11 probes; grading 100% all sets; limits 10/10; manifest identical 3 modes; 100 challenge runs workspace byte-identical. | Pass. |
| Persistence | Local Storage progress + IndexedDB workspace + exports/import validation + two-tab lock: Node 31/31, Chromium/Firefox 9/9 each. | Pass. |
| Measurements T21 | TA 1,726,472 bytes raw / 588,882 gzip / 410,597 brotli; TB 1,765,162 / 610,481 / 428,286; 30 cold/warm/memory samples and 30 browser respawn samples per browser recorded. | Baseline recorded; thresholds uncalibrated (PO). |
| License audit | 34 linked crates all permissive; eawk fork Apache-2.0; xterm MIT; GPL oracles CI only. | Pass. |
| T22 close-out | Final evidence report, failure ledger, ADRs 011–014, README update, `.gitignore`, engine CI workflow. | Complete; ADRs proposed pending PO approval. |

**Remaining open gaps (do not treat as accepted sign-off):** C1 approval deviation (FL-06); uutils `uu_cat` TA smoke (FL-08); awk-rs gates / eawk selection (FL-09); TB browser shim partial (FL-10); Safari untested (FL-12); thresholds open (FL-13). Pipeline criteria S-B1–S-B10 were historically failed under D1 but now pass under D2 (FL-01–FL-05 resolved). See `docs/failure-ledger.md`.

**Evidence locations:** `docs/evidence/final-evidence-report.md`, `docs/evidence/raw/`, `docs/evidence/logs/`, `docs/dependency-license-audit.md`, `docs/adr/`, `docs/failure-ledger.md`, `.github/workflows/engine.yml`.

### 15.1 D2 pipeline follow-up (2026-12-23)

**Implementation.** D2 pull-based bounded streaming was added in
`poc/engine/crates/anvesana-engine/src/stream.rs` and wired into pipeline execution for
simple streamable stages (`yes`, `seq`, `cat`, `wc`, `grep`/`egrep`/`fgrep`, `cut`,
`sort`, `uniq`, `head`, `tail`) with 8 KiB chunks, a 64 KiB queue budget, early-close
drain with status 0/141 semantics, cooperative cancellation, and `max_pipe_bytes`-bounded
line buffering. Unsupported or compound stages keep the sequential fallback. The browser
harness Worker is now a supervisor around an inner engine Worker: an interrupt during
active execution terminates the inner Worker, acknowledges immediately, respawns and
re-initializes it, restores the pre-exec snapshot, and resolves the original exec as
status 124 with `interrupted: true` and `restored: true`.

**Current pipeline results (`docs/evidence/raw/pipeline-suite-summary.json`):** all ten
criteria S-B1–S-B10 pass (10/10 functional), with S-B10 verified from fresh
`docs/evidence/raw/pipeline-browser.json` Chromium 8/8 and Firefox 8/8 evidence
(`observedDuringExec: true` in both). The D1 baseline failures and resolution evidence
are retained in `docs/failure-ledger.md` / `failure-ledger.json` (FL-01–FL-05 resolved).
The Docker-backed pipeline CI job now depends on the browser job, downloads fresh browser
evidence, and fails unless all criteria pass. Local validation used the local bash oracle
because Docker daemon was unavailable; CI runs the pinned Docker oracle.

### 15.2 Phase 3 MVP foundation start (2026-12-23)

After the M5 PoC close-out, the Product Owner selected "Start Phase 3 MVP foundation."
Work began on branch `mvp/foundation` without altering the frozen catalogs, the
validated engine artifact, or the Phase 2 evidence. The first slice is an `app/` Astro
project using the unchanged TA artifact (synced from `poc/harness/` at dev/build) and
xterm.js: landing page, five seed guided challenges, challenge lab with Run/Check/Stop/
Reset and Local Storage progress written only on validated pass, Full Terminal with
IndexedDB workspace persistence and single-writer two-tab behavior, progress
export/import with preview validation, and an app CI workflow. Browser smoke results
are 24/24 Chromium and 24/24 Firefox with zero console errors; unit checks are assets
7/7, content+engine 97/97, persistence 33/33. See `docs/phase-3-mvp-foundation.md` for
scope, commands, and remaining gaps (engine build promotion, more content, workspace
backup/restore UI, deployment, and inherited Phase 2 open items).
