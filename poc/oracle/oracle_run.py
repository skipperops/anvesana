#!/usr/bin/env python3
"""Pinned oracle runner for Anvesana Phase 2 P0 (T01).

The runner executes one pinned reference tool and emits one JSON object on
stdout. It is intentionally small and standard-library only. The host
Makefile supplies the container isolation flags; this script supplies the
scrubbed process environment and output limits.

Usage:
    oracle_run.py --tool bash --timeout 10 -- -c 'echo hi'
    oracle_run.py --tool grep --stdin /fixtures/input.txt -- foo
    oracle_run.py --versions

The last command prints the pinned tool manifest. It contains no timestamps
or machine-specific data so that it can be compared byte-for-byte with
versions.lock.json.
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import json
import os
import resource
import signal
import subprocess
import sys
import tempfile
import time

BASE_IMAGE = "debian:13-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979"
DEBIAN_SNAPSHOT = "20261220T000000Z"
WORKDIR = "/work"
FIXTURES = "/fixtures"
DEFAULT_TIMEOUT = 10.0
DEFAULT_OUTPUT_CAP = 16 * 1024 * 1024
MAX_INPUT = 16 * 1024 * 1024
SAFE_PATH = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"
SAFE_ENV = {
    "PATH": SAFE_PATH,
    "LC_ALL": "C",
    "TZ": "UTC",
    "HOME": WORKDIR,
}

COREUTILS_COMMANDS = [
    "basename", "cat", "cp", "cut", "dirname", "echo", "env", "false",
    "head", "id", "ls", "mkdir", "mv", "printf", "pwd", "rm", "seq",
    "sleep", "sort", "tail", "tee", "touch", "tr", "true", "uniq", "wc",
    "yes",
]
FINDUTILS_COMMANDS = ["find", "xargs"]

TOOL_GROUPS = {
    "dash": {"package": "dash", "path": "/usr/bin/dash"},
    "bash": {"package": "bash", "path": "/usr/bin/bash"},
    "coreutils": {"package": "coreutils", "path": "/usr/bin", "commands": COREUTILS_COMMANDS},
    "grep": {"package": "grep", "path": "/usr/bin/grep"},
    "sed": {"package": "sed", "path": "/usr/bin/sed"},
    "findutils": {"package": "findutils", "path": "/usr/bin", "commands": FINDUTILS_COMMANDS},
    "gawk": {"package": "gawk", "path": "/usr/bin/gawk"},
    "onetrue-awk": {"package": "original-awk", "path": "/usr/bin/original-awk"},
}

COMMAND_MAP = {}
for _group, _spec in TOOL_GROUPS.items():
    if "commands" in _spec:
        for _command in _spec["commands"]:
            COMMAND_MAP[_command] = (_group, os.path.join(_spec["path"], _command))
    else:
        COMMAND_MAP[_group] = (_group, _spec["path"])

# onetrue-awk is the public tool name used by the test harness. The Debian
# package is original-awk; expose only the explicit name, never bare awk.
COMMAND_MAP["onetrue-awk"] = ("onetrue-awk", "/usr/bin/original-awk")
COMMAND_MAP.pop("awk", None)


def sha256_file(path: str) -> str:
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def package_version(package: str) -> str:
    completed = subprocess.run(
        ["/usr/bin/dpkg-query", "-W", "-f=${Version}", package],
        capture_output=True,
        text=True,
        env=SAFE_ENV,
        timeout=10,
        check=False,
    )
    if completed.returncode != 0:
        return "unknown"
    return completed.stdout.strip()


def version_output(path: str) -> str:
    for flag in ("--version", "-version", "-V"):
        try:
            completed = subprocess.run(
                [path, flag],
                capture_output=True,
                text=True,
                env=SAFE_ENV,
                timeout=10,
                check=False,
            )
        except (OSError, subprocess.TimeoutExpired):
            continue
        text = (completed.stdout or completed.stderr or "").strip()
        if completed.returncode == 0 and text:
            return text.splitlines()[0].strip()
    return ""


def tool_manifest() -> dict:
    tools = {}
    for name, spec in TOOL_GROUPS.items():
        package = spec["package"]
        entry = {
            "package": package,
            "package_version": package_version(package),
        }
        if "commands" in spec:
            binaries = {}
            for command in spec["commands"]:
                path = os.path.join(spec["path"], command)
                binaries[command] = {
                    "path": path,
                    "sha256": sha256_file(path),
                    "version_output": version_output(path),
                }
            entry["binaries"] = binaries
            entry["version_output"] = binaries[spec["commands"][0]]["version_output"]
        else:
            path = spec["path"]
            entry["path"] = path
            entry["sha256"] = sha256_file(path)
            entry["version_output"] = version_output(path)
        tools[name] = entry

    python_path = "/usr/bin/python3"
    return {
        "schema": 1,
        "base_image": BASE_IMAGE,
        "debian_snapshot": DEBIAN_SNAPSHOT,
        "tools": tools,
        "python3": {
            "package": "python3",
            "package_version": package_version("python3"),
            "path": python_path,
            "sha256": sha256_file(python_path),
            "version_output": version_output(python_path),
        },
    }


def resolve_tool(tool: str) -> tuple[str, str]:
    if tool not in COMMAND_MAP:
        raise ValueError(
            "unsupported tool %r; use one of: %s"
            % (tool, ", ".join(sorted(COMMAND_MAP)))
        )
    return COMMAND_MAP[tool]


def _child_limits(output_cap: int) -> None:
    # stdout/stderr are written to regular files. RLIMIT_FSIZE makes a
    # runaway producer stop at the cap instead of filling the container.
    resource.setrlimit(resource.RLIMIT_FSIZE, (output_cap, output_cap))


def run_tool(
    tool: str,
    args: list[str],
    stdin_path: str | None = None,
    timeout: float = DEFAULT_TIMEOUT,
    fixture_dir: str | None = None,
    output_cap: int = DEFAULT_OUTPUT_CAP,
) -> dict:
    group, path = resolve_tool(tool)
    if not os.path.isfile(path):
        raise FileNotFoundError(path)

    cwd = fixture_dir or WORKDIR
    if cwd != WORKDIR and not (cwd == FIXTURES or cwd.startswith(FIXTURES + "/")):
        raise ValueError("fixture directory must be under %s" % FIXTURES)
    if not os.path.isdir(cwd):
        raise FileNotFoundError(cwd)

    stdin_bytes = b""
    if stdin_path:
        with open(stdin_path, "rb") as handle:
            stdin_bytes = handle.read(MAX_INPUT + 1)
        if len(stdin_bytes) > MAX_INPUT:
            raise ValueError("stdin exceeds %d bytes" % MAX_INPUT)

    if output_cap < 1:
        raise ValueError("output cap must be positive")

    os.makedirs(WORKDIR, exist_ok=True)
    started = time.monotonic()
    timed_out = False

    with tempfile.TemporaryDirectory(dir=WORKDIR, prefix="oracle-") as temp_dir:
        stdout_path = os.path.join(temp_dir, "stdout")
        stderr_path = os.path.join(temp_dir, "stderr")

        with open(stdout_path, "wb") as stdout_handle, open(stderr_path, "wb") as stderr_handle:
            process = subprocess.Popen(
                [path] + args,
                stdin=subprocess.PIPE,
                stdout=stdout_handle,
                stderr=stderr_handle,
                cwd=cwd,
                env=SAFE_ENV,
                start_new_session=True,
                preexec_fn=lambda: _child_limits(output_cap),
                close_fds=True,
            )
            try:
                process.communicate(input=stdin_bytes, timeout=timeout)
            except subprocess.TimeoutExpired:
                timed_out = True
                try:
                    os.killpg(os.getpgid(process.pid), signal.SIGKILL)
                except ProcessLookupError:
                    pass
                try:
                    process.communicate(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.communicate()

        stdout_size = os.path.getsize(stdout_path)
        stderr_size = os.path.getsize(stderr_path)
        with open(stdout_path, "rb") as handle:
            stdout_bytes = handle.read(output_cap)
        with open(stderr_path, "rb") as handle:
            stderr_bytes = handle.read(output_cap)

    returncode = process.returncode
    terminated_by_signal = returncode < 0
    truncated = (
        stdout_size >= output_cap
        or stderr_size >= output_cap
        or (terminated_by_signal and -returncode == signal.SIGXFSZ)
    )

    return {
        "tool": tool,
        "tool_group": group,
        "binary_path": path,
        "package": TOOL_GROUPS[group]["package"],
        "args": args,
        "cwd": cwd,
        "stdin_sha256": hashlib.sha256(stdin_bytes).hexdigest(),
        "stdin_size": len(stdin_bytes),
        "stdout_b64": base64.b64encode(stdout_bytes).decode("ascii"),
        "stderr_b64": base64.b64encode(stderr_bytes).decode("ascii"),
        "stdout_size": stdout_size,
        "stderr_size": stderr_size,
        "exit_status": returncode if returncode >= 0 else None,
        "signal": -returncode if terminated_by_signal else None,
        "timed_out": timed_out,
        "truncated": truncated,
        "timeout_seconds": timeout,
        "output_cap_bytes": output_cap,
        "wall_time_ms": int((time.monotonic() - started) * 1000),
    }


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="Run one pinned Anvesana oracle tool.")
    parser.add_argument("--tool", help="pinned tool or coreutils/findutils command name")
    parser.add_argument("--stdin", dest="stdin_path", help="optional stdin file")
    parser.add_argument("--timeout", type=float, default=DEFAULT_TIMEOUT, help="timeout in seconds (default 10)")
    parser.add_argument("--fixture-dir", help="optional read-only fixture directory under /fixtures")
    parser.add_argument("--output-cap", type=int, default=DEFAULT_OUTPUT_CAP, help="per-stream output cap in bytes")
    parser.add_argument("--versions", action="store_true", help="print the pinned tool manifest")
    parser.add_argument("command", nargs=argparse.REMAINDER, help="tool arguments; use -- before them")
    return parser


def main(argv: list[str]) -> int:
    if "--versions" in argv:
        print(json.dumps(tool_manifest(), indent=2, sort_keys=True))
        return 0

    parser = build_parser()
    namespace = parser.parse_args(argv)
    if not namespace.tool:
        parser.error("--tool is required unless --versions is used")

    args = namespace.command
    if args and args[0] == "--":
        args = args[1:]

    try:
        result = run_tool(
            namespace.tool,
            args,
            stdin_path=namespace.stdin_path,
            timeout=namespace.timeout,
            fixture_dir=namespace.fixture_dir,
            output_cap=namespace.output_cap,
        )
    except Exception as error:  # noqa: BLE001 - the CLI must always emit JSON.
        print(json.dumps({"error": type(error).__name__, "message": str(error)}, sort_keys=True))
        return 2

    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
