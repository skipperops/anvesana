# Anvesana Phase 2 P0 oracle container (T01)

This directory contains the throwaway oracle container and runner for the
Anvesana Phase 2 P0 feasibility work. The oracle is **CI/test tooling only**:
it is not part of the Anvesana application, is not published, and is never
shipped to users.

The container provides pinned, unmodified reference tools so that later
harnesses can generate expected outputs from real programs:

- `dash`
- `bash`
- GNU coreutils
- GNU grep
- GNU sed
- GNU findutils
- GNU awk (`gawk`)
- the original BWK awk (`onetrue-awk`, Debian package `original-awk`)

No Rust, WASM, engine, or UI code lives here. This task (T01) is limited to
the oracle container and runner.

## Pinned environment

`versions.lock.json` is the authoritative manifest. It records the base
image digest, Debian archive snapshot, exact package versions, tool paths,
binary SHA-256 digests, version output, and the pinned Python 3 package
version. The current lock was generated from:

| Component | Pin |
| --- | --- |
| Base image | `debian:13-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979` |
| Debian archive snapshot | `20261220T000000Z` (trixie main) |
| Python 3 | `3.13.5-1` |
| dash | `0.5.12-12` |
| bash | `5.2.37-2+b10` |
| coreutils | `9.7-3` |
| grep | `3.11-4` |
| sed | `4.9-2+deb13u1` |
| findutils | `4.10.0-3` |
| gawk | `1:5.2.1-2+b1` |
| original-awk (`onetrue-awk`) | `2025-01-16-1` |

`dash` has no version flag; its `version_output` in the manifest is
intentionally empty and its Debian package version is authoritative.

## Requirements

- Docker with a reachable daemon. In the Docker Sandboxes development
  environment the agent user may need `sudo -n docker`; the Makefile detects
  `docker` or `sudo docker` automatically.
- GNU Make and a POSIX shell on the host.
- No host Python, no PyPI packages, and no network access inside the
  oracle container at runtime.

The build needs network access to pull the pinned base image and the dated
Debian snapshot. Runtime containers use `--network none`.

## Layout

- `Dockerfile` - builds the pinned Debian image.
- `oracle_run.py` - Python standard-library runner executed inside the
  container.
- `Makefile` - host-side build and verification entry points.
- `versions.lock.json` - pinned tool and package manifest.
- `tests/selftest.py` - hand-authored smoke cases, identity checks, and the
  gawk/onetrue-awk behavioral difference check.
- `tests/isolation_test.py` - isolation and resource-limit checks.
- `tests/determinism_test.py` - 20-run determinism checks.
- `tests/fixtures/sample.txt` - read-only fixture used by the tests.
- `README.md` - this file.
- `NOTICE` - oracle-only licensing notice.

## Usage

Run everything from the repository root:

```sh
make -C poc/oracle build
make -C poc/oracle versions
make -C poc/oracle selftest
make -C poc/oracle isolation-test
make -C poc/oracle determinism-test
make -C poc/oracle all
```

`versions` runs the runner's `--versions` manifest inside the isolated
container and compares it byte-for-byte with `versions.lock.json`. Any
drift fails the target.

To invoke the runner directly, use the same isolation flags as the
Makefile. In a normal Docker environment:

```sh
docker run --rm --network none --read-only \
  --tmpfs /work:rw,size=64m,mode=1777,noexec,nosuid,nodev \
  --user 65534:65534 --pids-limit 128 --memory 512m --cpus 1 \
  --cap-drop ALL --security-opt no-new-privileges --workdir /work \
  -v "$PWD/poc/oracle/tests/fixtures:/fixtures:ro" \
  anvesana-oracle:t01 --tool gawk -- '{print $1}' /fixtures/sample.txt
```

In the Docker Sandboxes development environment, replace `docker` with
`sudo docker`.

### Runner CLI

```text
oracle_run.py --tool TOOL [--stdin FILE] [--timeout SECONDS]
              [--fixture-dir DIR] [--output-cap BYTES] [--] ARGS...
oracle_run.py --versions
```

- `--tool`: `dash`, `bash`, `grep`, `sed`, `gawk`, `onetrue-awk`, a GNU
  coreutils command (`basename`, `cat`, `cp`, `cut`, `dirname`, `echo`,
  `env`, `false`, `head`, `id`, `ls`, `mkdir`, `mv`, `printf`, `pwd`,
  `rm`, `seq`, `sleep`, `sort`, `tail`, `tee`, `touch`, `tr`, `true`,
  `uniq`, `wc`, `yes`), or a GNU findutils command (`find`, `xargs`).
  The bare name `awk` is deliberately rejected.
- `--stdin`: optional host-visible file path inside the container; the
  runner reads at most 16 MiB.
- `--timeout`: per-run timeout in seconds, default `10`.
- `--fixture-dir`: optional directory under `/fixtures`; it must be
  mounted read-only by the caller.
- `--output-cap`: per-stream stdout/stderr cap in bytes, default
  `16777216` (16 MiB).
- `--versions`: print the pinned manifest and exit.

The last command prints one JSON object on stdout and exits `0` when the
runner itself completed, even if the invoked tool returned a non-zero exit
status. Runner/setup errors print a JSON error object and exit `2`.

### Runner output schema

| Field | Meaning |
| --- | --- |
| `tool` | Requested tool or command name |
| `tool_group` | Manifest group (`dash`, `coreutils`, `gawk`, etc.) |
| `binary_path` | Absolute path of the executed binary |
| `package` | Debian package name |
| `args` | Argument array passed to the tool |
| `cwd` | Working directory (`/work` or a `/fixtures/...` directory) |
| `stdin_sha256`, `stdin_size` | SHA-256 and byte length of stdin |
| `stdout_b64`, `stderr_b64` | Base64-encoded captured streams |
| `stdout_size`, `stderr_size` | Captured stream sizes in bytes |
| `exit_status` | Process exit status, or `null` when terminated by signal |
| `signal` | Terminating signal number, or `null` |
| `timed_out` | Whether the runner killed the process group on timeout |
| `truncated` | Whether either stream reached the output cap |
| `timeout_seconds`, `output_cap_bytes` | Effective limits |
| `wall_time_ms` | Informational wall time; excluded from determinism checks |

## Isolation

The Makefile starts every container with:

- `--network none`
- a read-only root filesystem
- a writable tmpfs at `/work` only (`noexec`, `nosuid`, `nodev`)
- non-root user `65534:65534`
- `--pids-limit 128`, `--memory 512m`, `--cpus 1`
- `--cap-drop ALL` and `--security-opt no-new-privileges`
- the fixture directory mounted read-only at `/fixtures`

The runner launches tools with a scrubbed environment containing only
`PATH`, `LC_ALL=C`, `TZ=UTC`, and `HOME=/work`. It does not read
configuration from a home directory. The `isolation-test` target verifies
network failure, write failure outside tmpfs, read-only fixtures, host-path
invisibility, tmpfs writability, runaway-loop timeout, output-cap
truncation, and environment scrubbing.

## Determinism and nondeterminism

`determinism-test` runs ten deterministic commands 20 times each and
requires byte-identical stdout, stderr, and exit status. Wall time is
informational and excluded.

Controllable nondeterminism is neutralized by:

- fixed `LC_ALL=C` and `TZ=UTC`
- fixed `PATH` and `HOME=/work`
- a scrubbed environment and no home-directory configuration
- no network and a read-only root filesystem
- pinned package versions from a dated archive snapshot

Sources that are **not** made deterministic by the runner, and are excluded
from determinism assertions unless a later test controls them explicitly:

- current date/time (`date`, time-dependent output)
- random values (`$RANDOM`, random seeds, `/dev/urandom`)
- process IDs (`$$`, `$PPID`) and scheduling/timing
- hash-table or directory iteration order (for example gawk array
  traversal) where the tool does not define an order
- locale-dependent collation or character handling outside `LC_ALL=C`
- host filesystem metadata (ownership, timestamps) and wall-clock timing

## Oracle identity and behavioral difference

`selftest` checks that `gawk` and `onetrue-awk` resolve to different
packages and binaries, and that their identity metadata differs. It also
runs the same program through both:

```awk
BEGIN { print gensub(/a/, "b", "g", "aa") }
```

GNU awk supports the GNU `gensub` extension and prints `bb` with exit
status `0`; the original BWK awk rejects `gensub` as an undefined function
with a non-zero exit status. This is the documented behavioral difference
used by the identity test.

## Updating pins

Do not float versions. To update the oracle:

1. Choose a new dated Debian archive snapshot and a new base image digest.
2. Update the base image `FROM` line and exact package versions in
   `Dockerfile`.
3. Update `BASE_IMAGE`, `DEBIAN_SNAPSHOT`, and the `TOOL_GROUPS` package
   paths if needed in `oracle_run.py`.
4. Rebuild and regenerate the manifest:
   ```sh
   make -C poc/oracle build
   make -C poc/oracle versions
   ```
   Commit the regenerated `versions.lock.json` together with the Dockerfile
   and runner changes.
5. Run `make -C poc/oracle all` and confirm all checks pass.
6. Push the branch and confirm the `oracle.yml` workflow is green.

If a snapshot or exact package version is unavailable, stop and report the
options rather than substituting floating versions.

## Limitations

- The oracle is a test fixture, not an Anvesana execution environment. It
  contains no browser, WASM, Rust engine, VFS, or UI.
- The runner invokes only the pinned tools listed above; it is not a
  general-purpose shell host.
- Output is capped per stream at 16 MiB by default. A producer that hits
  the cap is marked `truncated`; it may be terminated by `SIGXFSZ`, in
  which case `exit_status` is `null` and `signal` is set.
- Timeouts apply to the process group. A tool that ignores termination
  semantics may still require the runner's bounded cleanup window.
- The manifest is generated for the container architecture used to build
  it; CI compares against the committed lock on the same Ubuntu runner
  architecture.
- The build uses the dated snapshot over HTTP with `[trusted=yes]` because
  the minimal base image has no CA bundle; runtime has no network.

## CI

`.github/workflows/oracle.yml` runs on a GitHub-hosted Ubuntu runner. It
checks Docker availability, builds the image, runs `make -C poc/oracle all`,
and uploads the full log plus the version check output as workflow
artifacts. The image is not pushed or published.
