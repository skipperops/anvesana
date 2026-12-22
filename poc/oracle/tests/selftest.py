#!/usr/bin/env python3
"""Hand-authored smoke cases for the T01 oracle container.

Every expected result below is written by hand for an unambiguous case. The
runner is invoked through its CLI so the test also covers the JSON contract.
"""

from __future__ import annotations

import base64
import json
import os
import subprocess
import sys
import tempfile

RUNNER = "/opt/oracle/oracle_run.py"
WORKDIR = "/work"


def run(tool: str, args: list[str], stdin_data: bytes | None = None, timeout: float = 10.0) -> dict:
    stdin_path = None
    if stdin_data is not None:
        handle = tempfile.NamedTemporaryFile(dir=WORKDIR, prefix="selftest-in-", delete=False)
        try:
            handle.write(stdin_data)
            handle.close()
            stdin_path = handle.name
        except Exception:
            handle.close()
            os.unlink(handle.name)
            raise

    command = [sys.executable, RUNNER, "--tool", tool, "--timeout", str(timeout)]
    if stdin_path:
        command += ["--stdin", stdin_path]
    command += ["--"] + args

    try:
        completed = subprocess.run(
            command,
            capture_output=True,
            text=True,
            timeout=timeout + 5,
            check=False,
        )
    finally:
        if stdin_path:
            os.unlink(stdin_path)

    if completed.returncode != 0:
        raise AssertionError(
            "runner failed (%s): %s" % (completed.returncode, completed.stdout or completed.stderr)
        )
    return json.loads(completed.stdout)


CASES = [
    # dash (5)
    ("dash", ["-c", "echo hi"], None, b"hi\n", 0),
    ("dash", ["-c", "printf '%s\\n' alpha beta"], None, b"alpha\nbeta\n", 0),
    ("dash", ["-c", "echo $((2+3))"], None, b"5\n", 0),
    ("dash", ["-c", "for x in a b; do echo \"$x\"; done"], None, b"a\nb\n", 0),
    ("dash", ["-c", "read x; echo \"$x\""], b"line\n", b"line\n", 0),

    # bash (5)
    ("bash", ["-c", "echo hi"], None, b"hi\n", 0),
    ("bash", ["-c", "printf '%s\\n' alpha beta"], None, b"alpha\nbeta\n", 0),
    ("bash", ["-c", "echo $((2+3))"], None, b"5\n", 0),
    ("bash", ["-c", "for x in a b; do echo \"$x\"; done"], None, b"a\nb\n", 0),
    ("bash", ["-c", "[[ -n x ]] && echo yes"], None, b"yes\n", 0),

    # coreutils (5)
    ("echo", ["hello"], None, b"hello\n", 0),
    ("printf", ["%s\\n", "a", "b"], None, b"a\nb\n", 0),
    ("wc", ["-l"], b"a\nb\n", b"2\n", 0),
    ("cat", [], b"x\n", b"x\n", 0),
    ("seq", ["1", "3"], None, b"1\n2\n3\n", 0),

    # grep (6; includes a non-match exit status)
    ("grep", ["foo"], b"foo\nbar\n", b"foo\n", 0),
    ("grep", ["-v", "foo"], b"foo\nbar\n", b"bar\n", 0),
    ("grep", ["-E", "foo|bar"], b"foo\nbar\nbaz\n", b"foo\nbar\n", 0),
    ("grep", ["-c", "foo"], b"foo\nbar\n", b"1\n", 0),
    ("grep", ["-n", "bar"], b"foo\nbar\n", b"2:bar\n", 0),
    ("grep", ["zzz"], b"foo\nbar\n", b"", 1),

    # sed (5)
    ("sed", ["s/a/b/"], b"a\n", b"b\n", 0),
    ("sed", ["-n", "2p"], b"a\nb\n", b"b\n", 0),
    ("sed", ["1d"], b"a\nb\n", b"b\n", 0),
    ("sed", ["s/[0-9]/X/g"], b"a1b2\n", b"aXbX\n", 0),
    ("sed", ["-e", "s/a/A/", "-e", "s/b/B/"], b"ab\n", b"AB\n", 0),

    # findutils (5)
    ("find", ["/fixtures", "-maxdepth", "1", "-name", "*.txt", "-print"], None, b"/fixtures/sample.txt\n", 0),
    ("find", ["/fixtures", "-maxdepth", "1", "-type", "f", "-printf", "%f\\n"], None, b"sample.txt\n", 0),
    ("xargs", ["echo"], b"a b\n", b"a b\n", 0),
    ("xargs", ["-n1", "echo"], b"a b\n", b"a\nb\n", 0),
    ("find", ["/fixtures", "-maxdepth", "1", "-type", "d", "-print"], None, b"/fixtures\n", 0),

    # gawk (5)
    ("gawk", ["{print $1}"], b"alpha 1\nbeta 2\n", b"alpha\nbeta\n", 0),
    ("gawk", ["-F,", "{print $2}"], b"a,b\nc,d\n", b"b\nd\n", 0),
    ("gawk", ["BEGIN{print 2+3}"], None, b"5\n", 0),
    ("gawk", ["{sum+=$1} END{print sum}"], b"1\n2\n3\n", b"6\n", 0),
    ("gawk", ["NR==2{print $0}"], b"a\nb\nc\n", b"b\n", 0),

    # onetrue-awk (5)
    ("onetrue-awk", ["{print $1}"], b"alpha 1\nbeta 2\n", b"alpha\nbeta\n", 0),
    ("onetrue-awk", ["-F,", "{print $2}"], b"a,b\nc,d\n", b"b\nd\n", 0),
    ("onetrue-awk", ["BEGIN{print 2+3}"], None, b"5\n", 0),
    ("onetrue-awk", ["{sum+=$1} END{print sum}"], b"1\n2\n3\n", b"6\n", 0),
    ("onetrue-awk", ["NR==2{print $0}"], b"a\nb\nc\n", b"b\n", 0),
]


def check_versions() -> None:
    completed = subprocess.run(
        [sys.executable, RUNNER, "--versions"],
        capture_output=True,
        text=True,
        timeout=30,
        check=False,
    )
    if completed.returncode != 0:
        raise AssertionError("versions command failed: %s" % (completed.stderr or completed.stdout))
    manifest = json.loads(completed.stdout)
    expected = {"dash", "bash", "coreutils", "grep", "sed", "findutils", "gawk", "onetrue-awk"}
    missing = expected - set(manifest["tools"])
    if missing:
        raise AssertionError("missing tools in manifest: %s" % sorted(missing))

    gawk = manifest["tools"]["gawk"]
    onetrue = manifest["tools"]["onetrue-awk"]
    if gawk["package"] == onetrue["package"]:
        raise AssertionError("gawk and onetrue-awk resolve to the same package")
    if gawk["sha256"] == onetrue["sha256"]:
        raise AssertionError("gawk and onetrue-awk binaries are identical")
    if "GNU Awk" not in gawk["version_output"]:
        raise AssertionError("unexpected gawk version output: %r" % gawk["version_output"])
    if "awk version" not in onetrue["version_output"]:
        raise AssertionError("unexpected onetrue-awk version output: %r" % onetrue["version_output"])


def check_behavioral_difference() -> None:
    # GNU awk implements the gensub extension; the original BWK awk does not.
    # This is a documented behavioral difference, not just a version string.
    program = 'BEGIN { print gensub(/a/, "b", "g", "aa") }'
    gawk_result = run("gawk", [program])
    onetrue_result = run("onetrue-awk", [program])
    if gawk_result["exit_status"] != 0:
        raise AssertionError(
            "gawk gensub failed: %r"
            % base64.b64decode(gawk_result["stderr_b64"])
        )
    if base64.b64decode(gawk_result["stdout_b64"]) != b"bb\n":
        raise AssertionError(
            "gawk gensub output was %r"
            % base64.b64decode(gawk_result["stdout_b64"])
        )
    if onetrue_result["exit_status"] == 0:
        raise AssertionError("onetrue-awk unexpectedly accepted gensub")


def main() -> int:
    check_versions()
    check_behavioral_difference()
    failures = []
    for tool, args, stdin_data, expected_stdout, expected_exit in CASES:
        try:
            result = run(tool, args, stdin_data)
            actual_stdout = base64.b64decode(result["stdout_b64"])
            if result["timed_out"]:
                raise AssertionError("unexpected timeout")
            if result["truncated"]:
                raise AssertionError("unexpected truncation")
            if result["exit_status"] != expected_exit:
                raise AssertionError(
                    "exit status %r != %r; stderr=%r"
                    % (result["exit_status"], expected_exit, base64.b64decode(result["stderr_b64"]))
                )
            if actual_stdout != expected_stdout:
                raise AssertionError("stdout %r != %r" % (actual_stdout, expected_stdout))
        except Exception as error:  # noqa: BLE001 - report every failing case.
            failures.append("%s %r: %s" % (tool, args, error))

    print("selftest cases: %d" % len(CASES))
    print("selftest passed: %d" % (len(CASES) - len(failures)))
    print("selftest failed: %d" % len(failures))
    for failure in failures:
        print("FAIL: " + failure)
    return 0 if not failures else 1


if __name__ == "__main__":
    sys.exit(main())
