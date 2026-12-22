#!/usr/bin/env python3
"""Deterministic corpus model shared by prepare, finalize, and verify.

This module is imported inside the pinned T01 oracle container only. It
turns the hand-authored specifications into fixture files and oracle jobs.
No expected output is generated here; every expected output comes from the
pinned tools in the T01 image.
"""

from __future__ import annotations

import hashlib
import json
import re
from pathlib import Path

import awk_specs
import grading_specs
import shell_specs
import utility_specs

REQUIRED_GREP_OPTIONS = [
    "-E", "-F", "-G", "-e", "-f", "-i", "-v", "-c", "-n", "-o", "-w",
    "-x", "-l", "-L", "-q", "-s", "-H", "-h", "-r", "-m", "-A", "-B", "-C",
]

AWK_INT_GROUPS = ["A", "B", "C", "D", "E", "F", "G"]


def source_dir() -> Path:
    return Path("/source")


def load_normalization(source: Path | None = None) -> dict:
    source = source or source_dir()
    return json.loads((source / "normalization.json").read_text(encoding="utf-8"))


def fixture_files() -> dict[str, bytes]:
    """Return relative fixture path -> bytes, sorted by path."""
    files: dict[str, bytes] = {}
    for rel_path, content in utility_specs.FIXTURES.items():
        files[rel_path] = content.encode("utf-8")
    for challenge in grading_specs.CHALLENGES:
        challenge_id = challenge["id"]
        for variant in ("visible", "hidden"):
            for name, content in challenge["fixtures"][variant].items():
                rel = f"grading/{challenge_id}/{variant}/{name}"
                files[rel] = content.encode("utf-8")
    return {key: files[key] for key in sorted(files)}


def _safe_name(value: str) -> str:
    return re.sub(r"[^A-Za-z0-9_.-]+", "_", value).strip("_")


def build_jobs() -> list[dict]:
    """Build the deterministic oracle job list."""
    jobs: list[dict] = []

    def add(job_id: str, tool: str, args: list[str], *, stdin_text=None, fixture_dir=None, timeout=10.0):
        job = {
            "id": job_id,
            "tool": tool,
            "args": list(args),
            "timeout": timeout,
        }
        if stdin_text is not None:
            job["stdin_text"] = stdin_text
        if fixture_dir is not None:
            job["fixture_dir"] = fixture_dir
        jobs.append(job)

    for case in shell_specs.conformance_cases():
        for shell in ("dash", "bash"):
            add(
                f"shell:{case['id']}:{shell}",
                shell,
                ["-c", case["code"]],
                stdin_text=case.get("stdin"),
            )

    for case in shell_specs.bash_extras_cases():
        add(
            f"bash:{case['id']}",
            "bash",
            ["-c", case["code"]],
            stdin_text=case.get("stdin"),
        )

    for case in utility_specs.utility_cases():
        add(
            f"util:{case['id']}",
            case["tool"],
            case["args"],
            stdin_text=case.get("stdin"),
            fixture_dir=case.get("fixture_dir"),
        )

    for case in awk_specs.awk_cases():
        for oracle in ("gawk", "onetrue-awk"):
            add(
                f"awk:{case['id']}:{oracle}",
                oracle,
                case["args"],
                stdin_text=case.get("stdin"),
                fixture_dir=case.get("fixture_dir"),
            )

    for challenge in grading_specs.CHALLENGES:
        challenge_id = challenge["id"]
        solutions = list(challenge["reference_solutions"]) + list(challenge["valid_alternatives"])
        for variant in ("visible", "hidden"):
            fixture_dir = f"/fixtures/grading/{challenge_id}/{variant}"
            for solution in solutions:
                add(
                    f"grading:{challenge_id}:{variant}:{solution['id']}",
                    "bash",
                    ["-c", solution["command"]],
                    fixture_dir=fixture_dir,
                )

    return jobs


def stdin_filename(job_id: str) -> str:
    return f"stdin/{_safe_name(job_id)}.txt"


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def dumps_json(payload) -> str:
    return json.dumps(payload, indent=2, sort_keys=True, ensure_ascii=False) + "\n"
