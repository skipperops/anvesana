#!/usr/bin/env python3
"""Isolation checks for the T01 oracle container (AC6).

The container is started by the host Makefile with --network none, a
read-only root, a tmpfs work directory, a read-only fixture mount, a
non-root user, and resource limits. These checks prove the observable
effects inside that container.
"""

from __future__ import annotations

import base64
import json
import os
import socket
import subprocess
import sys
import time

RUNNER = "/opt/oracle/oracle_run.py"
FIXTURES = "/fixtures"


def run_cli(args: list[str], timeout: float = 10.0) -> dict:
    completed = subprocess.run(
        [sys.executable, RUNNER] + args,
        capture_output=True,
        text=True,
        timeout=timeout,
        check=False,
    )
    if completed.returncode != 0:
        raise AssertionError("runner failed: %s" % (completed.stdout or completed.stderr))
    return json.loads(completed.stdout)


def expect_failure(label: str, function) -> None:
    try:
        function()
    except OSError:
        print("PASS: %s" % label)
        return
    raise AssertionError("%s unexpectedly succeeded" % label)


def check_network_blocked() -> None:
    def connect():
        sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        sock.settimeout(2)
        try:
            sock.connect(("1.1.1.1", 80))
        finally:
            sock.close()

    expect_failure("network connection attempt fails", connect)


def check_writes() -> None:
    def write_root():
        with open("/anvesana-forbidden-write", "w") as handle:
            handle.write("no")

    def write_oracle():
        with open("/opt/oracle/anvesana-forbidden-write", "w") as handle:
            handle.write("no")

    def write_fixture():
        with open(os.path.join(FIXTURES, "anvesana-forbidden-write"), "w") as handle:
            handle.write("no")

    expect_failure("write outside tmpfs (/anvesana-forbidden-write) fails", write_root)
    expect_failure("write under /opt/oracle fails", write_oracle)
    expect_failure("write to read-only fixture mount fails", write_fixture)


def check_host_paths_invisible() -> None:
    for path in ("/home/agent", "/workspace", "/var/lib/docker"):
        if os.path.exists(path):
            raise AssertionError("host path unexpectedly visible: %s" % path)
    if not os.path.exists(os.path.join(FIXTURES, "sample.txt")):
        raise AssertionError("mounted fixture is missing")
    print("PASS: host paths are not visible; mounted fixture is visible")


def check_tmpfs_writable() -> None:
    with open("/work/isolation-write-check", "w") as handle:
        handle.write("ok")
    os.unlink("/work/isolation-write-check")
    print("PASS: tmpfs work directory is writable")


def check_runaway_timeout() -> None:
    started = time.monotonic()
    result = run_cli(
        ["--tool", "bash", "--timeout", "1", "--", "-c", "while true; do :; done"],
        timeout=8.0,
    )
    elapsed = time.monotonic() - started
    if not result["timed_out"]:
        raise AssertionError("runaway loop was not marked timed_out")
    if elapsed > 3.5:
        raise AssertionError("runaway loop was not killed promptly: %.2fs" % elapsed)
    print("PASS: runaway loop killed within timeout plus 2 seconds (%.2fs)" % elapsed)


def check_output_cap() -> None:
    cap = 1024 * 1024
    result = run_cli(
        ["--tool", "yes", "--timeout", "5", "--output-cap", str(cap)],
        timeout=10.0,
    )
    if not result["truncated"]:
        raise AssertionError("yes output was not marked truncated")
    decoded = base64.b64decode(result["stdout_b64"])
    if len(decoded) > cap:
        raise AssertionError("output exceeded cap: %d > %d" % (len(decoded), cap))
    print("PASS: yes hits the output cap with truncated=true")


def check_environment_scrubbed() -> None:
    result = run_cli(["--tool", "env"])
    output = base64.b64decode(result["stdout_b64"]).decode("utf-8", "replace")
    keys = {}
    for line in output.splitlines():
        if "=" in line:
            key, value = line.split("=", 1)
            keys[key] = value
    if keys.get("LC_ALL") != "C" or keys.get("TZ") != "UTC" or keys.get("HOME") != "/work":
        raise AssertionError("expected fixed environment missing: %r" % keys)
    if keys.get("PATH") != "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin":
        raise AssertionError("unexpected PATH: %r" % keys.get("PATH"))
    for forbidden in ("AGENTROUTER_API_KEY", "GH_TOKEN", "OPENAI_API_KEY", "HOSTNAME"):
        if forbidden in keys:
            raise AssertionError("sensitive or host variable leaked: %s" % forbidden)
    print("PASS: environment is scrubbed")


def main() -> int:
    checks = [
        check_network_blocked,
        check_writes,
        check_host_paths_invisible,
        check_tmpfs_writable,
        check_runaway_timeout,
        check_output_cap,
        check_environment_scrubbed,
    ]
    failures = []
    for check in checks:
        try:
            check()
        except Exception as error:  # noqa: BLE001 - report every failed check.
            failures.append("%s: %s" % (check.__name__, error))
            print("FAIL: %s: %s" % (check.__name__, error))
    print("isolation checks: %d" % len(checks))
    print("isolation passed: %d" % (len(checks) - len(failures)))
    print("isolation failed: %d" % len(failures))
    return 0 if not failures else 1


if __name__ == "__main__":
    sys.exit(main())
