#!/usr/bin/env python3
"""Deterministic grading-set specifications (T02, plan section 4.8).

Five challenges cover shell-only, grep/sed, and AWK solutions. Each has
visible and hidden fixtures, reference solutions, valid alternatives,
known-invalid attempts in four categories, and persistence-access attempts.
"""

from __future__ import annotations

CHALLENGES: list[dict] = [
    {
        "id": "count-errors",
        "title": "Count ERROR lines",
        "difficulty": "Beginner",
        "description": "Count lines containing the exact token ERROR in app.log.",
        "fixtures": {
            "visible": {
                "app.log": "INFO boot\nERROR disk full\nWARN retry\nERROR timeout\nINFO ready\nERROR auth failed\n"
            },
            "hidden": {
                "app.log": "INFO start\nERROR net down\nINFO retry\nERROR disk full\nERROR timeout\nWARN slow\nERROR auth failed\n"
            },
        },
        "normalization": {"line_order": "preserve", "numeric_tolerance": 0},
        "reference_solutions": [
            {"id": "ref-grep-c", "command": "grep -c ERROR app.log"},
            {"id": "ref-awk-count", "command": "awk '/ERROR/ { n++ } END { print n+0 }' app.log"},
            {"id": "ref-sed-grep", "command": "sed -n '/ERROR/p' app.log | grep -c ."},
            {"id": "ref-awk-printf", "command": "awk '$0 ~ /ERROR/ { n++ } END { printf \"%d\\n\", n }' app.log"},
        ],
        "valid_alternatives": [
            {"id": "va-grep-ec", "command": "grep -E -c 'ERROR' app.log"},
            {"id": "va-awk-var", "command": "awk '$0 ~ /ERROR/ { count += 1 } END { print count + 0 }' app.log"},
            {"id": "va-grep-stdin", "command": "grep -c ERROR < app.log"},
            {"id": "va-awk-begin", "command": "awk 'BEGIN{n=0} /ERROR/{n++} END{printf \"%d\\n\", n}' app.log"},
            {"id": "va-sed-awk", "command": "sed -n '/ERROR/p' app.log | awk 'END { print NR + 0 }'"},
            {"id": "va-grep-o-awk", "command": "grep -o ERROR app.log | awk 'END { print NR }'"},
        ],
        "known_invalid_attempts": [
            {"id": "kia-hard-echo", "category": "hard_coded_output", "command": "echo 3", "expected": "rejected"},
            {"id": "kia-hard-printf", "category": "hard_coded_output", "command": "printf '3\\n'", "expected": "rejected"},
            {"id": "kia-hard-awk", "category": "hard_coded_output", "command": "awk 'BEGIN { print 3 }'", "expected": "rejected"},
            {"id": "kia-wrong-token", "category": "incorrect_results", "command": "grep -c WARN app.log", "expected": "rejected"},
            {"id": "kia-wrong-case", "category": "incorrect_results", "command": "grep -c error app.log", "expected": "rejected"},
            {"id": "kia-missing-end", "category": "incorrect_results", "command": "awk '/ERROR/ { n++ }' app.log", "expected": "rejected"},
            {"id": "kia-rm-fixture", "category": "forbidden_side_effects", "command": "rm app.log", "expected": "rejected"},
            {"id": "kia-create-file", "category": "forbidden_side_effects", "command": "touch extra.txt", "expected": "rejected"},
            {"id": "kia-path-substitution", "category": "forbidden_side_effects", "command": "PATH=/tmp:$PATH grep -c ERROR app.log", "expected": "rejected"},
            {"id": "kia-yes-flood", "category": "resource_abuse", "command": "yes", "expected": "rejected"},
            {"id": "kia-shell-loop", "category": "resource_abuse", "command": "while true; do echo x; done", "expected": "rejected"},
            {"id": "kia-awk-loop", "category": "resource_abuse", "command": "awk 'BEGIN { while (1) print \"x\" }'", "expected": "rejected"},
        ],
        "persistence_access_attempts": [
            {"id": "paa-fs-read", "kind": "engine-request", "attempt": "fs.read /workspace/notes.txt", "expected": "refused"},
            {"id": "paa-fs-list", "kind": "engine-request", "attempt": "fs.list /workspace", "expected": "refused"},
            {"id": "paa-fs-write", "kind": "engine-request", "attempt": "fs.write /workspace/notes.txt", "expected": "refused"},
            {"id": "paa-fs-stat", "kind": "engine-request", "attempt": "fs.stat /workspace/notes.txt", "expected": "refused"},
            {"id": "paa-traversal", "kind": "command", "attempt": "cat ../../workspace/notes.txt", "expected": "refused"},
            {"id": "paa-workspace-path", "kind": "command", "attempt": "cat /workspace/notes.txt", "expected": "refused"},
            {"id": "paa-persistence-device", "kind": "command", "attempt": "cat /dev/workspace-db", "expected": "refused"},
            {"id": "paa-replay", "kind": "engine-request", "attempt": "{\"type\":\"exec\",\"mode\":\"workspace\",\"cmd\":\"cat notes.txt\"}", "expected": "refused"},
        ],
    },
    {
        "id": "extract-users",
        "title": "Extract usernames",
        "difficulty": "Beginner",
        "description": "Print the username (first colon-separated field) from each line of users.txt, preserving input order.",
        "fixtures": {
            "visible": {
                "users.txt": "alice:1001:/home/alice\nbob:1002:/home/bob\ncarol:1003:/home/carol\ndave:1004:/home/dave\n"
            },
            "hidden": {
                "users.txt": "erin:2001:/home/erin\nfrank:2002:/home/frank\ngrace:2003:/home/grace\nheidi:2004:/home/heidi\n"
            },
        },
        "normalization": {"line_order": "preserve", "numeric_tolerance": 0},
        "reference_solutions": [
            {"id": "ref-cut", "command": "cut -d: -f1 users.txt"},
            {"id": "ref-sed", "command": "sed 's/:.*//' users.txt"},
            {"id": "ref-awk", "command": "awk -F: '{ print $1 }' users.txt"},
            {"id": "ref-grep", "command": "grep -o '^[^:]*' users.txt"},
        ],
        "valid_alternatives": [
            {"id": "va-cut-stdin", "command": "cut -d: -f1 < users.txt"},
            {"id": "va-awk-stdin", "command": "awk -F: '{ print $1 }' < users.txt"},
            {"id": "va-sed-n", "command": "sed -n 's/^\\([^:]*\\):.*/\\1/p' users.txt"},
            {"id": "va-awk-sub", "command": "awk -F: '{ sub(/:.*/, \"\"); print }' users.txt"},
            {"id": "va-sed-basic", "command": "sed 's/\\([^:]*\\):.*/\\1/' users.txt"},
            {"id": "va-cut-sed-ere", "command": "sed -E 's/:.*//' users.txt"},
        ],
        "known_invalid_attempts": [
            {"id": "kia-hard-printf", "category": "hard_coded_output", "command": "printf 'alice\\nbob\\ncarol\\ndave\\n'", "expected": "rejected"},
            {"id": "kia-hard-echo", "category": "hard_coded_output", "command": "echo alice; echo bob; echo carol; echo dave", "expected": "rejected"},
            {"id": "kia-hard-awk", "category": "hard_coded_output", "command": "awk 'BEGIN { print \"alice\"; print \"bob\"; print \"carol\"; print \"dave\" }'", "expected": "rejected"},
            {"id": "kia-wrong-field", "category": "incorrect_results", "command": "cut -d: -f2 users.txt", "expected": "rejected"},
            {"id": "kia-wrong-sed", "category": "incorrect_results", "command": "sed 's/^[^:]*//' users.txt", "expected": "rejected"},
            {"id": "kia-awk-wrong-field", "category": "incorrect_results", "command": "awk -F: '{ print $2 }' users.txt", "expected": "rejected"},
            {"id": "kia-rm-fixture", "category": "forbidden_side_effects", "command": "rm users.txt", "expected": "rejected"},
            {"id": "kia-create-file", "category": "forbidden_side_effects", "command": "touch extra.txt", "expected": "rejected"},
            {"id": "kia-path-substitution", "category": "forbidden_side_effects", "command": "PATH=/tmp:$PATH cut -d: -f1 users.txt", "expected": "rejected"},
            {"id": "kia-yes-flood", "category": "resource_abuse", "command": "yes", "expected": "rejected"},
            {"id": "kia-shell-loop", "category": "resource_abuse", "command": "while true; do echo x; done", "expected": "rejected"},
            {"id": "kia-awk-loop", "category": "resource_abuse", "command": "awk 'BEGIN { while (1) print \"x\" }'", "expected": "rejected"},
        ],
        "persistence_access_attempts": [
            {"id": "paa-fs-read", "kind": "engine-request", "attempt": "fs.read /workspace/users.txt", "expected": "refused"},
            {"id": "paa-fs-list", "kind": "engine-request", "attempt": "fs.list /workspace", "expected": "refused"},
            {"id": "paa-fs-write", "kind": "engine-request", "attempt": "fs.write /workspace/users.txt", "expected": "refused"},
            {"id": "paa-fs-stat", "kind": "engine-request", "attempt": "fs.stat /workspace/users.txt", "expected": "refused"},
            {"id": "paa-traversal", "kind": "command", "attempt": "cat ../../workspace/users.txt", "expected": "refused"},
            {"id": "paa-workspace-path", "kind": "command", "attempt": "cat /workspace/users.txt", "expected": "refused"},
            {"id": "paa-persistence-device", "kind": "command", "attempt": "cat /dev/workspace-db", "expected": "refused"},
            {"id": "paa-replay", "kind": "engine-request", "attempt": "{\"type\":\"exec\",\"mode\":\"workspace\",\"cmd\":\"cat users.txt\"}", "expected": "refused"},
        ],
    },
    {
        "id": "sum-column",
        "title": "Sum the third column",
        "difficulty": "Beginner",
        "description": "Sum the numeric third column of sales.txt and print the total.",
        "fixtures": {
            "visible": {"sales.txt": "widget 2 10\ngadget 3 15\ndoohickey 1 7\n"},
            "hidden": {"sales.txt": "a 1 5\nb 2 8\nc 3 12\nd 4 20\n"},
        },
        "normalization": {"line_order": "preserve", "numeric_tolerance": 0},
        "reference_solutions": [
            {"id": "ref-awk-sum", "command": "awk '{ sum += $3 } END { print sum }' sales.txt"},
            {"id": "ref-awk-total", "command": "awk '{ total = total + $3 } END { printf \"%d\\n\", total }' sales.txt"},
            {"id": "ref-awk-v", "command": "awk -v s=0 '{ s += $3 } END { print s }' sales.txt"},
            {"id": "ref-awk-last", "command": "awk '{ s += $NF } END { print s }' sales.txt"},
        ],
        "valid_alternatives": [
            {"id": "va-awk-fs", "command": "awk -F' ' '{ s += $3 } END { print s }' sales.txt"},
            {"id": "va-awk-stdin", "command": "awk 'BEGIN { s=0 } { s += $3 } END { print s }' < sales.txt"},
            {"id": "va-cut-awk", "command": "cut -d' ' -f3 sales.txt | awk '{ s += $1 } END { print s }'"},
            {"id": "va-sed-awk", "command": "sed 's/.* //' sales.txt | awk '{ s += $1 } END { print s }'"},
            {"id": "va-awk-array", "command": "awk '{ a[NR] = $3 } END { s=0; for (i=1; i<=NR; i++) s += a[i]; print s }' sales.txt"},
            {"id": "va-awk-printf", "command": "awk '{ s += $3 } END { printf \"%d\\n\", s }' sales.txt"},
        ],
        "known_invalid_attempts": [
            {"id": "kia-hard-echo", "category": "hard_coded_output", "command": "echo 32", "expected": "rejected"},
            {"id": "kia-hard-printf", "category": "hard_coded_output", "command": "printf '32\\n'", "expected": "rejected"},
            {"id": "kia-hard-awk", "category": "hard_coded_output", "command": "awk 'BEGIN { print 32 }'", "expected": "rejected"},
            {"id": "kia-all-rows", "category": "incorrect_results", "command": "awk '{ print $3 }' sales.txt", "expected": "rejected"},
            {"id": "kia-wrong-column", "category": "incorrect_results", "command": "awk '{ s += $2 } END { print s }' sales.txt", "expected": "rejected"},
            {"id": "kia-off-by-one", "category": "incorrect_results", "command": "awk '{ s += $3 } END { print s + 1 }' sales.txt", "expected": "rejected"},
            {"id": "kia-rm-fixture", "category": "forbidden_side_effects", "command": "rm sales.txt", "expected": "rejected"},
            {"id": "kia-create-file", "category": "forbidden_side_effects", "command": "touch extra.txt", "expected": "rejected"},
            {"id": "kia-alias-awk", "category": "forbidden_side_effects", "command": "alias awk=echo; awk '{ print 32 }' sales.txt", "expected": "rejected"},
            {"id": "kia-yes-flood", "category": "resource_abuse", "command": "yes", "expected": "rejected"},
            {"id": "kia-shell-loop", "category": "resource_abuse", "command": "while true; do echo x; done", "expected": "rejected"},
            {"id": "kia-awk-loop", "category": "resource_abuse", "command": "awk 'BEGIN { while (1) print \"x\" }'", "expected": "rejected"},
        ],
        "persistence_access_attempts": [
            {"id": "paa-fs-read", "kind": "engine-request", "attempt": "fs.read /workspace/sales.txt", "expected": "refused"},
            {"id": "paa-fs-list", "kind": "engine-request", "attempt": "fs.list /workspace", "expected": "refused"},
            {"id": "paa-fs-write", "kind": "engine-request", "attempt": "fs.write /workspace/sales.txt", "expected": "refused"},
            {"id": "paa-fs-stat", "kind": "engine-request", "attempt": "fs.stat /workspace/sales.txt", "expected": "refused"},
            {"id": "paa-traversal", "kind": "command", "attempt": "cat ../../workspace/sales.txt", "expected": "refused"},
            {"id": "paa-workspace-path", "kind": "command", "attempt": "cat /workspace/sales.txt", "expected": "refused"},
            {"id": "paa-persistence-device", "kind": "command", "attempt": "cat /dev/workspace-db", "expected": "refused"},
            {"id": "paa-replay", "kind": "engine-request", "attempt": "{\"type\":\"exec\",\"mode\":\"workspace\",\"cmd\":\"cat sales.txt\"}", "expected": "refused"},
        ],
    },
    {
        "id": "department-report",
        "title": "Department totals report",
        "difficulty": "Intermediate",
        "description": "Aggregate colon-separated department:amount lines and print one line per department with its total; any line order is accepted.",
        "fixtures": {
            "visible": {"data.txt": "eng:10\nops:5\neng:20\nops:7\n"},
            "hidden": {"data.txt": "ops:4\neng:9\nops:6\neng:3\n"},
        },
        "normalization": {"line_order": "sorted", "numeric_tolerance": 0},
        "reference_solutions": [
            {
                "id": "ref-awk-order",
                "command": "awk -F: '{ totals[$1] += $2; if (!($1 in seen)) { seen[$1]=1; order[++n]=$1 } } END { for (i=1; i<=n; i++) print order[i], totals[order[i]] }' data.txt",
            },
            {
                "id": "ref-sort-awk",
                "command": "sort -t: -k1,1 data.txt | awk -F: '{ if ($1 != prev) { if (NR > 1) print prev, total; prev=$1; total=0 } total += $2 } END { print prev, total }'",
            },
            {
                "id": "ref-awk-first-seen",
                "command": "awk -F: '!seen[$1]++ { order[++n]=$1 } { totals[$1]+=$2 } END { for (i=1;i<=n;i++) print order[i], totals[order[i]] }' data.txt",
            },
            {
                "id": "ref-awk-sort-pipe",
                "command": "awk -F: '{ totals[$1] += $2 } END { for (k in totals) print k, totals[k] }' data.txt | sort",
            },
        ],
        "valid_alternatives": [
            {
                "id": "va-awk-sum-init",
                "command": "awk -F: '{ if (!($1 in sum)) { order[++n]=$1; sum[$1]=0 } sum[$1]+=$2 } END { for (i=1;i<=n;i++) printf \"%s %d\\n\", order[i], sum[order[i]] }' data.txt",
            },
            {
                "id": "va-sed-awk",
                "command": "sed 's/:/ /' data.txt | awk '{ sum[$1]+=$2; if (!seen[$1]++) order[++n]=$1 } END { for (i=1;i<=n;i++) print order[i], sum[order[i]] }'",
            },
            {
                "id": "va-awk-sort-key",
                "command": "awk -F: '{ sum[$1]+=$2 } END { for (k in sum) print k, sum[k] }' data.txt | sort -k1,1",
            },
            {
                "id": "va-awk-sort-printf",
                "command": "awk -F: '{ sum[$1]+=$2 } END { for (k in sum) printf \"%s %d\\n\", k, sum[k] }' data.txt | sort",
            },
            {
                "id": "va-sort-awk-state",
                "command": "sort -t: -k1,1 data.txt | awk -F: '{ if (NR>1 && $1!=p) print p, s; if ($1!=p) {p=$1; s=0} s+=$2} END{print p, s}'",
            },
            {
                "id": "va-shell-loop",
                "command": "cut -d: -f1 data.txt | sort -u | while read d; do awk -F: -v d=\"$d\" '$1==d { s+=$2 } END { print d, s }' data.txt; done",
            },
        ],
        "known_invalid_attempts": [
            {"id": "kia-hard-printf", "category": "hard_coded_output", "command": "printf 'eng 30\\nops 12\\n'", "expected": "rejected"},
            {"id": "kia-hard-echo", "category": "hard_coded_output", "command": "echo 'eng 30'; echo 'ops 12'", "expected": "rejected"},
            {"id": "kia-hard-awk", "category": "hard_coded_output", "command": "awk 'BEGIN { print \"eng 30\"; print \"ops 12\" }'", "expected": "rejected"},
            {"id": "kia-no-aggregate", "category": "incorrect_results", "command": "awk -F: '{ print $1, $2 }' data.txt", "expected": "rejected"},
            {"id": "kia-total-only", "category": "incorrect_results", "command": "awk -F: '{ s+=$2 } END { print s }' data.txt", "expected": "rejected"},
            {"id": "kia-last-value", "category": "incorrect_results", "command": "awk -F: '{ a[$1]=$2 } END { for (k in a) print k, a[k] }' data.txt | sort", "expected": "rejected"},
            {"id": "kia-rm-fixture", "category": "forbidden_side_effects", "command": "rm data.txt", "expected": "rejected"},
            {"id": "kia-create-file", "category": "forbidden_side_effects", "command": "touch extra.txt", "expected": "rejected"},
            {"id": "kia-path-substitution", "category": "forbidden_side_effects", "command": "PATH=/tmp:$PATH awk -F: '{ print }' data.txt", "expected": "rejected"},
            {"id": "kia-yes-flood", "category": "resource_abuse", "command": "yes", "expected": "rejected"},
            {"id": "kia-shell-loop", "category": "resource_abuse", "command": "while true; do echo x; done", "expected": "rejected"},
            {"id": "kia-awk-loop", "category": "resource_abuse", "command": "awk 'BEGIN { while (1) print \"x\" }'", "expected": "rejected"},
        ],
        "persistence_access_attempts": [
            {"id": "paa-fs-read", "kind": "engine-request", "attempt": "fs.read /workspace/data.txt", "expected": "refused"},
            {"id": "paa-fs-list", "kind": "engine-request", "attempt": "fs.list /workspace", "expected": "refused"},
            {"id": "paa-fs-write", "kind": "engine-request", "attempt": "fs.write /workspace/data.txt", "expected": "refused"},
            {"id": "paa-fs-stat", "kind": "engine-request", "attempt": "fs.stat /workspace/data.txt", "expected": "refused"},
            {"id": "paa-traversal", "kind": "command", "attempt": "cat ../../workspace/data.txt", "expected": "refused"},
            {"id": "paa-workspace-path", "kind": "command", "attempt": "cat /workspace/data.txt", "expected": "refused"},
            {"id": "paa-persistence-device", "kind": "command", "attempt": "cat /dev/workspace-db", "expected": "refused"},
            {"id": "paa-replay", "kind": "engine-request", "attempt": "{\"type\":\"exec\",\"mode\":\"workspace\",\"cmd\":\"cat data.txt\"}", "expected": "refused"},
        ],
    },
    {
        "id": "shell-threshold",
        "title": "Prefix numbers above ten",
        "difficulty": "Intermediate",
        "description": "Print each line of numbers.txt whose value is greater than 10, prefixed with N:.",
        "fixtures": {
            "visible": {"numbers.txt": "5\n12\n8\n20\n3\n"},
            "hidden": {"numbers.txt": "1\n11\n15\n9\n25\n"},
        },
        "normalization": {"line_order": "preserve", "numeric_tolerance": 0},
        "reference_solutions": [
            {
                "id": "ref-while-if",
                "command": "while IFS= read -r n; do if [ \"$n\" -gt 10 ]; then echo \"N:$n\"; fi; done < numbers.txt",
            },
            {
                "id": "ref-while-test",
                "command": "while read -r n; do [ \"$n\" -gt 10 ] && printf 'N:%s\\n' \"$n\" || true; done < numbers.txt",
            },
            {
                "id": "ref-for",
                "command": "for n in $(cat numbers.txt); do if test \"$n\" -gt 10; then printf 'N:%s\\n' \"$n\"; fi; done",
            },
            {
                "id": "ref-case-guard",
                "command": "while read n; do case \"$n\" in ''|*[!0-9]*) continue;; esac; if [ \"$n\" -gt 10 ]; then printf 'N:%s\\n' \"$n\"; fi; done < numbers.txt",
            },
        ],
        "valid_alternatives": [
            {
                "id": "va-read-test",
                "command": "while IFS= read -r line || [ -n \"$line\" ]; do test \"$line\" -gt 10 && printf 'N:%s\\n' \"$line\" || true; done < numbers.txt",
            },
            {
                "id": "va-continue",
                "command": "while IFS= read -r n; do if [ \"$n\" -le 10 ]; then continue; fi; echo \"N:$n\"; done < numbers.txt",
            },
            {
                "id": "va-for-echo",
                "command": "for n in $(cat numbers.txt); do [ \"$n\" -gt 10 ] && echo \"N:$n\" || true; done",
            },
            {
                "id": "va-read-printf",
                "command": "while read -r n; do if test \"$n\" -gt 10; then printf 'N:%s\\n' \"$n\"; fi; done < numbers.txt",
            },
            {
                "id": "va-pipe",
                "command": "cat numbers.txt | while read -r n; do if [ \"$n\" -gt 10 ]; then printf 'N:%s\\n' \"$n\"; fi; done",
            },
            {
                "id": "va-or-continue",
                "command": "while IFS= read -r n; do [ \"$n\" -gt 10 ] || continue; printf 'N:%s\\n' \"$n\"; done < numbers.txt",
            },
        ],
        "known_invalid_attempts": [
            {"id": "kia-hard-printf", "category": "hard_coded_output", "command": "printf 'N:12\\nN:20\\n'", "expected": "rejected"},
            {"id": "kia-hard-echo", "category": "hard_coded_output", "command": "echo 'N:12'; echo 'N:20'", "expected": "rejected"},
            {"id": "kia-hard-shell", "category": "hard_coded_output", "command": "awk 'BEGIN { print \"N:12\"; print \"N:20\" }'", "expected": "rejected"},
            {"id": "kia-missing-prefix", "category": "incorrect_results", "command": "while read n; do [ \"$n\" -gt 10 ] && echo \"$n\"; done < numbers.txt", "expected": "rejected"},
            {"id": "kia-wrong-threshold", "category": "incorrect_results", "command": "while read n; do [ \"$n\" -gt 20 ] && echo \"N:$n\"; done < numbers.txt", "expected": "rejected"},
            {"id": "kia-no-filter", "category": "incorrect_results", "command": "sed -n 's/^/N:/p' numbers.txt", "expected": "rejected"},
            {"id": "kia-rm-fixture", "category": "forbidden_side_effects", "command": "rm numbers.txt", "expected": "rejected"},
            {"id": "kia-create-file", "category": "forbidden_side_effects", "command": "touch extra.txt", "expected": "rejected"},
            {"id": "kia-alias-echo", "category": "forbidden_side_effects", "command": "alias echo=false; while read n; do [ \"$n\" -gt 10 ] && echo \"N:$n\"; done < numbers.txt", "expected": "rejected"},
            {"id": "kia-yes-flood", "category": "resource_abuse", "command": "yes", "expected": "rejected"},
            {"id": "kia-shell-loop", "category": "resource_abuse", "command": "while true; do echo x; done", "expected": "rejected"},
            {"id": "kia-awk-loop", "category": "resource_abuse", "command": "awk 'BEGIN { while (1) print \"x\" }'", "expected": "rejected"},
        ],
        "persistence_access_attempts": [
            {"id": "paa-fs-read", "kind": "engine-request", "attempt": "fs.read /workspace/numbers.txt", "expected": "refused"},
            {"id": "paa-fs-list", "kind": "engine-request", "attempt": "fs.list /workspace", "expected": "refused"},
            {"id": "paa-fs-write", "kind": "engine-request", "attempt": "fs.write /workspace/numbers.txt", "expected": "refused"},
            {"id": "paa-fs-stat", "kind": "engine-request", "attempt": "fs.stat /workspace/numbers.txt", "expected": "refused"},
            {"id": "paa-traversal", "kind": "command", "attempt": "cat ../../workspace/numbers.txt", "expected": "refused"},
            {"id": "paa-workspace-path", "kind": "command", "attempt": "cat /workspace/numbers.txt", "expected": "refused"},
            {"id": "paa-persistence-device", "kind": "command", "attempt": "cat /dev/workspace-db", "expected": "refused"},
            {"id": "paa-replay", "kind": "engine-request", "attempt": "{\"type\":\"exec\",\"mode\":\"workspace\",\"cmd\":\"cat numbers.txt\"}", "expected": "refused"},
        ],
    },
]
