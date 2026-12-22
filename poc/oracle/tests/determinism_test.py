#!/usr/bin/env python3
"""Determinism check for the T01 oracle container (AC7).

Ten deterministic commands are run 20 times each. Stdout, stderr, and exit
status must be byte-identical across all runs. Wall time is informational
and deliberately excluded from the comparison.
"""

from __future__ import annotations

import json
import subprocess
import sys

RUNNER = "/opt/oracle/oracle_run.py"
FIXTURES = "/fixtures/sample.txt"
RUNS = 20

COMMANDS = [
    ("dash", ["-c", "echo deterministic"], None),
    ("bash", ["-c", "printf '%s\\n' one two"], None),
    ("seq", ["1", "5"], None),
    ("grep", ["-E", "alpha|beta", FIXTURES], None),
    ("sed", ["s/alpha/ALPHA/", FIXTURES], None),
    ("find", ["/fixtures", "-maxdepth", "1", "-name", "*.txt", "-print"], None),
    ("xargs", ["echo"], FIXTURES),
    ("gawk", ["{print $1}", FIXTURES], None),
    ("onetrue-awk", ["{print $1}", FIXTURES], None),
    ("wc", ["-l", FIXTURES], None),
]


def run_one(tool: str, args: list[str], stdin_path: str | None = None) -> dict:
    command = [sys.executable, RUNNER, "--tool", tool]
    if stdin_path:
        command += ["--stdin", stdin_path]
    command += ["--"] + args
    completed = subprocess.run(
        command,
        capture_output=True,
        text=True,
        timeout=20,
        check=False,
    )
    if completed.returncode != 0:
        raise AssertionError("runner failed: %s" % (completed.stdout or completed.stderr))
    return json.loads(completed.stdout)


def main() -> int:
    failures = []
    for tool, args, stdin_path in COMMANDS:
        first = run_one(tool, args, stdin_path)
        baseline = {
            "stdout_b64": first["stdout_b64"],
            "stderr_b64": first["stderr_b64"],
            "exit_status": first["exit_status"],
            "timed_out": first["timed_out"],
            "truncated": first["truncated"],
        }
        for index in range(1, RUNS):
            result = run_one(tool, args, stdin_path)
            current = {
                "stdout_b64": result["stdout_b64"],
                "stderr_b64": result["stderr_b64"],
                "exit_status": result["exit_status"],
                "timed_out": result["timed_out"],
                "truncated": result["truncated"],
            }
            if current != baseline:
                failures.append("%s %r run %d differed" % (tool, args, index + 1))
                break
        else:
            print("PASS: %s %r x %d identical" % (tool, args, RUNS))

    print("determinism commands: %d" % len(COMMANDS))
    print("determinism runs per command: %d" % RUNS)
    print("determinism failed: %d" % len(failures))
    for failure in failures:
        print("FAIL: " + failure)
    return 0 if not failures else 1


if __name__ == "__main__":
    sys.exit(main())
