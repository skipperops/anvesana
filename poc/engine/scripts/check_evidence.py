#!/usr/bin/env python3
"""Assert the deterministic engine evidence counts produced in CI / close-out.

Usage: python3 poc/engine/scripts/check_evidence.py <evidence-dir>

The AWK awk-rs result is expected to remain at its recorded 244/294 baseline
(failures are itemized, not hidden); eawk must pass every gate. Pipeline S-B1..S-B10
evidence is produced by pipeline_suite.py in the Docker-backed CI job (using fresh
Chromium/Firefox browser evidence from the browser job) and committed under
docs/evidence/raw/; this fast check covers the core engine suites.
"""
from __future__ import annotations
import json
import sys
from pathlib import Path

checks = []

def load(d: Path, name: str):
    return json.loads((d / name).read_text())

def check(label: str, cond: bool, detail=""):
    checks.append((label, bool(cond), detail))

def main() -> int:
    if len(sys.argv) != 2:
        print("usage: check_evidence.py <evidence-dir>", file=sys.stderr)
        return 2
    d = Path(sys.argv[1])

    shell = load(d, "shell.json")
    check("shell 288/288", shell["passed"] == shell["total"] == 288, shell["passed"])
    extras = load(d, "bash-extras.json")
    check("bash extras 84/84", extras["passed"] == extras["total"] == 84, extras["passed"])
    utils = load(d, "utilities.json")
    check("utilities 349/349", utils["passed"] == utils["total"] == 349, utils["passed"])
    check("utilities 28 tools all 100%", len(utils["per_tool"]) == 28 and all(v["rate"] == 1.0 for v in utils["per_tool"].values()), len(utils["per_tool"]))

    eawk = load(d, "awk-eawk.json")
    check("eawk 294/294", eawk["passed"] == eawk["total"] == 294 and not eawk["failures"], eawk["passed"])
    awkrs = load(d, "awk-awkrs.json")
    check("awk-rs baseline 244/294 (recorded failure)", awkrs["passed"] == 244 and awkrs["total"] == 294 and len(awkrs["failures"]) == 50, awkrs["passed"])

    grading = load(d, "grading.json")
    s = grading["summary"]
    check("grading REF/VA/KIA/PAA 100%", all(s[k]["rate"] == 1.0 for k in ("REF", "VA", "KIA", "PAA")) and s["workspaceUnchanged"] is True, s)

    vfs = load(d, "vfs.json")
    check("vfs 88/88 + probes 11/11", vfs["passed"] == vfs["total"] == 88 and vfs["isolationPassed"] == vfs["isolationTotal"] == 11, f"{vfs['passed']}/{vfs['total']} probes {vfs['isolationPassed']}/{vfs['isolationTotal']}")

    limits = load(d, "limits.json")
    check("limits 10/10 contained", limits["containedAndRestored"] == limits["total"] == 10, limits["containedAndRestored"])

    cancel = load(d, "cancel.json")
    cancel_results = cancel.get("results", [])
    check(
        "cooperative cancel 4/4 status 124 usable",
        len(cancel_results) == 4
        and all(
            r.get("cooperativeCancelled") is True
            and r.get("exitStatus") == 124
            and r.get("limitHit") is True
            and r.get("sessionUsableAfter") is True
            for r in cancel_results
        ),
        cancel_results,
    )

    identity = load(d, "identity.json")
    check("identity 100 runs unchanged", identity["challengeRuns"] == 100 and identity["validateRuns"] == 100 and identity["validatePassed"] == 100 and identity["workspaceByteIdentical"] is True and identity["sameCommandResultInAllModes"] is True, identity.get("workspaceHashBefore"))

    parse_only = load(d, "parse-only.json")
    check("parse-only 10/10 no mutation", parse_only["passed"] == parse_only["total"] == 10 and parse_only["vfsHashUnchanged"] is True, f"{parse_only['passed']}/{parse_only['total']}")

    node = load(d, "node-smoke.json")
    check("TA Node smoke 22/22", node["passed"] == node["total"] == 22, node["passed"])
    tb = load(d, "tb-node-smoke.json")
    check("TB Node WASI smoke 19/19", tb["passed"] == tb["total"] == 19, tb["passed"])
    persist = load(d, "persistence-node.json")
    check("persistence Node 31/31", persist["passed"] == persist["total"] == 31, persist["passed"])

    modeid = load(d, "mode-identity.json")
    check("same manifest in all modes", modeid["sameManifestInAllModes"] is True and all(r["artifactUnchanged"] and r["parseOk"] for r in modeid["runs"]), modeid.get("manifestSha256"))

    ta_inspect = load(d, "wasm-inspect-ta.json")
    check("TA zero imports + isolation", ta_inspect["imports"] == [] and ta_inspect["isolationPass"] is True, ta_inspect.get("isolationPass"))

    ta_manifest = load(d, "artifact-manifest-ta.json")
    tb_manifest = load(d, "artifact-manifest-tb.json")
    for label, man in (("TA", ta_manifest), ("TB", tb_manifest)):
        names = [f["path"] for f in man["files"]]
        check(f"{label} manifest deterministic files", names == sorted(names) and len(names) == 3, names)

    failed = 0
    for label, ok, detail in checks:
        print(f"{'PASS' if ok else 'FAIL'} {label}" + ("" if ok else f" :: {detail!r}"))
        if not ok:
            failed += 1
    print(f"{len(checks) - failed}/{len(checks)} evidence checks passed")
    return 1 if failed else 0

if __name__ == "__main__":
    raise SystemExit(main())
