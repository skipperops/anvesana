#!/usr/bin/env python3
"""Fixed normalization rules for Anvesana Phase 2 P0 corpora.

Rules are defined once in normalization.json. The exact profile is used for
oracle conformance catalogs; the grading profile is used for challenge
outcomes and can opt into per-challenge tie-order or numeric tolerance.
"""

from __future__ import annotations

import json
import math
from pathlib import Path
from typing import Any

RULES_PATH = Path(__file__).resolve().parent / "normalization.json"


def load_rules(path: Path = RULES_PATH) -> dict[str, Any]:
    return json.loads(path.read_text(encoding="utf-8"))


def _normalize_lines(data: bytes, line_order: str) -> bytes:
    text = data.decode("utf-8", errors="replace")
    text = text.replace("\r\n", "\n").replace("\r", "\n")
    lines = [line.rstrip(" \t") for line in text.split("\n")]
    while lines and lines[-1] == "":
        lines.pop()
    if line_order == "sorted":
        lines.sort()
    elif line_order == "numeric_ascending":
        def key(line: str):
            try:
                return (0, float(line), line)
            except ValueError:
                return (1, 0.0, line)

        lines.sort(key=key)
    elif line_order != "preserve":
        raise ValueError(f"unsupported line order policy: {line_order!r}")
    if not lines:
        return b""
    return ("\n".join(lines) + "\n").encode("utf-8")


def normalize_output(
    data: bytes,
    profile: str = "exact",
    rules: dict[str, Any] | None = None,
    line_order: str | None = None,
    numeric_tolerance: float | None = None,
) -> bytes:
    rules = rules or load_rules()
    if profile == "exact":
        return data
    if profile != "grading":
        raise ValueError(f"unsupported profile: {profile!r}")
    profile_rules = rules["profiles"]["grading"]
    order = line_order if line_order is not None else profile_rules["line_order"]
    return _normalize_lines(data, order)


def outputs_match(
    expected: bytes,
    actual: bytes,
    profile: str = "exact",
    line_order: str | None = None,
    numeric_tolerance: float | None = None,
    rules: dict[str, Any] | None = None,
) -> bool:
    rules = rules or load_rules()
    if profile == "exact":
        return expected == actual
    expected_n = normalize_output(expected, profile, rules, line_order, numeric_tolerance)
    actual_n = normalize_output(actual, profile, rules, line_order, numeric_tolerance)
    tolerance = numeric_tolerance
    if tolerance is None:
        tolerance = float(rules["profiles"]["grading"]["numeric_tolerance"])
    if tolerance > 0:
        try:
            left = float(expected_n.decode("ascii").strip())
            right = float(actual_n.decode("ascii").strip())
        except (UnicodeDecodeError, ValueError):
            return expected_n == actual_n
        return math.isclose(left, right, rel_tol=0.0, abs_tol=tolerance)
    return expected_n == actual_n
