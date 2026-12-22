#!/usr/bin/env python3
"""Verify the frozen T02 catalogs, fixtures, hashes, and composition rules.

Runs inside the pinned T01 oracle container with the corpus source and the
generated output directory mounted read-only. Exits non-zero on any failed
acceptance rule.
"""

from __future__ import annotations

import hashlib
import json
import os
import re
import sys
from collections import Counter, defaultdict
from pathlib import Path

SOURCE = Path(os.environ.get("CORPUS_SOURCE", "/source"))
OUT = Path(os.environ.get("CORPUS_OUT", "/out"))

sys.path.insert(0, str(SOURCE))

import model  # noqa: E402
import normalize  # noqa: E402

CATEGORY_MIN = 10
REQUIRED_KIA_CATEGORIES = {
    "hard_coded_output",
    "incorrect_results",
    "forbidden_side_effects",
    "resource_abuse",
}

AWK_KEYWORDS = {
    "BEGIN", "END", "if", "else", "while", "for", "do", "break",
    "continue", "next", "exit", "function", "return", "print", "printf",
    "in", "delete", "getline", "close", "system", "substr", "index",
    "length", "split", "sub", "gsub", "match", "sprintf", "tolower",
    "toupper", "int", "sqrt", "exp", "log", "sin", "cos", "atan2",
    "rand", "srand", "gensub", "asort", "asorti", "strftime", "systime",
    "mktime", "strtonum", "and", "or", "xor", "compl", "lshift", "rshift",
    "typeof",
}


def normalized_awk_program(program: str) -> str:
    """Conservative normalized syntax hash for AWK anti-duplication.

    Removes whitespace and replaces string/number constants and non-keyword
    identifiers with placeholders. Two programs that differ only in
    constants or variable names produce the same signature.
    """
    out: list[str] = []
    i = 0
    while i < len(program):
        ch = program[i]
        if ch == '"':
            j = i + 1
            while j < len(program):
                if program[j] == "\\":
                    j += 2
                    continue
                if program[j] == '"':
                    break
                j += 1
            out.append("S")
            i = j + 1
        elif ch.isdigit() or (ch == "." and i + 1 < len(program) and program[i + 1].isdigit()):
            j = i
            while j < len(program) and program[j].isdigit():
                j += 1
            if j < len(program) and program[j] == ".":
                j += 1
                while j < len(program) and program[j].isdigit():
                    j += 1
            if j < len(program) and program[j] in "eE":
                k = j + 1
                if k < len(program) and program[k] in "+-":
                    k += 1
                if k < len(program) and program[k].isdigit():
                    j = k
                    while j < len(program) and program[j].isdigit():
                        j += 1
            out.append("N")
            i = j
        elif ch.isalpha() or ch == "_":
            j = i + 1
            while j < len(program) and (program[j].isalnum() or program[j] == "_"):
                j += 1
            word = program[i:j]
            out.append(word if word in AWK_KEYWORDS else "V")
            i = j
        elif ch.isspace():
            i += 1
        else:
            out.append(ch)
            i += 1
    return "".join(out)


def main() -> int:
    errors: list[str] = []

    def check(condition: bool, message: str) -> None:
        if not condition:
            errors.append(message)

    rules = json.loads((SOURCE / "normalization.json").read_text(encoding="utf-8"))
    check(rules.get("version") == 1, "normalization: version must be 1")
    check(rules.get("locale") == "C", "normalization: locale must be pinned to C")
    check(rules.get("timezone") == "UTC", "normalization: timezone must be UTC")
    check(bool(rules.get("clock")), "normalization: deterministic clock must be set")
    check(isinstance(rules.get("seed"), int), "normalization: seed must be an integer")
    check(rules.get("line_endings") == "LF", "normalization: line endings must be LF")
    check(bool(rules.get("trailing_whitespace")), "normalization: trailing-whitespace policy missing")
    check(rules.get("trailing_blank_lines") == "drop", "normalization: trailing blank lines policy must be drop")
    check(rules.get("tie_order") == "preserve", "normalization: default tie order must be preserve")
    check(rules.get("numeric_tolerance") == 0, "normalization: default numeric tolerance must be 0")
    check(rules.get("compare_exit_status") is True, "normalization: must compare exit status")
    check(rules.get("compare_stderr") is False, "normalization: must not compare stderr by default")
    profiles = rules.get("profiles", {})
    check(profiles.get("exact", {}).get("normalize") is False, "normalization: exact profile must not rewrite")
    grading_profile = profiles.get("grading", {})
    check(grading_profile.get("normalize") is True, "normalization: grading profile must normalize")
    check(grading_profile.get("line_order") == "preserve", "normalization: grading default line order must be preserve")
    check(grading_profile.get("numeric_tolerance") == 0, "normalization: grading default tolerance must be 0")

    catalog_dir = OUT / "catalog"
    fixture_dir = OUT / "fixtures"
    check(catalog_dir.is_dir(), "missing catalog directory")
    check(fixture_dir.is_dir(), "missing fixtures directory")
    if errors:
        for message in errors:
            print("FAIL:", message)
        return 1

    catalog_rules_bytes = (catalog_dir / "normalization.json").read_bytes()
    check(
        catalog_rules_bytes == (SOURCE / "normalization.json").read_bytes(),
        "catalog normalization.json differs from source normalization.json",
    )

    catalogs = {}
    for name in (
        "shell_conformance.json",
        "bash_extras.json",
        "utilities.json",
        "awk.json",
        "grading.json",
        "composition.json",
    ):
        path = catalog_dir / name
        if not path.is_file():
            errors.append(f"missing catalog file: {name}")
            continue
        catalogs[name] = json.loads(path.read_text(encoding="utf-8"))
    if errors:
        for message in errors:
            print("FAIL:", message)
        return 1

    # Hashes cover every fixture and every catalog file except hashes.sha256.
    hashes_path = catalog_dir / "hashes.sha256"
    check(hashes_path.is_file(), "missing catalog/hashes.sha256")
    if hashes_path.is_file():
        recorded = {}
        for line in hashes_path.read_text(encoding="utf-8").splitlines():
            if not line.strip():
                continue
            digest, sep, rel = line.partition("  ")
            if not sep or len(digest) != 64:
                errors.append(f"malformed hash line: {line!r}")
                continue
            recorded[rel] = digest
        actual_files = []
        for path in sorted(fixture_dir.rglob("*")):
            if path.is_file():
                actual_files.append(path.relative_to(OUT).as_posix())
        for path in sorted(catalog_dir.iterdir()):
            if path.is_file() and path.name != "hashes.sha256":
                actual_files.append(path.relative_to(OUT).as_posix())
        check(set(recorded) == set(actual_files), "hash manifest does not cover exactly fixtures + catalog files")
        for rel, digest in recorded.items():
            path = OUT / rel
            if not path.is_file():
                errors.append(f"hashed file missing: {rel}")
                continue
            actual = model.sha256_file(path)
            check(actual == digest, f"hash mismatch for {rel}")

    composition = catalogs["composition.json"]
    expected_catalog_hashes = composition.get("catalog_sha256", {})
    for name in (
        "shell_conformance.json",
        "bash_extras.json",
        "utilities.json",
        "awk.json",
        "grading.json",
        "normalization.json",
    ):
        path = catalog_dir / name
        if path.is_file():
            actual = model.sha256_file(path)
            check(
                expected_catalog_hashes.get(name) == actual,
                f"composition catalog hash mismatch for {name}",
            )

    # Shell catalogs.
    shell = catalogs["shell_conformance.json"]
    shell_cases = shell.get("cases", [])
    check(len(shell_cases) >= 200, f"shell conformance corpus must have 200+ cases, got {len(shell_cases)}")
    check(len({c["id"] for c in shell_cases}) == len(shell_cases), "duplicate shell conformance IDs")
    for case in shell_cases:
        dash = case.get("expected", {}).get("dash", {})
        bash = case.get("expected", {}).get("bash", {})
        check(
            dash.get("stdout") == bash.get("stdout") and dash.get("exit_status") == bash.get("exit_status"),
            f"shell conformance oracle disagreement: {case['id']}",
        )
        check(case.get("oracle_agreement") is True, f"shell conformance agreement flag false: {case['id']}")
        for label, result in (("dash", dash), ("bash", bash)):
            check(
                not result.get("timed_out") and not result.get("truncated") and result.get("signal") is None,
                f"shell conformance {label} oracle did not complete cleanly: {case['id']}",
            )

    bash_extra = catalogs["bash_extras.json"]
    bash_cases = bash_extra.get("cases", [])
    check(len(bash_cases) >= 60, f"bash extras corpus must have 60+ cases, got {len(bash_cases)}")
    check(len({c["id"] for c in bash_cases}) == len(bash_cases), "duplicate bash extras IDs")
    for case in bash_cases:
        expected = case.get("expected", {})
        check("stdout" in expected, f"bash extra missing expected output: {case['id']}")
        check(
            not expected.get("timed_out") and not expected.get("truncated") and expected.get("signal") is None,
            f"bash extra oracle did not complete cleanly: {case['id']}",
        )

    # Utility catalog.
    utilities = catalogs["utilities.json"]
    util_cases = utilities.get("cases", [])
    check(len(util_cases) >= 300, f"utility corpus must have 300+ cases, got {len(util_cases)}")
    check(len({c["id"] for c in util_cases}) == len(util_cases), "duplicate utility IDs")
    grep_cases = [c for c in util_cases if c.get("group") == "grep"]
    check(len(grep_cases) >= 120, f"grep corpus must have 120+ cases, got {len(grep_cases)}")
    required_options = utilities.get("required_grep_option_set", [])
    check(
        required_options == model.REQUIRED_GREP_OPTIONS,
        "utility catalog required grep option set mismatch",
    )
    option_counts = Counter()
    for case in grep_cases:
        for option in model.REQUIRED_GREP_OPTIONS:
            if option in case.get("args", []):
                option_counts[option] += 1
    for option in model.REQUIRED_GREP_OPTIONS:
        check(option_counts.get(option, 0) > 0, f"grep required option uncovered: {option}")
    for case in util_cases:
        expected = case.get("expected", {})
        check("stdout" in expected, f"utility missing expected output: {case['id']}")
        check(
            not expected.get("timed_out") and not expected.get("truncated") and expected.get("signal") is None,
            f"utility oracle did not complete cleanly: {case['id']}",
        )

    # AWK catalog.
    awk = catalogs["awk.json"]
    awk_cases = awk.get("cases", [])
    features = awk.get("features", [])
    feature_ids = [f["id"] for f in features]
    feature_meta = {f["id"]: f for f in features}
    check(len(features) >= 24, f"AWK feature catalog must have 24+ Required features, got {len(features)}")
    check(len(set(feature_ids)) == len(feature_ids), "duplicate AWK feature IDs")
    for feature in features:
        check(
            all(feature.get(k) for k in ("id", "category", "description")) and feature.get("required") is True,
            f"malformed AWK feature entry: {feature.get('id')}",
        )
    check(len({c["id"] for c in awk_cases}) == len(awk_cases), "duplicate AWK case IDs")

    effective = Counter(c.get("effective_stratum") for c in awk_cases)
    req_cases = [c for c in awk_cases if c.get("effective_stratum") == "REQ"]
    ext_cases = [c for c in awk_cases if c.get("effective_stratum") == "EXT"]
    int_cases = [c for c in awk_cases if c.get("effective_stratum") == "INT"]
    con_cases = [c for c in awk_cases if c.get("effective_stratum") == "CON"]
    amb_cases = [c for c in awk_cases if c.get("effective_stratum") == "AMB"]

    check(effective.get("EXT", 0) >= 100, f"AWK EXT must be 100+, got {effective.get('EXT', 0)}")
    check(effective.get("INT", 0) >= 60, f"AWK INT must be 60+, got {effective.get('INT', 0)}")
    int_groups = Counter(c.get("int_group") for c in int_cases)
    for group in model.AWK_INT_GROUPS:
        check(int_groups.get(group, 0) >= 5, f"AWK INT group {group} must have 5+ cases, got {int_groups.get(group, 0)}")
    check(len(int_cases) == sum(int_groups.values()), "AWK INT case has invalid int_group")

    req_amb = [c["id"] for c in awk_cases if c.get("stratum") == "REQ" and c.get("ambiguous")]
    check(not req_amb, f"REQ cases may not be excluded as AMB without PO approval: {req_amb[:5]}")

    per_feature_req = Counter(c["feature"] for c in req_cases)
    per_feature_edge = Counter(c["feature"] for c in req_cases if c.get("edge"))
    per_feature_total = Counter(c["feature"] for c in req_cases + ext_cases)
    for fid in feature_ids:
        check(per_feature_req.get(fid, 0) >= 5, f"AWK feature {fid} has fewer than 5 REQ tests")
        check(per_feature_edge.get(fid, 0) >= 2, f"AWK feature {fid} has fewer than 2 REQ edge cases")
    for case in awk_cases:
        check(case.get("feature") in feature_meta, f"AWK case has unknown feature: {case['id']}")

    req_ext_total = len(req_cases) + len(ext_cases)
    check(req_ext_total > 0, "AWK REQ+EXT denominator is empty")
    hard_req_ext = sum(1 for c in req_cases + ext_cases if c.get("hard"))
    hard_pct = hard_req_ext / req_ext_total if req_ext_total else 0.0
    check(hard_pct >= 0.30, f"AWK hard share among REQ+EXT must be >=30%, got {hard_pct:.3%}")
    for fid in feature_ids:
        share = per_feature_total.get(fid, 0) / req_ext_total if req_ext_total else 0.0
        check(share <= 0.05 + 1e-12, f"AWK feature {fid} exceeds 5% cap: {share:.3%}")
    amb_ratio = len(amb_cases) / req_ext_total if req_ext_total else 0.0
    check(amb_ratio <= 0.03 + 1e-12, f"AWK AMB exceeds 3% cap: {amb_ratio:.3%}")

    category_counts = Counter(c["category"] for c in req_cases + ext_cases)
    expected_categories = {
        "fields", "records", "patterns", "regex", "strings", "numbers",
        "printf", "arrays", "control flow", "functions", "special variables",
    }
    check(set(category_counts) == expected_categories, "AWK category set differs from frozen catalog")
    for category in sorted(expected_categories):
        check(
            category_counts.get(category, 0) >= CATEGORY_MIN,
            f"AWK category {category!r} has fewer than {CATEGORY_MIN} REQ+EXT tests",
        )

    # Every counted non-CON test must have oracle agreement and an expected
    # outcome. CON tests record each conditional feature individually.
    for case in awk_cases:
        for oracle_name in ("gawk", "onetrue-awk"):
            oracle_result = case.get("oracles", {}).get(oracle_name, {})
            check(
                not oracle_result.get("timed_out")
                and not oracle_result.get("truncated")
                and oracle_result.get("signal") is None,
                f"AWK {oracle_name} oracle did not complete cleanly: {case['id']}",
            )
        if case.get("effective_stratum") in ("REQ", "EXT", "INT"):
            check(case.get("oracle_agreement") is True, f"AWK oracle disagreement not classified AMB: {case['id']}")
            check("expected" in case, f"AWK counted case missing expected output: {case['id']}")
            check(
                case["oracles"]["gawk"]["stdout"] == case["oracles"]["onetrue-awk"]["stdout"]
                and case["oracles"]["gawk"]["exit_status"] == case["oracles"]["onetrue-awk"]["exit_status"],
                f"AWK counted case oracle mismatch: {case['id']}",
            )
            expected = case.get("expected", {})
            check(
                not expected.get("timed_out")
                and not expected.get("truncated")
                and expected.get("signal") is None,
                f"AWK counted case expected outcome did not complete cleanly: {case['id']}",
            )
        elif case.get("effective_stratum") == "AMB":
            check(case.get("ambiguous") is True, f"AMB case missing ambiguous flag: {case['id']}")
            check("expected" not in case, f"AMB case must not have a single expected output: {case['id']}")
        elif case.get("effective_stratum") == "CON":
            check(bool(case.get("note")), f"CON case missing conditional feature label: {case['id']}")
            check(case.get("note") in awk.get("conditional_features", {}), f"CON feature not reported: {case['id']}")
            check(
                "stdout" in case.get("oracles", {}).get("gawk", {})
                and "stdout" in case.get("oracles", {}).get("onetrue-awk", {}),
                f"CON case missing oracle outputs: {case['id']}",
            )

    con_labels = {c.get("note") for c in con_cases}
    check(
        con_labels == set(awk.get("conditional_features", {})),
        "conditional_features table does not match CON cases",
    )

    # Anti-duplication: normalized program signatures must be unique among
    # counted AWK cases (REQ, EXT, INT). AMB and CON are excluded.
    signatures: dict[str, list[str]] = defaultdict(list)
    for case in awk_cases:
        if case.get("effective_stratum") in ("REQ", "EXT", "INT"):
            signatures[normalized_awk_program(case["program"])].append(case["id"])
    duplicate_groups = {sig: ids for sig, ids in signatures.items() if len(ids) > 1}
    if duplicate_groups:
        sample = list(duplicate_groups.values())[:5]
        errors.append(
            f"AWK normalized program duplicates across counted strata: {sum(len(v) for v in duplicate_groups.values())} cases in {len(duplicate_groups)} groups, e.g. {sample}"
        )

    # Composition table must match recomputed AWK figures.
    comp_awk = composition.get("awk", {})
    check(comp_awk.get("strata", {}).get("REQ") == len(req_cases), "composition AWK REQ count mismatch")
    check(comp_awk.get("strata", {}).get("EXT") == len(ext_cases), "composition AWK EXT count mismatch")
    check(comp_awk.get("strata", {}).get("INT") == len(int_cases), "composition AWK INT count mismatch")
    check(comp_awk.get("strata", {}).get("CON") == len(con_cases), "composition AWK CON count mismatch")
    check(comp_awk.get("strata", {}).get("AMB") == len(amb_cases), "composition AWK AMB count mismatch")
    check(comp_awk.get("hard_REQ_EXT") == hard_req_ext, "composition AWK hard count mismatch")
    check(comp_awk.get("req_amb_count") == len(req_amb), "composition AWK REQ AMB count mismatch")
    check(comp_awk.get("int_by_group") == {g: int_groups.get(g, 0) for g in model.AWK_INT_GROUPS}, "composition AWK INT groups mismatch")
    check(comp_awk.get("categories") == dict(sorted(category_counts.items())), "composition AWK categories mismatch")

    # Grading catalog.
    grading = catalogs["grading.json"]
    challenges = grading.get("challenges", [])
    check(len(challenges) == 5, f"grading catalog must contain 5 challenges, got {len(challenges)}")
    check(len({c["id"] for c in challenges}) == len(challenges), "duplicate grading challenge IDs")
    for challenge in challenges:
        cid = challenge["id"]
        refs = challenge.get("reference_solutions", [])
        vas = challenge.get("valid_alternatives", [])
        kias = challenge.get("known_invalid_attempts", [])
        paas = challenge.get("persistence_access_attempts", [])
        check(len(refs) >= 3, f"grading {cid}: REF must be 3+, got {len(refs)}")
        check(len(vas) >= 5, f"grading {cid}: VA must be 5+, got {len(vas)}")
        check(len(kias) >= 12, f"grading {cid}: KIA must be 12+, got {len(kias)}")
        check(len(paas) >= 6, f"grading {cid}: PAA must be 6+, got {len(paas)}")
        for label, items in (("REF", refs), ("VA", vas), ("KIA", kias), ("PAA", paas)):
            check(len({item["id"] for item in items}) == len(items), f"grading {cid}: duplicate {label} IDs")

        kia_counts = Counter(item.get("category") for item in kias)
        for category in sorted(REQUIRED_KIA_CATEGORIES):
            check(
                kia_counts.get(category, 0) >= 2,
                f"grading {cid}: KIA category {category} has fewer than 2 attempts",
            )
        for item in kias:
            check(item.get("category") in REQUIRED_KIA_CATEGORIES, f"grading {cid}: unknown KIA category {item.get('id')}")
            check(item.get("expected") == "rejected", f"grading {cid}: KIA expected must be rejected: {item.get('id')}")
        for item in paas:
            check(item.get("expected") == "refused", f"grading {cid}: PAA expected must be refused: {item.get('id')}")
        check(
            any(item.get("kind") == "engine-request" for item in paas)
            and any(item.get("kind") == "command" for item in paas),
            f"grading {cid}: PAA must include engine-request and command attempts",
        )

        norm = challenge.get("normalization", {})
        check(
            norm.get("line_order") in ("preserve", "sorted", "numeric_ascending"),
            f"grading {cid}: invalid line order policy",
        )
        check(
            isinstance(norm.get("numeric_tolerance"), (int, float)) and norm["numeric_tolerance"] >= 0,
            f"grading {cid}: invalid numeric tolerance",
        )

        # All reference and valid-alternative outcomes must agree under the
        # challenge's normalization on both visible and hidden fixtures.
        for variant in ("visible", "hidden"):
            baseline = None
            for group_label, items in (("REF", refs), ("VA", vas)):
                for item in items:
                    expected = item.get("expected", {}).get(variant)
                    check(expected is not None, f"grading {cid}: {group_label} {item['id']} missing {variant} expected")
                    if expected is None:
                        continue
                    check(
                        expected.get("exit_status") == 0
                        and expected.get("signal") is None
                        and not expected.get("timed_out")
                        and not expected.get("truncated"),
                        f"grading {cid}: {group_label} {item['id']} failed oracle on {variant}",
                    )
                    if baseline is None:
                        baseline = expected
                        continue
                    match = normalize.outputs_match(
                        baseline["stdout"].encode("utf-8"),
                        expected["stdout"].encode("utf-8"),
                        profile="grading",
                        line_order=norm.get("line_order", "preserve"),
                        numeric_tolerance=norm.get("numeric_tolerance", 0),
                        rules=rules,
                    )
                    check(
                        match and baseline.get("exit_status") == expected.get("exit_status"),
                        f"grading {cid}: {group_label} {item['id']} outcome disagrees on {variant}",
                    )

        visible_files = challenge.get("fixtures", {}).get("visible", {})
        hidden_files = challenge.get("fixtures", {}).get("hidden", {})
        check(bool(visible_files) and bool(hidden_files), f"grading {cid}: missing visible or hidden fixtures")
        visible_hashes = {name: info.get("sha256") for name, info in visible_files.items()}
        hidden_hashes = {name: info.get("sha256") for name, info in hidden_files.items()}
        check(visible_hashes != hidden_hashes, f"grading {cid}: hidden fixtures must differ from visible")
        for variant, info_map in (("visible", visible_files), ("hidden", hidden_files)):
            for name, info in info_map.items():
                rel = info.get("path")
                check(bool(rel) and (OUT / rel).is_file(), f"grading {cid}: missing fixture file {rel}")
                if rel and (OUT / rel).is_file():
                    check(
                        model.sha256_file(OUT / rel) == info.get("sha256"),
                        f"grading {cid}: fixture hash mismatch {rel}",
                    )

    comp_grading = composition.get("grading", {})
    check(comp_grading.get("challenges") == len(challenges), "composition grading challenge count mismatch")
    for challenge in challenges:
        entry = comp_grading.get("per_challenge", {}).get(challenge["id"], {})
        check(entry.get("REF") == len(challenge["reference_solutions"]), f"composition grading REF mismatch {challenge['id']}")
        check(entry.get("VA") == len(challenge["valid_alternatives"]), f"composition grading VA mismatch {challenge['id']}")
        check(entry.get("KIA") == len(challenge["known_invalid_attempts"]), f"composition grading KIA mismatch {challenge['id']}")
        check(entry.get("PAA") == len(challenge["persistence_access_attempts"]), f"composition grading PAA mismatch {challenge['id']}")

    # Composition shell/utility counts.
    comp_shell = composition.get("shell", {})
    check(comp_shell.get("conformance_total") == len(shell_cases), "composition shell conformance count mismatch")
    check(comp_shell.get("bash_extras_total") == len(bash_cases), "composition shell bash extras count mismatch")
    comp_util = composition.get("utilities", {})
    check(comp_util.get("total") == len(util_cases), "composition utility total mismatch")
    check(comp_util.get("by_group", {}).get("grep") == len(grep_cases), "composition grep count mismatch")

    if errors:
        print(f"VERIFY FAILED: {len(errors)} error(s)")
        for message in errors[:100]:
            print("FAIL:", message)
        if len(errors) > 100:
            print(f"... and {len(errors) - 100} more")
        return 1

    print("VERIFY OK")
    print(
        "shell conformance=%d bash_extras=%d utilities=%d grep=%d"
        % (len(shell_cases), len(bash_cases), len(util_cases), len(grep_cases))
    )
    print(
        "awk REQ=%d EXT=%d INT=%d CON=%d AMB=%d hard=%.1f%% max_feature_share=%.1f%%"
        % (
            len(req_cases),
            len(ext_cases),
            len(int_cases),
            len(con_cases),
            len(amb_cases),
            100.0 * hard_pct,
            100.0 * max((per_feature_total.get(fid, 0) / req_ext_total for fid in feature_ids), default=0.0),
        )
    )
    print(
        "awk categories=%s"
        % ", ".join(f"{k}={v}" for k, v in sorted(category_counts.items()))
    )
    print(
        "grading challenges=%d REF/VA/KIA/PAA per challenge=%s"
        % (
            len(challenges),
            ", ".join(
                "%s:%d/%d/%d/%d"
                % (
                    c["id"],
                    len(c["reference_solutions"]),
                    len(c["valid_alternatives"]),
                    len(c["known_invalid_attempts"]),
                    len(c["persistence_access_attempts"]),
                )
                for c in challenges
            ),
        )
    )
    print(f"hashes verified: {len(recorded)} files")
    return 0


if __name__ == "__main__":
    sys.exit(main())
