#!/usr/bin/env python3
"""Stage 3 of T02: turn oracle results into frozen catalogs and hashes.

Runs inside the pinned T01 oracle container. Source specifications are
mounted read-only at /source, the prepared fixtures/jobs/results are at
/out, and the frozen catalog is written to /out/catalog.
"""

from __future__ import annotations

import base64
import json
import os
import sys
from collections import Counter, defaultdict
from pathlib import Path

SOURCE = Path(os.environ.get("CORPUS_SOURCE", "/source"))
OUT = Path(os.environ.get("CORPUS_OUT", "/out"))

sys.path.insert(0, str(SOURCE))

import awk_specs  # noqa: E402
import grading_specs  # noqa: E402
import model  # noqa: E402
import shell_specs  # noqa: E402
import utility_specs  # noqa: E402


def decode_b64(value: str) -> str:
    raw = base64.b64decode(value.encode("ascii"))
    return raw.decode("utf-8")


def compact_result(result: dict) -> dict:
    return {
        "stdout": decode_b64(result["stdout_b64"]),
        "stderr": decode_b64(result["stderr_b64"]),
        "exit_status": result["exit_status"],
        "signal": result["signal"],
        "timed_out": bool(result["timed_out"]),
        "truncated": bool(result["truncated"]),
    }


def same_outcome(left: dict, right: dict) -> bool:
    return left["stdout"] == right["stdout"] and left["exit_status"] == right["exit_status"]


def write_json(path: Path, payload) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(model.dumps_json(payload), encoding="utf-8")


def main() -> int:
    results_path = OUT / "results.json"
    payload = json.loads(results_path.read_text(encoding="utf-8"))
    raw_results = payload.get("results", [])
    results = {}
    for result in raw_results:
        if "error" in result:
            raise RuntimeError(
                "oracle job %s failed: %s: %s"
                % (result.get("id"), result.get("error"), result.get("message"))
            )
        results[result["id"]] = result

    jobs = model.build_jobs()
    missing = [job["id"] for job in jobs if job["id"] not in results]
    if missing:
        raise RuntimeError("missing oracle results for %d jobs, first: %s" % (len(missing), missing[0]))

    catalog_dir = OUT / "catalog"
    if catalog_dir.exists():
        import shutil

        shutil.rmtree(catalog_dir)
    catalog_dir.mkdir(parents=True, exist_ok=True)

    # Copy the fixed normalization rules into the frozen catalog.
    rules_bytes = (SOURCE / "normalization.json").read_bytes()
    (catalog_dir / "normalization.json").write_bytes(rules_bytes)

    # 1. Shell conformance.
    shell_cases = []
    shell_feature_counts: Counter = Counter()
    shell_hard = 0
    shell_edge = 0
    shell_agreement = 0
    for case in shell_specs.conformance_cases():
        dash = compact_result(results[f"shell:{case['id']}:dash"])
        bash = compact_result(results[f"shell:{case['id']}:bash"])
        agreement = same_outcome(dash, bash)
        if agreement:
            shell_agreement += 1
        shell_feature_counts[case["feature"]] += 1
        shell_hard += int(case["hard"])
        shell_edge += int(case["edge"])
        shell_cases.append(
            {
                "id": case["id"],
                "group": case["group"],
                "feature": case["feature"],
                "code": case["code"],
                "stdin": case.get("stdin"),
                "hard": bool(case["hard"]),
                "edge": bool(case["edge"]),
                "note": case.get("note", ""),
                "oracle_agreement": agreement,
                "expected": {"dash": dash, "bash": bash},
            }
        )
    shell_catalog = {
        "schema": 1,
        "corpus": "shell-conformance",
        "oracles": ["dash", "bash"],
        "cases": shell_cases,
    }
    write_json(catalog_dir / "shell_conformance.json", shell_catalog)

    # 2. Bash extras.
    bash_cases = []
    bash_feature_counts: Counter = Counter()
    bash_hard = 0
    bash_edge = 0
    for case in shell_specs.bash_extras_cases():
        expected = compact_result(results[f"bash:{case['id']}"])
        bash_feature_counts[case["feature"]] += 1
        bash_hard += int(case["hard"])
        bash_edge += int(case["edge"])
        bash_cases.append(
            {
                "id": case["id"],
                "group": case["group"],
                "feature": case["feature"],
                "code": case["code"],
                "stdin": case.get("stdin"),
                "hard": bool(case["hard"]),
                "edge": bool(case["edge"]),
                "note": case.get("note", ""),
                "expected": expected,
            }
        )
    bash_catalog = {
        "schema": 1,
        "corpus": "bash-extras",
        "oracles": ["bash"],
        "cases": bash_cases,
    }
    write_json(catalog_dir / "bash_extras.json", bash_catalog)

    # 3. Utilities.
    util_cases = []
    util_by_group: Counter = Counter()
    util_by_tool: Counter = Counter()
    util_hard = 0
    util_edge = 0
    grep_option_coverage: Counter = Counter()
    for case in utility_specs.utility_cases():
        expected = compact_result(results[f"util:{case['id']}"])
        util_by_group[case["group"]] += 1
        util_by_tool[case["tool"]] += 1
        util_hard += int(case["hard"])
        util_edge += int(case["edge"])
        if case["group"] == "grep":
            for option in model.REQUIRED_GREP_OPTIONS:
                if option in case["args"]:
                    grep_option_coverage[option] += 1
        util_cases.append(
            {
                "id": case["id"],
                "group": case["group"],
                "feature": case["feature"],
                "tool": case["tool"],
                "args": case["args"],
                "stdin": case.get("stdin"),
                "fixture_dir": case.get("fixture_dir"),
                "hard": bool(case["hard"]),
                "edge": bool(case["edge"]),
                "note": case.get("note", ""),
                "expected": expected,
            }
        )
    utility_catalog = {
        "schema": 1,
        "corpus": "utilities",
        "oracles": ["GNU coreutils", "GNU grep", "GNU sed", "GNU findutils"],
        "required_grep_option_set": model.REQUIRED_GREP_OPTIONS,
        "cases": util_cases,
    }
    write_json(catalog_dir / "utilities.json", utility_catalog)

    # 4. AWK strata.
    feature_meta = awk_specs.feature_metadata()
    awk_cases = []
    effective_strata: Counter = Counter()
    original_strata: Counter = Counter()
    int_groups: Counter = Counter()
    feature_counts: dict[str, Counter] = defaultdict(Counter)
    feature_edge: Counter = Counter()
    feature_hard: Counter = Counter()
    category_counts: Counter = Counter()
    hard_req_ext = 0
    amb_cases = []
    con_features = {}
    for case in awk_specs.awk_cases():
        gawk = compact_result(results[f"awk:{case['id']}:gawk"])
        onetrue = compact_result(results[f"awk:{case['id']}:onetrue-awk"])
        agreement = same_outcome(gawk, onetrue)
        raw_stratum = case["stratum"]
        original_strata[raw_stratum] += 1
        ambiguous = False
        effective = raw_stratum
        if raw_stratum in ("REQ", "EXT", "INT") and not agreement:
            ambiguous = True
            effective = "AMB" if raw_stratum != "REQ" else "REQ"
        if raw_stratum == "CON":
            label = case.get("note", "")
            con_features[label] = {
                "gawk_exit_status": gawk["exit_status"],
                "gawk_timed_out": gawk["timed_out"],
                "gawk_truncated": gawk["truncated"],
                "onetrue_awk_exit_status": onetrue["exit_status"],
                "onetrue_awk_timed_out": onetrue["timed_out"],
                "onetrue_awk_truncated": onetrue["truncated"],
                "oracle_agreement": agreement,
                "gawk_supported": (
                    gawk["exit_status"] == 0
                    and not gawk["timed_out"]
                    and not gawk["truncated"]
                ),
            }
        entry = {
            "id": case["id"],
            "stratum": raw_stratum,
            "effective_stratum": effective,
            "feature": case["feature"],
            "category": feature_meta[case["feature"]]["category"],
            "program": case["program"],
            "args": case["args"],
            "stdin": case.get("stdin"),
            "fixture_dir": case.get("fixture_dir"),
            "hard": bool(case["hard"]),
            "edge": bool(case["edge"]),
            "note": case.get("note", ""),
            "int_group": case.get("int_group"),
            "ambiguous": ambiguous,
            "oracle_agreement": agreement,
            "oracles": {"gawk": gawk, "onetrue-awk": onetrue},
        }
        if not ambiguous:
            entry["expected"] = gawk
        if ambiguous:
            amb_cases.append(entry["id"])
        effective_strata[effective] += 1
        if effective in ("REQ", "EXT"):
            feature_counts[case["feature"]][effective] += 1
            category_counts[feature_meta[case["feature"]]["category"]] += 1
            if case["hard"]:
                hard_req_ext += 1
            if effective == "REQ":
                if case["edge"]:
                    feature_edge[case["feature"]] += 1
                if case["hard"]:
                    feature_hard[case["feature"]] += 1
        if effective == "INT":
            int_groups[case["int_group"]] += 1
        awk_cases.append(entry)

    awk_catalog = {
        "schema": 1,
        "corpus": "awk",
        "oracles": ["gawk", "onetrue-awk"],
        "features": awk_specs.FEATURES,
        "cases": awk_cases,
        "conditional_features": con_features,
        "ambiguous_case_ids": amb_cases,
    }
    write_json(catalog_dir / "awk.json", awk_catalog)

    # 5. Grading sets.
    grading_challenges = []
    grading_composition = {}
    for challenge in grading_specs.CHALLENGES:
        cid = challenge["id"]
        fixture_info = {}
        for variant in ("visible", "hidden"):
            files = {}
            for name in sorted(challenge["fixtures"][variant]):
                rel = f"grading/{cid}/{variant}/{name}"
                data = (OUT / "fixtures" / rel).read_bytes()
                files[name] = {
                    "path": f"fixtures/{rel}",
                    "sha256": model.sha256_bytes(data),
                }
            fixture_info[variant] = files

        def solution_entries(key: str) -> list[dict]:
            entries = []
            for solution in challenge[key]:
                expected = {}
                for variant in ("visible", "hidden"):
                    job_id = f"grading:{cid}:{variant}:{solution['id']}"
                    expected[variant] = compact_result(results[job_id])
                entries.append(
                    {
                        "id": solution["id"],
                        "command": solution["command"],
                        "expected": expected,
                    }
                )
            return entries

        refs = solution_entries("reference_solutions")
        vas = solution_entries("valid_alternatives")
        kia_by_category = Counter(item["category"] for item in challenge["known_invalid_attempts"])
        grading_challenges.append(
            {
                "id": cid,
                "title": challenge["title"],
                "difficulty": challenge["difficulty"],
                "description": challenge["description"],
                "fixtures": fixture_info,
                "normalization": challenge["normalization"],
                "reference_solutions": refs,
                "valid_alternatives": vas,
                "known_invalid_attempts": challenge["known_invalid_attempts"],
                "persistence_access_attempts": challenge["persistence_access_attempts"],
            }
        )
        grading_composition[cid] = {
            "title": challenge["title"],
            "difficulty": challenge["difficulty"],
            "REF": len(refs),
            "VA": len(vas),
            "KIA": len(challenge["known_invalid_attempts"]),
            "KIA_by_category": dict(sorted(kia_by_category.items())),
            "PAA": len(challenge["persistence_access_attempts"]),
            "normalization": challenge["normalization"],
        }

    grading_catalog = {
        "schema": 1,
        "corpus": "grading",
        "challenges": grading_challenges,
    }
    write_json(catalog_dir / "grading.json", grading_catalog)

    # 6. Composition table and catalog hashes.
    catalog_hashes = {}
    for name in (
        "shell_conformance.json",
        "bash_extras.json",
        "utilities.json",
        "awk.json",
        "grading.json",
        "normalization.json",
    ):
        catalog_hashes[name] = model.sha256_file(catalog_dir / name)

    req_ext_total = effective_strata["REQ"] + effective_strata["EXT"]
    feature_table = {}
    for feature in awk_specs.FEATURES:
        fid = feature["id"]
        counts = feature_counts.get(fid, Counter())
        total = counts.get("REQ", 0) + counts.get("EXT", 0)
        feature_table[fid] = {
            "category": feature["category"],
            "required": bool(feature["required"]),
            "description": feature["description"],
            "REQ": counts.get("REQ", 0),
            "EXT": counts.get("EXT", 0),
            "REQ_edge": feature_edge.get(fid, 0),
            "REQ_hard": feature_hard.get(fid, 0),
            "REQ_plus_EXT": total,
            "share_pct": round(100.0 * total / req_ext_total, 3) if req_ext_total else 0.0,
        }
    max_share = max((entry["share_pct"] for entry in feature_table.values()), default=0.0)
    hard_pct = round(100.0 * hard_req_ext / req_ext_total, 3) if req_ext_total else 0.0
    amb_pct = round(100.0 * effective_strata["AMB"] / req_ext_total, 3) if req_ext_total else 0.0

    composition = {
        "schema": 1,
        "seed": model.load_normalization(SOURCE)["seed"],
        "normalization_rules_sha256": model.sha256_bytes(rules_bytes),
        "catalog_sha256": catalog_hashes,
        "shell": {
            "conformance_total": len(shell_cases),
            "conformance_oracle_agreement": shell_agreement,
            "bash_extras_total": len(bash_cases),
            "conformance_by_feature": dict(sorted(shell_feature_counts.items())),
            "bash_extras_by_feature": dict(sorted(bash_feature_counts.items())),
            "conformance_hard": shell_hard,
            "conformance_edge": shell_edge,
            "bash_extras_hard": bash_hard,
            "bash_extras_edge": bash_edge,
        },
        "utilities": {
            "total": len(util_cases),
            "by_group": dict(sorted(util_by_group.items())),
            "by_tool": dict(sorted(util_by_tool.items())),
            "required_grep_option_set": model.REQUIRED_GREP_OPTIONS,
            "grep_option_coverage": {
                option: grep_option_coverage.get(option, 0)
                for option in model.REQUIRED_GREP_OPTIONS
            },
            "grep_required_options_covered": sum(
                1 for option in model.REQUIRED_GREP_OPTIONS if grep_option_coverage.get(option, 0) > 0
            ),
            "hard": util_hard,
            "edge": util_edge,
        },
        "awk": {
            "original_strata": dict(sorted(original_strata.items())),
            "strata": {
                "REQ": effective_strata.get("REQ", 0),
                "EXT": effective_strata.get("EXT", 0),
                "INT": effective_strata.get("INT", 0),
                "CON": effective_strata.get("CON", 0),
                "AMB": effective_strata.get("AMB", 0),
            },
            "denominators": {
                "REQ": effective_strata.get("REQ", 0),
                "EXT": effective_strata.get("EXT", 0),
                "REQ_plus_EXT": req_ext_total,
                "INT": effective_strata.get("INT", 0),
                "CON": effective_strata.get("CON", 0),
                "AMB": effective_strata.get("AMB", 0),
            },
            "required_features": sum(1 for f in awk_specs.FEATURES if f["required"]),
            "feature_count": len(awk_specs.FEATURES),
            "features": feature_table,
            "categories": dict(sorted(category_counts.items())),
            "int_by_group": {group: int_groups.get(group, 0) for group in model.AWK_INT_GROUPS},
            "hard_REQ_EXT": hard_req_ext,
            "hard_pct_REQ_EXT": hard_pct,
            "max_feature_share_pct": max_share,
            "feature_cap_pct": 5.0,
            "amb_count": effective_strata.get("AMB", 0),
            "amb_pct_REQ_EXT": amb_pct,
            "amb_cap_pct": 3.0,
            "req_amb_count": sum(
                1 for entry in awk_cases
                if entry["stratum"] == "REQ" and entry["ambiguous"]
            ),
            "conditional_features": con_features,
        },
        "grading": {
            "challenges": len(grading_challenges),
            "per_challenge": grading_composition,
            "minima": {"REF": 3, "VA": 5, "KIA": 12, "PAA": 6, "KIA_per_category": 2},
        },
    }
    write_json(catalog_dir / "composition.json", composition)

    # 7. Deterministic sha256 manifest for fixtures and catalog files.
    entries: list[tuple[str, str]] = []
    for path in sorted((OUT / "fixtures").rglob("*")):
        if path.is_file():
            entries.append((path.relative_to(OUT).as_posix(), model.sha256_file(path)))
    for path in sorted(catalog_dir.iterdir()):
        if path.is_file() and path.name != "hashes.sha256":
            entries.append((path.relative_to(OUT).as_posix(), model.sha256_file(path)))
    entries.sort()
    (catalog_dir / "hashes.sha256").write_text(
        "".join(f"{digest}  {rel}\n" for rel, digest in entries),
        encoding="utf-8",
    )

    print(
        "froze catalogs: shell=%d bash=%d utilities=%d awk=%d grading=%d amb=%d"
        % (
            len(shell_cases),
            len(bash_cases),
            len(util_cases),
            len(awk_cases),
            len(grading_challenges),
            effective_strata.get("AMB", 0),
        )
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
