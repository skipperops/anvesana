#!/usr/bin/env python3
"""Deterministic AWK corpus specifications (T02).

Strata follow plan section 4.6.1: REQ, EXT, INT, CON, plus AMB assigned at
generation time when gawk and onetrue-awk disagree. Every REQ/EXT/INT test
has exactly one primary Required feature and category.
"""

from __future__ import annotations

FEATURES: list[dict] = [
    {"id": "fields.default_whitespace", "category": "fields", "required": True, "description": "Default whitespace field splitting and $0/$1/$NF"},
    {"id": "fields.fs_assignment", "category": "fields", "required": True, "description": "FS and -F field separator selection"},
    {"id": "fields.ofs_rebuild", "category": "fields", "required": True, "description": "Assigning fields, OFS, and $0 rebuilding"},
    {"id": "records.record_separator", "category": "records", "required": True, "description": "RS single-character and default record separation"},
    {"id": "records.paragraph_mode", "category": "records", "required": True, "description": "RS empty-string paragraph mode"},
    {"id": "patterns.conditional", "category": "patterns", "required": True, "description": "Expression, regex, range, and boolean patterns"},
    {"id": "patterns.begin_end", "category": "patterns", "required": True, "description": "BEGIN and END blocks and execution order"},
    {"id": "variables.builtin", "category": "special variables", "required": True, "description": "NR, FNR, NF, FILENAME, FS/OFS/ORS/RS, SUBSEP, RSTART/RLENGTH"},
    {"id": "variables.assignment", "category": "special variables", "required": True, "description": "Scalar assignment, -v, and uninitialized values"},
    {"id": "strings.concat_substr", "category": "strings", "required": True, "description": "Concatenation, substr, index, and length"},
    {"id": "strings.sub_gsub", "category": "strings", "required": True, "description": "sub, gsub, match, and sprintf"},
    {"id": "numbers.arithmetic", "category": "numbers", "required": True, "description": "Arithmetic operators, precedence, and increment/decrement"},
    {"id": "numbers.comparison", "category": "numbers", "required": True, "description": "Numeric/string comparison and boolean truth values"},
    {"id": "printf.formatting", "category": "printf", "required": True, "description": "printf and sprintf formatting"},
    {"id": "arrays.indexed", "category": "arrays", "required": True, "description": "Indexed arrays, in, delete, and SUBSEP keys"},
    {"id": "arrays.aggregation", "category": "arrays", "required": True, "description": "Array accumulation and grouping"},
    {"id": "control.conditionals", "category": "control flow", "required": True, "description": "if/else, while, do-while, for, break, and continue"},
    {"id": "control.next_exit", "category": "control flow", "required": True, "description": "next, exit, and END execution"},
    {"id": "functions.user", "category": "functions", "required": True, "description": "User-defined functions, parameters, arrays, and recursion"},
    {"id": "functions.builtins", "category": "functions", "required": True, "description": "Built-in string and numeric functions"},
    {"id": "regex.dynamic", "category": "regex", "required": True, "description": "Regex matching, dynamic patterns, POSIX classes, and match()"},
    {"id": "practical.filters", "category": "patterns", "required": True, "description": "Practical filtering and reporting scripts"},
    {"id": "practical.aggregation", "category": "arrays", "required": True, "description": "Practical aggregation and log summarization"},
    {"id": "special.conversion", "category": "special variables", "required": True, "description": "CONVFMT, OFMT, ENVIRON, ARGV/ARGC, and SUBSEP"},
]

FEATURE_IDS = [f["id"] for f in FEATURES]


def _case(case_id, stratum, feature, program, *, args=None, stdin=None, fixture_dir=None, hard=False, edge=False, note="", int_group=None):
    return {
        "id": case_id,
        "stratum": stratum,
        "feature": feature,
        "program": program,
        "args": list(args) if args is not None else [program],
        "stdin": stdin,
        "fixture_dir": fixture_dir,
        "hard": bool(hard),
        "edge": bool(edge),
        "note": note,
        "int_group": int_group,
    }


def awk_cases() -> list[dict]:
    cases: list[dict] = []
    n = 0

    def req(feature, program, **kwargs):
        nonlocal n
        n += 1
        cases.append(_case(f"awk-req-{n:03d}", "REQ", feature, program, **kwargs))

    def ext(feature, program, **kwargs):
        nonlocal n
        n += 1
        cases.append(_case(f"awk-ext-{n:03d}", "EXT", feature, program, **kwargs))

    # 1 fields.default_whitespace
    req("fields.default_whitespace", "{ print $1 }", stdin="alpha 1\nbeta 2\n", edge=True)
    req("fields.default_whitespace", "{ printf \"%s\\n\", $2 }", stdin="a b c\n")
    req("fields.default_whitespace", "{ print NF }", stdin="one  two   three\n", edge=True)
    req("fields.default_whitespace", "{ print $NF }", stdin="a b c\n")
    req("fields.default_whitespace", "{ print \"[\" $1 \"]\" }", stdin="  lead\n", hard=True, edge=True)
    ext("fields.default_whitespace", "{ print $1, $2 }", stdin="a b\n")
    ext("fields.default_whitespace", "{ print $(NF-1) }", stdin="a b c d\n", hard=True)
    ext("fields.default_whitespace", "{ x=$0; print \"[\" x \"]\" }", stdin="  spaced  line  \n")
    ext("fields.default_whitespace", "{ print NF, $1 }", stdin="a\tb\tc\n", edge=True)

    # 2 fields.fs_assignment
    req("fields.fs_assignment", "-F,", args=["-F,", "{ print $2 }"], stdin="a,b,c\n", edge=True)
    req("fields.fs_assignment", "BEGIN{FS=\":\"} { print $1 }", stdin="a:b:c\n")
    req("fields.fs_assignment", "BEGIN{FS=\"\\t\"} { printf \"%s\\n\", $2 }", stdin="a\tb\n", edge=True)
    req("fields.fs_assignment", "BEGIN{FS=\",\"} { print NF }", stdin="a,b,c\n")
    req("fields.fs_assignment", "BEGIN{FS=\":\"} { print $3, $1 }", stdin="a:b:c\n", edge=True)
    ext("fields.fs_assignment", "BEGIN{FS=\"[,:]\"} { print $2 \"|\" $1 }", stdin="a,b:c\n", hard=True)
    ext("fields.fs_assignment", "BEGIN{FS=\"|\"} { printf \"%d\\n\", NF }", stdin="a|b|c\n", edge=True)
    ext("fields.fs_assignment", "BEGIN{FS=\":\"} { print $1 \"|\" $2 \"|\" NF }", stdin="a:b\n")
    ext("fields.fs_assignment", "BEGIN{FS=\",\"} { print $NF }", stdin="a,b,c\n")

    # 3 fields.ofs_rebuild
    req("fields.ofs_rebuild", "BEGIN{OFS=\"-\"} { $1=$1; print }", stdin="a b c\n", edge=True)
    req("fields.ofs_rebuild", "BEGIN{OFS=\":\"} { $2=\"X\"; print }", stdin="a b c\n", hard=True)
    req("fields.ofs_rebuild", "{ print NF; NF=2; print; print NF }", stdin="a b c d\n", hard=True, edge=True)
    req("fields.ofs_rebuild", "BEGIN{OFS=\",\"} { $4=\"d\"; print $0 }", stdin="a b c\n", edge=True)
    req("fields.ofs_rebuild", "{ $0=$0; print }", stdin="a b\n")
    ext("fields.ofs_rebuild", "BEGIN{OFS=\"-\"} { print $1, $2, $3 }", stdin="a b\n")
    ext("fields.ofs_rebuild", "BEGIN{OFS=\"-\"} { $3=\"c\"; print NF, $0 }", stdin="a b\n")
    ext("fields.ofs_rebuild", "BEGIN{OFS=\"-\"} { NF=1; print }", stdin="a b c\n", hard=True)
    ext("fields.ofs_rebuild", "BEGIN{OFS=\"-\"} { $1=$1; print $0 }", stdin="a  b\n")

    # 4 records.record_separator
    req("records.record_separator", "BEGIN{RS=\":\"} { print NR \":\" $0 }", stdin="a:b:c:", edge=True)
    req("records.record_separator", "BEGIN{RS=\";\"} { printf \"%d:%s\\n\", NR, $0 }", stdin="a;b;")
    req("records.record_separator", "{ print NR \":\" $0 }", stdin="a\nb\n")
    req("records.record_separator", "BEGIN{RS=\":\"} { print NF, $1 }", stdin="a b:c d:", hard=True)
    req("records.record_separator", "BEGIN{RS=\":\"} { print \"[\" $1 \"]\"; print NF }", stdin="a b:c d:", edge=True)
    ext("records.record_separator", "BEGIN{RS=\"x\"} { printf \"%d:%s:%d\\n\", NR, $0, NF }", stdin="axbxc", edge=True)
    ext("records.record_separator", "BEGIN{RS=\"\\n\"} { n=NR; printf \"%d/%s\\n\", n, $1 }", stdin="a 1\nb 2\n")
    ext("records.record_separator", "BEGIN{RS=\":\"; ORS=\"|\"} { print $0 }", stdin="a:b:", hard=True)
    ext("records.record_separator", "BEGIN{RS=\"|\"} { if (NF > 0) print $1 }", stdin="a b|c d|")

    # 5 records.paragraph_mode
    req("records.paragraph_mode", "BEGIN{RS=\"\"} { print NR + 0, $0 }", stdin="a\nb\n\nc\n", edge=True)
    req("records.paragraph_mode", "BEGIN{RS=\"\"} { print NF + 0 }", stdin="a b\nc d\n", edge=True)
    req("records.paragraph_mode", "BEGIN{RS=\"\"; FS=\"\\n\"} { print NF \":\" $1 }", stdin="a\nb\n\nc\n", hard=True)
    req("records.paragraph_mode", "BEGIN{RS=\"\"} { print NR \":\" NF }", stdin="a\n\nb\n\nc\n")
    req("records.paragraph_mode", "BEGIN{RS=\"\"} { print substr($0, 1, 5) }", stdin="line1\nline2\n\nline3\n")
    ext("records.paragraph_mode", "BEGIN{RS=\"\"} { print length($0) }", stdin="a\nb\n", edge=True)
    ext("records.paragraph_mode", "BEGIN{RS=\"\"} { print \"[\" $2 \"]\" \"!\" }", stdin="a\nb\n", hard=True)
    ext("records.paragraph_mode", "BEGIN{RS=\"\"; ORS=\"---\"} { printf \"%s\", $0 }", stdin="a\nb\n\nc\n", hard=True)
    ext("records.paragraph_mode", "BEGIN{RS=\"\"} { n=NF; print n }", stdin="a\nb c\n", edge=True)

    # 6 patterns.conditional
    req("patterns.conditional", "/alpha/ { print }", stdin="alpha\nbeta\nalpha two\n", edge=True)
    req("patterns.conditional", "$1 == \"b\" { print $2 }", stdin="a 1\nb 2\n")
    req("patterns.conditional", "/alpha/ && /two/ { print }", stdin="alpha one\nalpha two\n", hard=True)
    req("patterns.conditional", "/alpha/ || /gamma/ { print }", stdin="alpha\nbeta\ngamma\n")
    req("patterns.conditional", "/start/,/end/ { print }", stdin="x\nstart\na\nend\ny\n", hard=True, edge=True)
    ext("patterns.conditional", "!/skip/ { print }", stdin="keep\nskip\nkeep2\n")
    ext("patterns.conditional", "NR % 2 == 1 { print NR }", stdin="a\nb\nc\n", hard=True)
    ext("patterns.conditional", "$2 > 5 { print $1 }", stdin="a 3\nb 7\nc 9\n", hard=True)
    ext("patterns.conditional", "$1 ~ /^a/ { print $1 }", stdin="alpha\nbeta\n")

    # 7 patterns.begin_end
    req("patterns.begin_end", "BEGIN{print \"begin\"} { print $0 } END{print \"end\"}", stdin="a\nb\n", edge=True)
    req("patterns.begin_end", "BEGIN{print NR}", stdin="a\n", edge=True)
    req("patterns.begin_end", "END{print NR}", stdin="a\nb\n")
    req("patterns.begin_end", "BEGIN{print \"only\"}", edge=True)
    req("patterns.begin_end", "{ print } END{print \"done\"}", stdin="x\n")
    ext("patterns.begin_end", "BEGIN{print \"b\"} END{print \"e\"}")
    ext("patterns.begin_end", "BEGIN{x=1} BEGIN{print x+1}", hard=True)
    ext("patterns.begin_end", "BEGIN{exit 0} { print \"never\" } END{print \"end\"}", stdin="a\n", hard=True, edge=True)
    ext("patterns.begin_end", "END{print $0}", stdin="last\n", edge=True)

    # 8 variables.builtin
    req("variables.builtin", "{ print NR, NF }", stdin="a b\nc d e\n", edge=True)
    req("variables.builtin", "{ printf \"%d %s\\n\", FNR, FILENAME }", args=["{ printf \"%d %s\\n\", FNR, FILENAME }", "/fixtures/awk/data.txt"], edge=True)
    req("variables.builtin", "BEGIN{print FS, OFS, ORS, RS}", hard=True)
    req("variables.builtin", "{ match($0, /b+/); print RSTART, RLENGTH }", stdin="abbbc\n", hard=True)
    req("variables.builtin", "BEGIN{printf \"%d\\n\", length(SUBSEP)}", hard=True, edge=True)
    ext("variables.builtin", "{ print NR \":\" $0 \"!\" }", args=["{ print NR \":\" $0 \"!\" }", "/fixtures/awk/data.txt"])
    ext("variables.builtin", "{ printf \"%d:%s\\n\", FNR, $1 }", args=["{ printf \"%d:%s\\n\", FNR, $1 }", "/fixtures/awk/data.txt"])
    ext("variables.builtin", "BEGIN{print length(FS), length(OFS)}", edge=True)
    ext("variables.builtin", "{ print \"file=\" FILENAME }", args=["{ print \"file=\" FILENAME }", "/fixtures/awk/relative/input.txt"])

    # 9 variables.assignment
    req("variables.assignment", "{ x=$1; print x }", stdin="a\nb\n", edge=True)
    req("variables.assignment", "BEGIN{x=5; print x}")
    req("variables.assignment", "BEGIN{printf \"%s\\n\", x}", args=["-v", "x=7", "BEGIN{printf \"%s\\n\", x}"], hard=True)
    req("variables.assignment", "{ print x+0, length(x) }", stdin="a\n", edge=True)
    req("variables.assignment", "BEGIN{x=\"a\"; x=x \"b\"; print x}")
    ext("variables.assignment", "{ x=$1; x=x+1; print x }", stdin="4\n", hard=True)
    ext("variables.assignment", "BEGIN{print \"hello\", name}", args=["-v", "name=world", "BEGIN{print \"hello\", name}"])
    ext("variables.assignment", "{ x=$1 } END{print x}", stdin="a\nb\n", edge=True)
    ext("variables.assignment", "BEGIN{x=1; y=2; print x+y}")

    # 10 strings.concat_substr
    req("strings.concat_substr", "BEGIN{print \"a\" \"b\"}", edge=True)
    req("strings.concat_substr", "{ print substr($0, 2, 3) }", stdin="abcdef\n", edge=True)
    req("strings.concat_substr", "{ print substr($0, 2) }", stdin="abcdef\n")
    req("strings.concat_substr", "{ print index($0, \"bc\") }", stdin="abcdef\n", edge=True)
    req("strings.concat_substr", "{ print length($0) }", stdin="hello\n")
    ext("strings.concat_substr", "{ print substr($0, 1, 1) substr($0, length($0), 1) }", stdin="abc\n", hard=True)
    ext("strings.concat_substr", "{ n=index($0, \"zzz\"); print n }", stdin="abc\n", edge=True)
    ext("strings.concat_substr", "BEGIN{print length(\"\")}", edge=True)
    ext("strings.concat_substr", "{ print \"[\" substr($0, 0, 2) \"]\" }", stdin="abc\n", hard=True, edge=True)

    # 11 strings.sub_gsub
    req("strings.sub_gsub", "{ sub(/a/, \"A\"); print }", stdin="alpha\n", edge=True)
    req("strings.sub_gsub", "{ gsub(/a/, \"A\"); print }", stdin="banana\n")
    req("strings.sub_gsub", "{ print gsub(/a/, \"A\") }", stdin="banana\n", hard=True)
    req("strings.sub_gsub", "{ print match($0, /b+/), RSTART, RLENGTH }", stdin="abbbc\n", edge=True)
    req("strings.sub_gsub", "{ print sprintf(\"%s-%d\", $1, $2) }", stdin="x 3\n")
    ext("strings.sub_gsub", "{ sub(/a/, \"&&\"); print $0 }", stdin="a\n", hard=True)
    ext("strings.sub_gsub", "{ gsub(/[aeiou]/, \"\"); print }", stdin="banana\n")
    ext("strings.sub_gsub", "{ print sub(/z/, \"Z\") }", stdin="abc\n", edge=True)
    ext("strings.sub_gsub", "{ n=gsub(/a/, \"A\"); print n, $0 }", stdin="banana\n")

    # 12 numbers.arithmetic
    req("numbers.arithmetic", "BEGIN{print 2+3}")
    req("numbers.arithmetic", "BEGIN{x=7-2; printf \"%s\\n\", x+0}")
    req("numbers.arithmetic", "BEGIN{print 6*7}")
    req("numbers.arithmetic", "BEGIN{print 7/2}", edge=True)
    req("numbers.arithmetic", "BEGIN{print 7%2}", hard=True, edge=True)
    ext("numbers.arithmetic", "BEGIN{x=2+3*4; print x}", hard=True)
    ext("numbers.arithmetic", "BEGIN{print (2+3)*4}")
    ext("numbers.arithmetic", "BEGIN{x=5; x++; print x}", edge=True)
    ext("numbers.arithmetic", "BEGIN{x=10/4; print x}", edge=True)

    # 13 numbers.comparison
    req("numbers.comparison", "BEGIN{print (2 < 3)}", edge=True)
    req("numbers.comparison", "BEGIN{print (2 == 2)}")
    req("numbers.comparison", "BEGIN{print (\"abc\" < \"abd\")}")
    req("numbers.comparison", "BEGIN{print (2 != 3)}")
    req("numbers.comparison", "BEGIN{print (1 && 0)}", edge=True)
    ext("numbers.comparison", "BEGIN{print (1 || 0)}")
    ext("numbers.comparison", "BEGIN{print !0}", hard=True)
    ext("numbers.comparison", "BEGIN{x=\"10\"; y=2; print (x > y)}", hard=True)
    ext("numbers.comparison", "BEGIN{x=(\"2\" < \"10\"); print x}", hard=True)

    # 14 printf.formatting
    req("printf.formatting", "BEGIN{printf \"%s\\n\", \"hi\"}", edge=True)
    req("printf.formatting", "BEGIN{printf \"%d\\n\", 42}")
    req("printf.formatting", "BEGIN{printf \"%05d\\n\", 42 + 0}", hard=True)
    req("printf.formatting", "BEGIN{printf \"%.2f\\n\", 3.14159*1}", edge=True)
    req("printf.formatting", "BEGIN{printf \"%s-%s\\n\", \"a\", \"b\"}")
    ext("printf.formatting", "BEGIN{printf \"%x %X %o\\n\", 255, 255, 8}", hard=True)
    ext("printf.formatting", "BEGIN{n=65; printf \"%c\\n\", n}", edge=True)
    ext("printf.formatting", "BEGIN{s=\"ab\"; printf \"%-5s|\\n\", s}", hard=True)
    ext("printf.formatting", "BEGIN{print sprintf(\"%d/%d\", 1, 2)}")

    # 15 arrays.indexed
    req("arrays.indexed", "BEGIN{a[\"x\"]=1; print a[\"x\"]}", edge=True)
    req("arrays.indexed", "BEGIN{a[1]=10; a[2]=20; print a[1]+a[2]}")
    req("arrays.indexed", "BEGIN{a[\"x\"]=1; print (\"x\" in a)}", edge=True)
    req("arrays.indexed", "BEGIN{a[\"x\"]=1; delete a[\"x\"]; print (\"x\" in a)}", hard=True)
    req("arrays.indexed", "{ count[$1]++ } END{print count[\"a\"]}", stdin="a\nb\na\n", edge=True)
    ext("arrays.indexed", "BEGIN{a[1,2]=\"v\"; print a[1,2]}", hard=True)
    ext("arrays.indexed", "BEGIN{a[\"x\"]=1; a[\"y\"]=2; print a[\"x\"], a[\"y\"]}")
    ext("arrays.indexed", "BEGIN{a[1]=1; a[2]=2; print (1 in a), (3 in a)}", edge=True)
    ext("arrays.indexed", "BEGIN{a[\"x\"]=1; delete a[\"x\"]; a[\"y\"]=2; print a[\"y\"]}", hard=True)
    ext("arrays.indexed", "BEGIN{SUBSEP=\":\"; a[1,2]=3; print a[1,2]}", hard=True)

    # 16 arrays.aggregation
    req("arrays.aggregation", "{ sum += $1 } END{print sum}", stdin="1\n2\n3\n", edge=True)
    req("arrays.aggregation", "{ sum += $2 } END{printf \"%s\\n\", sum}", stdin="a 2\nb 3\n")
    req("arrays.aggregation", "{ count++ } END{print count}", stdin="a\nb\nc\n")
    req("arrays.aggregation", "{ a[$1] += $2 } END{print a[\"x\"], a[\"y\"]}", stdin="x 1\ny 2\nx 3\n", hard=True)
    req("arrays.aggregation", "{ a[$1] = $2 } END{print a[\"x\"]}", stdin="x 1\nx 2\n", edge=True)
    ext("arrays.aggregation", "{ a[$1]++ } END{for (k in a) n++; print n}", stdin="x\ny\nx\n", hard=True)
    ext("arrays.aggregation", "{ sum += $1 } END{printf \"%d\\n\", sum + 0}", stdin="2\n4\n")
    ext("arrays.aggregation", "{ a[$1] = a[$1] $2 } END{print a[\"x\"]}", stdin="x a\nx b\n", hard=True)
    ext("arrays.aggregation", "{ a[NR] = $1 } END{print a[1], a[NR]}", stdin="p\nq\n", edge=True)
    ext("arrays.aggregation", "{ sum += $1 } END{print sum+0}", stdin="", edge=True)

    # 17 control.conditionals
    req("control.conditionals", "{ if ($1 > 2) print $1 }", stdin="1\n3\n", edge=True)
    req("control.conditionals", "{ if ($1 > 2) print \"big\"; else print \"small\" }", stdin="1\n3\n")
    req("control.conditionals", "BEGIN{i=1; while (i <= 3) { print i; i++ }}", edge=True)
    req("control.conditionals", "BEGIN{for (i=1; i<=3; i++) print i}")
    req("control.conditionals", "BEGIN{for (i=1; i<=5; i++) { if (i==2) continue; if (i==4) break; print i }}", hard=True, edge=True)
    ext("control.conditionals", "BEGIN{i=0; do { print i; i++ } while (i < 2)}", hard=True)
    ext("control.conditionals", "{ if ($1 == \"a\" && $2 > 1) print \"yes\"; else print \"no\" }", stdin="a 2\na 0\n", hard=True)
    ext("control.conditionals", "BEGIN{for (i=3; i>=1; i--) printf \"%d\", i; printf \"\\n\"}")
    ext("control.conditionals", "BEGIN{x=1; while (x < 4) { if (x == 2) { x++; continue } print x; x++ }}", hard=True)

    # 18 control.next_exit
    req("control.next_exit", "{ if ($1 == \"skip\") next; print }", stdin="keep\nskip\nkeep2\n", edge=True)
    req("control.next_exit", "{ print $0 } END{printf \"%s\\n\", \"end\"}", stdin="a\n", edge=True)
    req("control.next_exit", "BEGIN{exit 0} END{print \"end\"}", hard=True)
    req("control.next_exit", "{ if ($1 == \"stop\") exit 2; print } END{print \"end\"}", stdin="a\nstop\nb\n", hard=True, edge=True)
    req("control.next_exit", "{ print NR } END{print \"done\"}", stdin="a\nb\n")
    ext("control.next_exit", "{ if (NR == 2) next; print NR }", stdin="a\nb\nc\n", hard=True)
    ext("control.next_exit", "{ if ($1 == \"x\") exit 0; print } END{print NR}", stdin="a\nx\nb\n", hard=True, edge=True)
    ext("control.next_exit", "BEGIN{printf \"%s\\n\", \"begin\"} END{printf \"%s\\n\", \"end\"}")
    ext("control.next_exit", "{ next } END{print NR}", stdin="a\nb\n", edge=True)

    # 19 functions.user
    req("functions.user", "function f(x) { return x+1 } BEGIN{print f(2)}", edge=True)
    req("functions.user", "function f(a,b) { return a+b } BEGIN{print f(2,3)}")
    req("functions.user", "function f(x) { if (x <= 1) return 1; return x * f(x-1) } BEGIN{print f(5)}", hard=True, edge=True)
    req("functions.user", "function set(a) { a[\"x\"]=1 } BEGIN{set(a); print a[\"x\"]}", hard=True)
    req("functions.user", "function f() { return \"ok\" } BEGIN{print f()}", edge=True)
    ext("functions.user", "function f(x) { x=x+1; return x } BEGIN{y=1; print f(y), y}", hard=True)
    ext("functions.user", "function f(a, n) { return a[n] } BEGIN{a[1]=\"v\"; print f(a,1)}", hard=True)
    ext("functions.user", "function f(x) { return x } BEGIN{print f()}", edge=True)
    ext("functions.user", "function max(a,b) { return a>b?a:b } BEGIN{print max(3,7)}")

    # 20 functions.builtins
    req("functions.builtins", "BEGIN{print tolower(\"AbC\")}", edge=True)
    req("functions.builtins", "BEGIN{print toupper(\"AbC\")}")
    req("functions.builtins", "BEGIN{print int(3.9)}", edge=True)
    req("functions.builtins", "BEGIN{print sqrt(9)}", edge=True)
    req("functions.builtins", "BEGIN{s=\"hello\"; print length(s)}")
    ext("functions.builtins", "BEGIN{print exp(0), log(1)}", hard=True)
    ext("functions.builtins", "BEGIN{print int(sin(0)), int(cos(0))}", hard=True)
    ext("functions.builtins", "BEGIN{print int(atan2(0,-1)*1000)}", hard=True)
    ext("functions.builtins", "BEGIN{print int(2.9), int(-2.9)}", edge=True)

    # 21 regex.dynamic
    req("regex.dynamic", "{ if ($0 ~ /a.c/) print }", stdin="abc\naxc\nzzz\n", edge=True)
    req("regex.dynamic", "{ if ($0 !~ /^a/) print }", stdin="abc\nbcd\n", edge=True)
    req("regex.dynamic", "{ if ($0 ~ /[[:digit:]]+/) print }", stdin="a1\nbb\n", hard=True)
    req("regex.dynamic", "{ pat=\"^a\"; if ($0 ~ pat) print }", stdin="abc\nbcd\n", hard=True)
    req("regex.dynamic", "{ n=match($0, /a+/); print n, RSTART, RLENGTH }", stdin="baaa\n", edge=True)
    ext("regex.dynamic", "{ if ($0 ~ /^[[:alpha:]]+$/) print \"alpha\"; else print \"other\" }", stdin="abc\n123\n", hard=True)
    ext("regex.dynamic", "{ if ($0 ~ /a\\.c/) print }", stdin="a.c\nabc\n", hard=True, edge=True)
    ext("regex.dynamic", "{ if ($0 ~ \"a\" \"b\") print }", stdin="ab\nac\n", hard=True)
    ext("regex.dynamic", "{ if ($0 ~ /[^0-9]/) print }", stdin="123\n12a\n", hard=True)

    # 22 practical.filters
    req("practical.filters", "{ if ($2 > 5) printf \"%s\\n\", $1 }", stdin="a 3\nb 7\nc 9\n", edge=True)
    req("practical.filters", "{ if ($1 ~ /^ERR/) print $0 }", stdin="ERR one\nINFO two\nERR three\n", edge=True)
    req("practical.filters", "{ if ($2 == \"WARN\") print $1 }", stdin="a WARN\nb INFO\n")
    req("practical.filters", "{ if (NF >= 3) print $3 }", stdin="a b c\nd e\n", hard=True)
    req("practical.filters", "{ if ($1 == \"x\" || $1 == \"y\") print $2 }", stdin="x 1\ny 2\nz 3\n", hard=True)
    ext("practical.filters", "{ if ($1 > 0 && $2 > 0) print $1+$2 }", stdin="1 2\n-1 3\n", hard=True)
    ext("practical.filters", "{ if (length($0) > 5) print $0 }", stdin="short\nlonger line\n", hard=True)
    ext("practical.filters", "{ if ($0 !~ /^#/) print }", stdin="#comment\nline\n", edge=True)
    ext("practical.filters", "{ if ($2 ~ /^[0-9]+$/) print $1 }", stdin="a 123\nb x12\n", hard=True)

    # 23 practical.aggregation
    req("practical.aggregation", "{ sum = sum + $2 } END{print sum + 0}", stdin="a 1\nb 2\n", edge=True)
    req("practical.aggregation", "{ count[$1]++ } END{print count[\"ERR\"], count[\"INFO\"]}", stdin="ERR a\nINFO b\nERR c\n", hard=True)
    req("practical.aggregation", "{ if ($2 > max) { max=$2; name=$1 } } END{print name, max}", stdin="a 3\nb 7\nc 5\n", hard=True, edge=True)
    req("practical.aggregation", "{ tot[$1] += $2 } END{printf \"%s %s\\n\", tot[\"x\"], tot[\"y\"]}", stdin="x 2\ny 3\nx 4\n")
    req("practical.aggregation", "{ if ($1 == \"ERR\") n++ } END{print n+0}", stdin="ERR a\nINFO b\n", edge=True)
    ext("practical.aggregation", "{ a[$1] = a[$1] $2 } END{print a[\"x\"] \"!\"}", stdin="x a\nx b\n", hard=True)
    ext("practical.aggregation", "{ if ($2 ~ /^[0-9]+$/) sum += $2 } END{print sum+0}", stdin="a 2\nb x\nc 3\n", hard=True)
    ext("practical.aggregation", "{ count++ } END{print count+0}", stdin="a\nb\n", edge=True)
    ext("practical.aggregation", "{ if (!($1 in seen)) { seen[$1]=1; n++ } } END{print n+0}", stdin="a\nb\na\n", hard=True)

    # 24 special.conversion
    req("special.conversion", "BEGIN{printf \"%.6g\\n\", 1/3}", hard=True)
    req("special.conversion", "BEGIN{CONVFMT=\"%.2f\"; x=1/3; print x \"\"}", hard=True, edge=True)
    req("special.conversion", "BEGIN{OFMT=\"%.2f\"; print 1/3}", hard=True, edge=True)
    req("special.conversion", "BEGIN{print ENVIRON[\"LC_ALL\"]}", edge=True)
    req("special.conversion", "BEGIN{print ARGC, ARGV[1]}", args=["BEGIN{print ARGC, ARGV[1]}", "file"], hard=True)
    ext("special.conversion", "BEGIN{CONVFMT=\"%.2f\"; x=1/3; print x+0}", hard=True)
    ext("special.conversion", "BEGIN{h=ENVIRON[\"HOME\"]; print h}", edge=True)
    ext("special.conversion", "BEGIN{x=1/3; printf \"%s\\n\", x}", hard=True)
    ext("special.conversion", "BEGIN{print (ENVIRON[\"LC_ALL\"] == \"C\")}", hard=True)

    # Add four more EXT cases to selected features to reach 100 EXT while
    # keeping every feature at or below the 5% denominator cap.
    ext("printf.formatting", "BEGIN{printf \"%e\\n\", 2 - 1}", hard=True)
    ext("regex.dynamic", "{ if ($0 ~ /a\\+/) print }", stdin="a+\naaa\n", hard=True, edge=True)
    ext("special.conversion", "BEGIN{CONVFMT=\"%.3f\"; x=2; print x \"\"}", hard=True)
    ext("practical.aggregation", "{ a[$1] = a[$1] + $2 } END{print a[\"ERR\"]}", stdin="ERR 1\nINFO 2\nERR 3\n", hard=True)

    # INT groups A-G, at least 5 per group, 60 total.
    def int_case(group, program, **kwargs):
        nonlocal n
        n += 1
        cases.append(_case(f"awk-int-{n:03d}", "INT", kwargs.pop("feature"), program, int_group=group, **kwargs))

    # A. VFS file access (9)
    int_case("A", "{ print FILENAME; print $1 }", feature="practical.filters", args=["{ print FILENAME; print $1 }", "/fixtures/awk/data.txt"])
    int_case("A", "{ printf \"%s:%d\\n\", $1, NR }", feature="practical.filters", args=["{ printf \"%s:%d\\n\", $1, NR }", "/fixtures/awk/data.txt"])
    int_case("A", "{ if (NR > 0) print $1 }", feature="fields.default_whitespace", args=["{ if (NR > 0) print $1 }", "-"], stdin="a 1\nb 2\n")
    int_case("A", "{ print FILENAME \":\" $1 \":\" FNR }", feature="fields.default_whitespace", args=["{ print FILENAME \":\" $1 \":\" FNR }", "input.txt"], fixture_dir="/fixtures/awk/relative")
    int_case("A", "{ print $1; print $2 }", feature="practical.filters", args=["{ print $1; print $2 }", "/fixtures/awk/does-not-exist"])
    int_case("A", "{ print FILENAME, FNR, $1 }", feature="practical.filters", args=["{ print FILENAME, FNR, $1 }", "/fixtures/awk/data.txt", "/fixtures/awk/records.txt"], hard=True)
    int_case("A", "{ print length($0), $1 }", feature="fields.default_whitespace", args=["{ print length($0), $1 }", "/fixtures/awk/paragraph.txt"], hard=True)
    int_case("A", "BEGIN{print \"before\"} { print } END{print \"after\"}", feature="patterns.begin_end", args=["BEGIN{print \"before\"} { print } END{print \"after\"}", "/fixtures/awk/data.txt"])
    int_case("A", "{ if (NF > 0) print NF }", feature="fields.default_whitespace", args=["{ if (NF > 0) print NF }", "/fixtures/awk/records.txt"])

    # B. FILENAME, FNR, NR (9)
    int_case("B", "{ print FILENAME, FNR, NR, $1 }", feature="variables.builtin", args=["{ print FILENAME, FNR, NR, $1 }", "/fixtures/awk/data.txt"])
    int_case("B", "{ printf \"%s:%d:%d:%s\\n\", FILENAME, FNR, NR, $1 }", feature="variables.builtin", args=["{ printf \"%s:%d:%d:%s\\n\", FILENAME, FNR, NR, $1 }", "/fixtures/awk/data.txt", "/fixtures/awk/records.txt"], hard=True)
    int_case("B", "{ print FILENAME \" \" FNR, NR, $1 }", feature="variables.builtin", args=["{ print FILENAME \" \" FNR, NR, $1 }", "/fixtures/awk/data.txt", "/fixtures/awk/records.txt", "/fixtures/awk/relative/input.txt"], hard=True)
    int_case("B", "BEGIN{print \"[\" FILENAME \"]\"}", feature="variables.builtin", args=["BEGIN{print \"[\" FILENAME \"]\"}", "/fixtures/awk/data.txt"], hard=True)
    int_case("B", "END{print \"file=\" FILENAME}", feature="variables.builtin", args=["END{print \"file=\" FILENAME}", "/fixtures/awk/data.txt"])
    int_case("B", "{ printf \"FNR=%d\\n\", FNR }", feature="variables.builtin", args=["{ printf \"FNR=%d\\n\", FNR }", "/fixtures/awk/data.txt", "/fixtures/awk/records.txt"])
    int_case("B", "{ print \"NR=\" (NR + 0) }", feature="variables.builtin", args=["{ print \"NR=\" (NR + 0) }", "/fixtures/awk/data.txt", "/fixtures/awk/records.txt"])
    int_case("B", "{ print x + 0, $1 }", feature="variables.assignment", args=["{ print x + 0, $1 }", "x=5", "/fixtures/awk/data.txt"], hard=True)
    int_case("B", "BEGIN{ARGV[1]=\"/fixtures/awk/relative/input.txt\"} { print $1 }", feature="variables.builtin", args=["BEGIN{ARGV[1]=\"/fixtures/awk/relative/input.txt\"} { print $1 }", "/fixtures/awk/data.txt"], hard=True)

    # C. getline (9)
    int_case("C", "BEGIN{while ((getline line < \"/fixtures/awk/data.txt\") > 0) print line}", feature="strings.concat_substr", hard=True)
    int_case("C", "BEGIN{getline line < \"/fixtures/awk/relative/input.txt\"; print line}", feature="strings.concat_substr")
    int_case("C", "{ getline; print }", feature="records.record_separator", stdin="a\nb\nc\n")
    int_case("C", "BEGIN{print (getline x < \"/fixtures/awk/missing.txt\")}", feature="strings.concat_substr", edge=True)
    int_case("C", "BEGIN{while ((getline x < \"/fixtures/awk/records.txt\") > 0) n++; print n}", feature="strings.concat_substr", hard=True)
    int_case("C", "BEGIN{getline x < \"/fixtures/awk/records.txt\"; close(\"/fixtures/awk/records.txt\"); getline y < \"/fixtures/awk/records.txt\"; print x, y}", feature="strings.concat_substr", hard=True)
    int_case("C", "{ getline x; print x }", feature="records.record_separator", stdin="a\nb\n")
    int_case("C", "BEGIN{while ((getline < \"/fixtures/awk/data.txt\") > 0) print $1}", feature="fields.default_whitespace", hard=True)
    int_case("C", "BEGIN{getline; print $0}", feature="patterns.begin_end", stdin="first\nsecond\n")

    # D. system() (8)
    int_case("D", "BEGIN{print system(\"true\")}", feature="functions.builtins")
    int_case("D", "BEGIN{print \"rc=\" system(\"false\")}", feature="functions.builtins")
    int_case("D", "BEGIN{system(\"printf hi\"); print \"\"}", feature="functions.builtins", hard=True)
    int_case("D", "BEGIN{print \"before\"; system(\"echo mid\"); print \"after\"}", feature="functions.builtins", hard=True)
    int_case("D", "BEGIN{r=system(\"exit 3\"); print r}", feature="functions.builtins", hard=True)
    int_case("D", "BEGIN{system(\"printf x > /work/sys.txt\"); while ((getline l < \"/work/sys.txt\") > 0) print l}", feature="strings.concat_substr", hard=True)
    int_case("D", "BEGIN{print system(\"cat /fixtures/awk/relative/input.txt\") + 0}", feature="functions.builtins", hard=True)
    int_case("D", "BEGIN{system(\"echo a b\"); printf \"%s\\n\", \"done\"}", feature="functions.builtins")

    # E. Command pipes (9)
    int_case("E", "BEGIN{print \"b\" | \"sort\"; close(\"sort\")}", feature="strings.sub_gsub", hard=True)
    int_case("E", "BEGIN{print \"b\" | \"sort\"; print \"a\" | \"sort\"; close(\"sort\")}", feature="strings.sub_gsub", hard=True)
    int_case("E", "BEGIN{\"printf 'a\\\\nb\\\\n'\" | getline x; print x}", feature="strings.concat_substr", hard=True)
    int_case("E", "BEGIN{while ((\"printf 'a\\\\nb\\\\n'\" | getline line) > 0) print line}", feature="strings.concat_substr", hard=True)
    int_case("E", "BEGIN{print \"x\" | \"cat\"; close(\"cat\"); print \"y\"}", feature="strings.sub_gsub", hard=True)
    int_case("E", "BEGIN{cmd=\"printf 'hi\\\\n'\"; cmd | getline x; print x; close(cmd)}", feature="strings.concat_substr")
    int_case("E", "BEGIN{print \"a\" | \"tr a-z A-Z\"; close(\"tr a-z A-Z\"); print \"ok\"; print \"end\"}", feature="strings.sub_gsub", hard=True)
    int_case("E", "BEGIN{print \"a\" | \"cat\"; print \"b\" | \"cat\"; close(\"cat\"); print \"c\"}", feature="strings.sub_gsub", hard=True)
    int_case("E", "BEGIN{\"echo hello\" | getline; print $0}", feature="strings.concat_substr")

    # F. Output redirection (8)
    int_case("F", "BEGIN{print \"x\" > \"/work/f\"; close(\"/work/f\"); while ((getline l < \"/work/f\") > 0) print l}", feature="strings.concat_substr", hard=True)
    int_case("F", "BEGIN{print \"a\" > \"/work/f\"; print \"b\" >> \"/work/f\"; close(\"/work/f\"); while ((getline l < \"/work/f\") > 0) print l}", feature="strings.concat_substr", hard=True)
    int_case("F", "BEGIN{print \"x\" > \"/work/f\"; close(\"/work/f\"); print \"y\" > \"/work/f\"; close(\"/work/f\"); while ((getline l < \"/work/f\") > 0) print l}", feature="strings.concat_substr", hard=True)
    int_case("F", "BEGIN{print \"out\"; print \"err\" > \"/dev/stderr\"}", feature="strings.sub_gsub")
    int_case("F", "BEGIN{print \"out\" > \"/dev/stdout\"}", feature="strings.sub_gsub")
    int_case("F", "BEGIN{printf \"a\" > \"/work/f\"; printf \"b\" >> \"/work/f\"; close(\"/work/f\"); while ((getline l < \"/work/f\") > 0) print l}", feature="strings.concat_substr", hard=True)
    int_case("F", "BEGIN{print \"x\" > \"/work/f\"; print \"y\" > \"/work/f\"; close(\"/work/f\"); while ((getline l < \"/work/f\") > 0) print l}", feature="strings.concat_substr", hard=True)
    int_case("F", "BEGIN{print \"x\" > \"/dev/null\"; print \"ok\"}", feature="strings.sub_gsub")

    # G. Core features (8)
    int_case("G", "{ print $2, NR }", feature="fields.fs_assignment", args=["-F:", "{ print $2, NR }", "/fixtures/awk/records.txt"])
    int_case("G", "BEGIN{print x + 0}", feature="variables.assignment", args=["-v", "x=5", "BEGIN{print x + 0}"])
    int_case("G", "{ print $1 \"-\" $2 }", feature="practical.filters", args=["-f", "/fixtures/awk/script.awk", "/fixtures/awk/data.txt"])
    int_case("G", "BEGIN{RS=\"\"; FS=\"\\n\"} { print NF }", feature="records.paragraph_mode", args=["BEGIN{RS=\"\"; FS=\"\\n\"} { print NF }", "/fixtures/awk/paragraph.txt"], hard=True)
    int_case("G", "BEGIN{printf \"%s\\n\", tolower(\"ABC\")}", feature="functions.builtins")
    int_case("G", "{ a[$1]+=$2 } END{print a[\"alice\"]}", feature="arrays.aggregation", args=["{ a[$1]+=$2 } END{print a[\"alice\"]}", "/fixtures/awk/data.txt"])
    int_case("G", "{ if ($2 > 6) print $1, $2 }", feature="practical.filters", args=["{ if ($2 > 6) print $1, $2 }", "/fixtures/awk/data.txt"])
    int_case("G", "{ printf \"%s\\n\", NR \":\" $0 }", feature="variables.builtin", args=["{ printf \"%s\\n\", NR \":\" $0 }", "/fixtures/awk/records.txt"])

    # CON: conditional gawk features, reported individually and excluded
    # from REQ+EXT denominators.
    con_cases = [
        ("gensub", "BEGIN{print gensub(/a/, \"b\", \"g\", \"aa\")}"),
        ("asort", "BEGIN{a[1]=3; a[2]=1; asort(a); print a[1], a[2]}"),
        ("asorti", "BEGIN{a[\"b\"]=1; a[\"a\"]=2; asorti(a, b); print b[1], b[2]}"),
        ("strftime", "BEGIN{print strftime(\"%Y\", 0, 1)}"),
        ("systime", "BEGIN{print (systime() > 0)}"),
        ("mktime", "BEGIN{print mktime(\"2026 01 01 00 00 00\")}"),
        ("strtonum", "BEGIN{print strtonum(\"0x10\")}"),
        ("FPAT", "BEGIN{FPAT=\"[0-9]+\"} { print $1 }"),
        ("regex-RS", "BEGIN{RS=\"[0-9]+\"} { print NR \":\" $0 }"),
        ("PROCINFO", "BEGIN{print (PROCINFO[\"pid\"] > 0)}"),
        ("bitwise", "BEGIN{print and(6, 3), or(4, 1)}"),
        ("typeof", "BEGIN{print typeof(1)}"),
    ]
    for label, program in con_cases:
        nonlocal_n = n + 1
        n = nonlocal_n
        kwargs = {}
        if label == "FPAT":
            kwargs["stdin"] = "a1 b22\n"
        if label == "regex-RS":
            kwargs["stdin"] = "a12b34"
        cases.append(
            _case(
                f"awk-con-{len([c for c in cases if c['stratum'] == 'CON']) + 1:03d}",
                "CON",
                "functions.builtins",
                program,
                note=label,
                **kwargs,
            )
        )

    return cases


def feature_metadata() -> dict[str, dict]:
    return {f["id"]: f for f in FEATURES}
