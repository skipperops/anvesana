#!/usr/bin/env python3
"""Deterministic shell corpus specifications (T02).

The conformance corpus uses dash and bash as independent oracles. The
bash-extras subcorpus uses bash only. Every case is a self-contained POSIX
or Bash script run with `-c` in the isolated oracle container.
"""

from __future__ import annotations


def _case(case_id, feature, code, *, stdin=None, hard=False, edge=False, note=""):
    return {
        "id": case_id,
        "group": "shell-conformance",
        "feature": feature,
        "code": code,
        "stdin": stdin,
        "hard": hard,
        "edge": edge,
        "note": note,
    }


def _bash_case(case_id, feature, code, *, stdin=None, hard=False, edge=False, note=""):
    return {
        "id": case_id,
        "group": "bash-extras",
        "feature": feature,
        "code": code,
        "stdin": stdin,
        "hard": hard,
        "edge": edge,
        "note": note,
    }


def conformance_cases() -> list[dict]:
    cases: list[dict] = []
    n = 0

    def add(feature, code, **kwargs):
        nonlocal n
        n += 1
        cases.append(_case(f"shell-{n:03d}", feature, code, **kwargs))

    # Quoting, words, and basic expansion.
    for i, value in enumerate(
        ["hello", "two words", "a'b", 'a"b', "a\\b", "", "  spaced  "], start=1
    ):
        quoted = value.replace("\\", "\\\\").replace("'", "'\\''")
        add(
            "quoting",
            f"printf '<%s>\\n' '{quoted}'",
            hard=(i >= 4),
            edge=(i == 1 or i == 4),
            note="single-quoted literal",
        )
    for i, value in enumerate(["hello", "two words", 'a"b', "$HOME", "a\\b"], start=1):
        # Values are supplied through a shell variable to avoid host expansion.
        escaped = value.replace("\\", "\\\\").replace('"', '\\"').replace("$", "\\$")
        add(
            "quoting",
            f'v="{escaped}"; printf "<%s>\\n" "$v"',
            hard=(i >= 3),
            edge=(i == 4),
        )
    for i, word in enumerate(["alpha", "beta", "gamma", "delta"], start=1):
        add("positional-parameters", f"set -- {word} two three; printf '%s %s %s %s\\n' \"$#\" \"$1\" \"$2\" \"$3\"")
    add("positional-parameters", "set -- a b c; shift 2; printf '%s:%s\\n' \"$#\" \"$1\"")
    add("positional-parameters", "set -- a b c; for x in \"$@\"; do printf '[%s]' \"$x\"; done; printf '\\n'")
    add("positional-parameters", "set -- 'a b' c; printf '%s\\n' \"$@\"")
    add("positional-parameters", "set -- 'a b' c; printf '%s\\n' $*", edge=True)
    add("positional-parameters", "f() { printf '%s:%s\\n' \"$#\" \"$*\"; }; f one 'two three' four")
    add("positional-parameters", "f() { printf '%s\\n' \"$@\"; }; f a b c")

    # Variables, assignment, and expansion.
    add("variables", "x=42; printf '%s\\n' \"$x\"")
    add("variables", "x=one; y=two; printf '%s-%s\\n' \"$x\" \"$y\"")
    add("variables", "x=; printf '<%s>\\n' \"${x:-default}\"")
    add("variables", "unset x; printf '<%s>\\n' \"${x-default}\"")
    add("variables", "x=; printf '<%s>\\n' \"${x-default}\"", edge=True)
    add("variables", "unset x; printf '<%s>\\n' \"${x:=assigned}\"; printf '%s\\n' \"$x\"", hard=True)
    add("variables", "x=abc; printf '%s\\n' \"${#x}\"")
    add("variables", "x=abcdef; printf '%s\\n' \"${x#a}\" \"${x##a*}\" \"${x%b*}\" \"${x%%b*}\"")
    add("variables", "x=abcdef; printf '%s\\n' \"${x##*c}\" \"${x%%c*}\"", hard=True)
    add("variables", "x=abcabc; printf '%s\\n' \"${x#a*c}\" \"${x##a*c}\"", edge=True)
    add("variables", "x=hello; printf '%s\\n' \"${x:-fallback}\" \"${x:+present}\"")
    add("variables", "unset x; printf '%s\\n' \"${x:+present}\"")
    add("variables", "x=hello; printf '%s\\n' \"prefix-${x}-suffix\"")
    add("variables", "readonly x=7; printf '%s\\n' \"$x\"")
    add("variables", "x=1; unset x; printf '<%s>\\n' \"$x\"")
    add("variables", "x=1; x=2; printf '%s\\n' \"$x\"")
    add("variables", "a=1 b=2; printf '%s %s\\n' \"$a\" \"$b\"")
    add("variables", "x='a b'; printf '%s\\n' \"$x\"; printf '%s\\n' $x", edge=True)
    add("variables", "x=abc; printf '%s\\n' \"${x}${x}\"")

    # Arithmetic.
    for i, expr in enumerate(
        [
            "2+3",
            "7-2",
            "6*7",
            "7/2",
            "7%2",
            "2+3*4",
            "(2+3)*4",
            "2*2*2",
            "1+2+3+4",
            "10-3-2",
            "0",
            "1",
        ],
        start=1,
    ):
        add("arithmetic", f"printf '%s\\n' \"$(({expr}))\"", hard=(i in (5, 8, 10)), edge=(i in (5, 8)))
    add("arithmetic", "x=5; printf '%s\\n' \"$((x + 2))\"")
    add("arithmetic", "x=5; y=3; printf '%s\\n' \"$((x * y))\"")
    add("arithmetic", "x=5; x=$((x + 1)); printf '%s\\n' \"$x\"")
    add("arithmetic", "i=1; i=$((i + 1)); printf '%s\\n' \"$i\"")
    add("arithmetic", "printf '%s\\n' \"$((1 == 1))\" \"$((1 != 1))\" \"$((2 > 1))\"")
    add("arithmetic", "printf '%s\\n' \"$((1 && 0))\" \"$((0 || 2))\" \"$((!0))\"", hard=True)
    add("arithmetic", "x=3; printf '%s\\n' \"$((x > 2 ? 10 : 20))\"", hard=True)
    add("arithmetic", "x=10; printf '%s\\n' \"$((x += 5))\" \"$x\"", edge=True)

    # test / [ / conditional.
    add("test-builtin", "test 1 -eq 1; printf '%s\\n' \"$?\"")
    add("test-builtin", "test 1 -ne 2; printf '%s\\n' \"$?\"")
    add("test-builtin", "test abc = abc; printf '%s\\n' \"$?\"")
    add("test-builtin", "test abc != def; printf '%s\\n' \"$?\"")
    add("test-builtin", "test -n hello; printf '%s\\n' \"$?\"")
    add("test-builtin", "test -z ''; printf '%s\\n' \"$?\"")
    add("test-builtin", "[ 3 -gt 2 ] && printf 'yes\\n' || printf 'no\\n'")
    add("test-builtin", "[ 3 -lt 2 ] && printf 'yes\\n' || printf 'no\\n'")
    add("test-builtin", "[ -n '' ] && printf 'yes\\n' || printf 'no\\n'")
    add("test-builtin", "test -f /fixtures/inputs/shell_missing 2>/dev/null; printf '%s\\n' \"$?\"")
    add("test-builtin", "test -e /fixtures/inputs/shell_missing; printf '%s\\n' \"$?\"")
    add("test-builtin", "test ! -e /fixtures/inputs/shell_missing; printf '%s\\n' \"$?\"", hard=True)

    # if / case / loops.
    add("control-flow", "if true; then printf 'yes\\n'; else printf 'no\\n'; fi")
    add("control-flow", "if false; then printf 'yes\\n'; else printf 'no\\n'; fi")
    add("control-flow", "if false; then printf 'a\\n'; elif true; then printf 'b\\n'; else printf 'c\\n'; fi")
    add("control-flow", "x=2; if [ \"$x\" -eq 1 ]; then printf 'one\\n'; elif [ \"$x\" -eq 2 ]; then printf 'two\\n'; else printf 'other\\n'; fi")
    add("control-flow", "for x in a b c; do printf '%s\\n' \"$x\"; done")
    add("control-flow", "for x in 1 2 3 4; do if [ \"$x\" -eq 2 ]; then continue; fi; printf '%s\\n' \"$x\"; done")
    add("control-flow", "for x in 1 2 3 4; do if [ \"$x\" -eq 3 ]; then break; fi; printf '%s\\n' \"$x\"; done")
    add("control-flow", "i=1; while [ \"$i\" -le 3 ]; do printf '%s\\n' \"$i\"; i=$((i + 1)); done")
    add("control-flow", "i=1; until [ \"$i\" -gt 3 ]; do printf '%s\\n' \"$i\"; i=$((i + 1)); done")
    add("control-flow", "i=0; while true; do i=$((i + 1)); if [ \"$i\" -eq 4 ]; then break; fi; done; printf '%s\\n' \"$i\"")
    add("control-flow", "for x in a b c; do case \"$x\" in a) printf 'A\\n';; b) printf 'B\\n';; *) printf 'X\\n';; esac; done")
    add("control-flow", "case foo in f*) printf 'starts-f\\n';; *) printf 'other\\n';; esac")
    add("control-flow", "case bar in f*) printf 'starts-f\\n';; *) printf 'other\\n';; esac")
    add("control-flow", "case abc in a|b) printf 'ab\\n';; a*) printf 'a-star\\n';; esac", edge=True)
    add("control-flow", "for x in a b c; do for y in 1 2; do printf '%s%s ' \"$x\" \"$y\"; done; done; printf '\\n'")
    add("control-flow", "x=1; while [ \"$x\" -le 2 ]; do for y in a b; do printf '%s%s\\n' \"$x\" \"$y\"; done; x=$((x + 1)); done")
    add("control-flow", "for x in a b; do [ \"$x\" = b ] && break; printf '%s\\n' \"$x\"; done")
    add("control-flow", "for x in a b; do [ \"$x\" = a ] && continue; printf '%s\\n' \"$x\"; done")

    # Functions.
    add("functions", "greet() { printf 'hello %s\\n' \"$1\"; }; greet world")
    add("functions", "add() { printf '%s\\n' \"$(( $1 + $2 ))\"; }; add 2 3")
    add("functions", "f() { printf 'a\\n'; return 0; }; f; printf 'b\\n'")
    add("functions", "f() { printf 'a\\n'; return 3; }; f; printf '%s\\n' \"$?\"")
    add("functions", "f() { local x=1; printf '%s\\n' \"$x\"; }; x=2; f; printf '%s\\n' \"$x\"", hard=True)
    add("functions", "f() { x=changed; }; x=old; f; printf '%s\\n' \"$x\"")
    add("functions", "f() { printf '%s\\n' \"$#\"; }; f a b c")
    add("functions", "f() { g() { printf 'inner\\n'; }; g; }; f")
    add("functions", "f() { printf '%s\\n' \"${1:-default}\"; }; f; f value")
    add("functions", "fact() { if [ \"$1\" -le 1 ]; then printf '1'; else printf '%s' \"$(( $1 * $(fact $(( $1 - 1 ))) ))\"; fi; }; fact 5", hard=True, edge=True)
    add("functions", "f() { echo before; return; echo after; }; f")
    add("functions", "f() { printf '%s\\n' \"$@\"; }; f one two three")

    # Redirection and files.
    add("redirection", "printf 'hello\\n' > /work/f; cat /work/f")
    add("redirection", "printf 'a\\n' > /work/f; printf 'b\\n' >> /work/f; cat /work/f")
    add("redirection", "printf 'x\\ny\\n' > /work/f; wc -l < /work/f")
    add("redirection", "printf 'abc\\n' > /work/f; cat < /work/f")
    add("redirection", "printf 'a\\n' > /work/f; printf 'b\\n' >> /work/f; cat /work/f")
    add("redirection", "printf 'old\\n' > /work/f; printf 'new\\n' > /work/f; cat /work/f")
    add("redirection", "printf 'out\\n'; printf 'err\\n' >&2; printf 'done\\n'", edge=True)
    add("redirection", "printf 'out\\n'; printf 'err\\n' >&2; printf 'done\\n' 2>/dev/null")
    add("redirection", "printf 'out\\n'; printf 'err\\n' >&2; printf 'done\\n' 2>&1")
    add("redirection", "printf 'a\\n' > /work/f; printf 'b\\n' >> /work/f; printf 'c\\n' > /work/f; cat /work/f")
    add("redirection", "printf 'one\\ntwo\\n' > /work/f; while IFS= read -r line; do printf '[%s]\\n' \"$line\"; done < /work/f")
    add("redirection", "cat > /work/f <<'EOF'\nline one\nline two\nEOF\ncat /work/f", edge=True)
    add("redirection", "cat > /work/f <<EOF\nvalue=$((2+3))\nEOF\ncat /work/f", hard=True, edge=True)
    add("redirection", "cat <<'EOF'\na\nb\nEOF", edge=True)
    add("redirection", "printf 'a\\nb\\n' > /work/f; cat /work/f; rm /work/f; test ! -e /work/f; printf '%s\\n' \"$?\"")
    add("redirection", "mkdir -p /work/d; printf 'x\\n' > /work/d/f; cat /work/d/f")
    add("redirection", "printf 'x\\n' > /work/f; cp /work/f /work/g; cat /work/g")
    add("redirection", "printf 'x\\n' > /work/f; mv /work/f /work/g; cat /work/g; test ! -e /work/f; printf '%s\\n' \"$?\"")
    add("redirection", "printf 'a\\nb\\n' > /work/f; grep b /work/f")
    add("redirection", "printf 'a\\nb\\n' > /work/f; sed 's/a/A/' /work/f")
    add("redirection", "printf 'a\\nb\\n' > /work/f; cut -c1 /work/f")
    add("redirection", "printf 'a\\nb\\n' > /work/f; wc -l /work/f")
    add("redirection", "printf 'a\\nb\\n' > /work/f; cat /work/f | sort -r")
    add("redirection", "printf 'b\\na\\n' > /work/f; sort /work/f > /work/g; cat /work/g")
    add("redirection", "printf 'x\\n' > /work/f; cat /work/f /work/f")
    add("redirection", "printf 'x\\n' > /work/f; cat /work/f 2>/dev/null; printf '%s\\n' \"$?\"")
    add("redirection", "cat /work/does-not-exist 2>/dev/null; printf '%s\\n' \"$?\"")
    add("redirection", "cat /work/does-not-exist 2>/dev/null || printf 'missing\\n'")

    # Pipes, subshells, command substitution.
    add("pipelines", "printf 'b\\na\\n' | sort")
    add("pipelines", "printf 'a\\nb\\nc\\n' | grep b")
    add("pipelines", "printf 'a\\nb\\nc\\n' | wc -l")
    add("pipelines", "printf 'a\\nb\\n' | cat | cat")
    add("pipelines", "printf 'abc\\n' | cut -c2")
    add("pipelines", "printf 'a b\\n' | tr ' ' '-'")
    add("pipelines", "printf '3\\n1\\n2\\n' | sort -n")
    add("pipelines", "printf 'a\\na\\nb\\n' | uniq")
    add("pipelines", "printf 'a\\na\\nb\\n' | uniq -c")
    add("pipelines", "printf 'x\\ny\\n' | head -n 1")
    add("pipelines", "printf 'x\\ny\\n' | tail -n 1")
    add("pipelines", "printf 'a\\nb\\n' | sed 's/a/A/'")
    add("pipelines", "printf 'a\\nb\\n' | grep -v a")
    add("pipelines", "printf 'a\\nb\\n' | grep -c .")
    add("pipelines", "printf 'a\\nb\\n' | grep -n b")
    add("pipelines", "seq 1 5 | tail -n 2")
    add("pipelines", "seq 1 5 | head -n 2")
    add("pipelines", "seq 1 3 | tr '\\n' ' '; printf '\\n'")
    add("pipelines", "printf 'a b c\\n' | awk '{print $2}'")
    add("pipelines", "printf 'a b c\\n' | awk '{print NF}'")
    add("pipelines", "x=$(printf 'hello\\n'); printf '[%s]\\n' \"$x\"")
    add("pipelines", "x=$(printf 'a b\\n'); printf '%s\\n' $x", edge=True)
    add("pipelines", "x=$(printf 'a b\\n'); printf '%s\\n' \"$x\"")
    add("pipelines", "x=`printf 'backtick\\n'`; printf '%s\\n' \"$x\"")
    add("pipelines", "x=$(printf 'a\\nb\\n' | wc -l); printf '%s\\n' \"$x\"")
    add("pipelines", "(x=inner; printf '%s\\n' \"$x\"); printf '%s\\n' \"${x:-outer}\"")
    add("pipelines", "x=outer; (x=inner); printf '%s\\n' \"$x\"")
    add("pipelines", "(printf 'a\\n'; printf 'b\\n') | wc -l")
    add("pipelines", "printf 'a\\nb\\n' | while IFS= read -r line; do printf '[%s]\\n' \"$line\"; done")
    add("pipelines", "printf 'a b\\nc d\\n' | while read -r x y; do printf '%s=%s\\n' \"$x\" \"$y\"; done")
    add("pipelines", "printf 'a\\nb\\n' | while read -r line; do printf '%s\\n' \"$line\"; done | sort -r")

    # printf and read.
    add("printf", "printf '%s\\n' hello")
    add("printf", "printf '%s %s\\n' a b")
    add("printf", "printf '%d\\n' 42")
    add("printf", "printf '%05d\\n' 42")
    add("printf", "printf '%-5s|\\n' ab")
    add("printf", "printf '%x %X %o\\n' 255 255 8")
    add("printf", "printf '%.2f\\n' 3.14159")
    add("printf", "printf '%c\\n' abc")
    add("printf", "printf '%%\\n'")
    add("printf", "printf '%s-%s-%s\\n' 1 2")
    add("printf", "printf '%b\\n' 'a\\tb\\n'", edge=True)
    add("printf", "printf '%s\\n' 'a\\tb'")
    add("printf", "read x <<'EOF'\nvalue\nEOF\nprintf '[%s]\\n' \"$x\"", edge=True)
    add("printf", "printf 'one two\\n' | { read a b; printf '%s|%s\\n' \"$a\" \"$b\"; }")
    add("printf", "printf 'a:b:c\\n' | { IFS=: read a b c; printf '%s-%s-%s\\n' \"$a\" \"$b\" \"$c\"; }", hard=True)
    add("printf", "printf 'a\\nb\\n' | { read a; read b; printf '%s/%s\\n' \"$a\" \"$b\"; }")
    add("printf", "printf '  spaced  \\n' | { read line; printf '[%s]\\n' \"$line\"; }")
    add("printf", "printf 'a\\nb\\n' | { read -r x; printf '%s\\n' \"$x\"; }")
    add("printf", "read x <<'EOF'\n\\n\nEOF\nprintf '<%s>\\n' \"$x\"", edge=True)

    # Misc POSIX shell.
    add("misc", ":; printf 'ok\\n'")
    add("misc", "true; printf '%s\\n' \"$?\"")
    add("misc", "false; printf '%s\\n' \"$?\"")
    add("misc", "! false; printf '%s\\n' \"$?\"")
    add("misc", "false || printf 'fallback\\n'")
    add("misc", "true && printf 'ok\\n'")
    add("misc", "printf '%s\\n' a; printf '%s\\n' b")
    add("misc", "eval 'printf \"%s\\n\" eval-ok'")
    add("misc", "x=abc; eval 'printf \"%s\\n\" \"$x\"'")
    add("misc", "x=1; (exit 3); printf '%s\\n' \"$?\"")
    add("misc", "sh -c 'printf \"%s\\n\" nested'", hard=True)
    add("misc", "command printf 'builtin-or-external\\n'")
    add("misc", "printf '%s\\n' \"$((0))\" \"$((1))\"")
    add("misc", "x='a  b'; printf '<%s>\\n' \"$x\"")
    add("misc", "set -e; true; printf 'after\\n'", hard=True)
    add("misc", "set -u; x=1; printf '%s\\n' \"$x\"", hard=True)
    add("misc", "set --; printf '%s\\n' \"$#\"")
    add("misc", "f() { return 0; }; if f; then printf 'ok\\n'; fi")
    add("misc", "x=1; case $x in 1) printf 'one\\n';; esac")
    add("misc", "printf 'line1\\nline2\\n' | sed -n '2p'")
    add("misc", "printf 'line1\\nline2\\n' | sed '2d'")
    add("misc", "printf 'a\\nb\\nc\\n' | sed -n '1,2p'")
    add("misc", "printf 'a\\nb\\nc\\n' | grep -E 'a|c'")
    add("misc", "printf 'a1\\nb2\\n' | sed 's/[0-9]/X/g'")
    add("misc", "printf 'a b\\n' | awk '{print $2}'")
    add("misc", "printf '3\\n1\\n2\\n' | sort -n | head -n 2")
    add("misc", "printf 'a\\nb\\n' | grep -q b; printf '%s\\n' \"$?\"")
    add("misc", "printf 'a\\nb\\n' | grep -q z; printf '%s\\n' \"$?\"")

    # Additional POSIX builtins and edge cases.
    add("builtins", "cd /work; pwd")
    add("builtins", "cd /work; mkdir -p sub; cd sub; pwd")
    add("builtins", "printf '%s\\n' \"$(( $(printf 2) + $(printf 3) ))\"", hard=True)
    add("builtins", "printf '%s\\n' \"$(printf 'a\\n')\" \"$(printf '')\"")
    add("builtins", "x=; printf '%s\\n' \"${x:+set}\" \"${x:-unset}\"")
    add("builtins", "x=abc; printf '%s\\n' \"${x#?}\" \"${x%?}\"", edge=True)
    add("builtins", "x=abcabc; printf '%s\\n' \"${x#abc}\" \"${x%abc}\"")
    add("builtins", "x=12345; printf '%s\\n' \"${x#1}\" \"${x%45}\"")
    add("builtins", "set -- a b c d; shift; printf '%s\\n' \"$*\"")
    add("builtins", "for i in 1 2 3; do printf '%s' \"$i\"; done; printf '\\n'")
    add("builtins", "i=0; while [ \"$i\" -lt 3 ]; do i=$((i + 1)); done; printf '%s\\n' \"$i\"")
    add("builtins", "printf '%s\\n' one; printf '%s\\n' two >&2; printf '%s\\n' three")
    add("builtins", "printf 'x\\n' | { cat; }; printf 'y\\n'")
    add("builtins", "printf 'x\\n' > /work/f; { cat; } < /work/f")
    add("builtins", "x=$(printf 'a\\nb\\n' | while read l; do printf '%s,' \"$l\"; done); printf '%s\\n' \"$x\"", hard=True)
    add("builtins", "printf '%s\\n' a b c | while read x; do printf '[%s]' \"$x\"; done; printf '\\n'", hard=True)
    add("builtins", "f() { printf '%s\\n' \"$1\"; shift; if [ \"$#\" -gt 0 ]; then f \"$@\"; fi; }; f a b c", hard=True)
    add("builtins", "printf '%s\\n' \"$(( 2 > 1 ? 1 : 0 ))\"")
    add("builtins", "x=5; [ \"$x\" -ge 5 ] && [ \"$x\" -le 5 ] && printf 'range\\n'")
    add("builtins", "printf 'a\\nb\\n' | awk 'NR==2{print $0}'")
    add("builtins", "printf 'a b\\nc d\\n' | awk '{print NR \":\" $1}'")
    add("builtins", "printf 'a\\nb\\n' | grep -v '^$' | wc -l")
    add("builtins", "printf 'a\\n\\nb\\n' | grep -c '^$'")
    add("builtins", "printf 'a\\n\\nb\\n' | sed '/^$/d'")
    add("builtins", "printf 'abc\\n' | cut -c2-3")
    add("builtins", "printf 'a,b,c\\n' | cut -d, -f2")
    add("builtins", "printf 'a,b,c\\n' | cut -d, -f2-")
    add("builtins", "printf 'a\\nb\\n' | tee /work/f >/dev/null; cat /work/f")
    add("builtins", "printf 'a\\nb\\n' | tee /work/f | wc -l; cat /work/f", hard=True)
    add("builtins", "printf 'a\\n' > /work/f; ln -s /work/f /work/link 2>/dev/null; test -e /work/link; printf '%s\\n' \"$?\"", edge=True)
    add("builtins", "printf '%s\\n' \"${PATH:+path-set}\"")
    add("builtins", "printf '%s\\n' \"${HOME:-no-home}\"")
    add("builtins", "x=abc; printf '%s\\n' \"${x#a}\" \"${x%c}\"")
    add("builtins", "for x in '' a; do printf '<%s>\\n' \"$x\"; done")
    add("builtins", "set -- '' a; printf '%s\\n' \"$#\"; for x in \"$@\"; do printf '<%s>\\n' \"$x\"; done", edge=True)
    add("builtins", "printf '%s\\n' \"$(( 1 + 2 * 3 - 4 / 2 ))\"")
    add("builtins", "printf '%s\\n' \"$(( 10 % 3 ))\"")
    add("builtins", "printf '%s\\n' \"$(( (1 + 2) * 3 ))\"")
    add("builtins", "printf '%s\\n' \"$(( 1 < 2 ))\" \"$(( 2 < 1 ))\"")
    add("builtins", "printf '%s\\n' \"$(( 1 == 1 ))\" \"$(( 1 != 2 ))\"")
    add("builtins", "x=1; [ \"$x\" = 1 ] && printf 'equal\\n' || printf 'not-equal\\n'")
    add("builtins", "x=abc; case \"$x\" in ?b?) printf 'middle\\n';; *) printf 'no\\n';; esac")
    add("builtins", "x=foo.txt; printf '%s\\n' \"${x%.txt}\" \"${x#*.}\"")
    add("builtins", "printf '%s\\n' \"$(basename /a/b/c.txt)\" \"$(dirname /a/b/c.txt)\"")
    add("builtins", "printf '%s\\n' \"$(printf 'a b' | tr ' ' '_')\"")
    add("builtins", "printf '%s\\n' \"$(printf 'a\\nb\\n' | wc -l)\"")
    add("builtins", "printf '%s\\n' \"$(printf 'a\\nb\\n' | sort | tr '\\n' '-')\"", hard=True)
    add("builtins", "printf 'x\\n' > /work/f; printf '%s\\n' \"$(cat /work/f)\"")
    add("builtins", "printf 'x\\n' > /work/f; while read l; do printf '[%s]\\n' \"$l\"; done < /work/f")
    add("builtins", "printf 'a\\nb\\n' | (read x; read y; printf '%s%s\\n' \"$x\" \"$y\")", hard=True)
    add("builtins", "printf 'a\\nb\\n' | { read x; printf '%s\\n' \"$x\"; cat; }", hard=True)
    add("builtins", "x=$(printf 'a\\n'); y=$(printf 'b\\n'); printf '%s%s\\n' \"$x\" \"$y\"")
    add("builtins", "printf '%s\\n' \"$(printf 'a\\nb\\n' | sed -n '2p')\"")
    add("builtins", "printf '%s\\n' \"$(printf 'a\\nb\\n' | grep -c .)\"")
    add("builtins", "printf '%s\\n' \"$(printf 'a\\nb\\n' | awk 'END{print NR}')\"", hard=True)
    add("builtins", "printf '%s\\n' \"$(printf 'a\\nb\\n' | awk '{s=s $0} END{print s}')\"")
    add("builtins", "printf '%s\\n' \"$(printf 'a\\nb\\n' | grep -n b)\"")
    add("builtins", "printf '%s\\n' \"$(printf 'a\\nb\\n' | sed 's/./X/')\"")
    add("builtins", "printf '%s\\n' \"$(printf 'a\\nb\\n' | tr a-z A-Z)\"")
    add("builtins", "printf '%s\\n' \"$(printf 'b\\na\\n' | sort)\"")
    add("builtins", "printf '%s\\n' \"$(printf 'b\\na\\n' | sort -r)\"")
    add("builtins", "printf '%s\\n' \"$(printf 'a\\na\\nb\\n' | uniq -c | tr -s ' ')\"", hard=True)
    add("builtins", "printf '%s\\n' \"$(printf 'a,b\\n' | cut -d, -f1)\"")
    add("builtins", "printf '%s\\n' \"$(printf 'a,b\\n' | cut -d, -f2)\"")
    add("builtins", "printf '%s\\n' \"$(printf 'abc\\n' | cut -c1-2)\"")
    add("builtins", "printf '%s\\n' \"$(printf 'abc\\n' | tr -d b)\"")
    add("builtins", "printf '%s\\n' \"$(printf 'a  b\\n' | tr -s ' ')\"")
    add("builtins", "printf '%s\\n' \"$(printf 'a\\nb\\n' | tail -n +2)\"")
    add("builtins", "printf '%s\\n' \"$(printf 'a\\nb\\n' | head -n 1)\"")
    add("builtins", "printf '%s\\n' \"$(printf 'a\\nb\\n' | wc -c)\"")
    add("builtins", "printf '%s\\n' \"$(printf 'a\\nb\\n' | wc -w)\"")
    add("builtins", "printf '%s\\n' \"$(printf 'a b\\n' | wc -w)\"")
    add("builtins", "printf '%s\\n' \"$(printf 'a\\nb\\n' | cat -n | tr -s ' ')\"", hard=True)
    add("builtins", "printf '%s\\n' \"$(printf 'a\\nb\\n' | grep -E 'a|b' | wc -l)\"")
    add("builtins", "printf '%s\\n' \"$(printf 'a\\nb\\n' | sed -n '1p;2p' | wc -l)\"", hard=True)
    add("builtins", "printf '%s\\n' \"$(printf 'a\\nb\\n' | awk '{print NR, $0}')\"")
    add("builtins", "printf '%s\\n' \"$(printf 'a b\\nc d\\n' | awk '{print $2}' | tr '\\n' ',')\"", hard=True)
    add("builtins", "printf '%s\\n' \"$(printf 'a\\nb\\n' | sort | uniq | wc -l)\"")
    add("builtins", "printf '%s\\n' \"$(printf 'a\\na\\nb\\n' | sort | uniq -c | awk '{print $1}' | tr '\\n' ',')\"", hard=True)

    return cases


def bash_extras_cases() -> list[dict]:
    cases: list[dict] = []
    n = 0

    def add(feature, code, **kwargs):
        nonlocal n
        n += 1
        cases.append(_bash_case(f"bash-{n:03d}", feature, code, **kwargs))

    # [[ ]] tests.
    add("conditional-double-bracket", "[[ -n hello ]] && printf 'yes\\n' || printf 'no\\n'")
    add("conditional-double-bracket", "[[ -z '' ]] && printf 'yes\\n' || printf 'no\\n'")
    add("conditional-double-bracket", "[[ abc == a* ]] && printf 'glob\\n' || printf 'no\\n'")
    add("conditional-double-bracket", "[[ abc == 'a*' ]] && printf 'literal\\n' || printf 'no\\n'")
    add("conditional-double-bracket", "[[ abc != def ]] && printf 'diff\\n' || printf 'same\\n'")
    add("conditional-double-bracket", "[[ abc =~ ^a.c$ ]] && printf 'regex\\n' || printf 'no\\n'", hard=True)
    add("conditional-double-bracket", "[[ 10 -gt 2 ]] && printf 'num\\n' || printf 'no\\n'")
    add("conditional-double-bracket", "[[ 10 > 2 ]] && printf 'lex\\n' || printf 'no\\n'", hard=True)
    add("conditional-double-bracket", "[[ 1 -eq 1 && 2 -eq 2 ]] && printf 'and\\n' || printf 'no\\n'")
    add("conditional-double-bracket", "[[ 1 -eq 2 || 2 -eq 2 ]] && printf 'or\\n' || printf 'no\\n'")
    add("conditional-double-bracket", "[[ ! -e /work/does-not-exist ]] && printf 'missing\\n' || printf 'present\\n'")
    add("conditional-double-bracket", "[[ -n '' || -n x ]] && printf 'ok\\n' || printf 'no\\n'")
    add("conditional-double-bracket", "x='a b'; [[ $x == 'a b' ]] && printf 'unquoted-split\\n' || printf 'no\\n'", hard=True, edge=True)
    add("conditional-double-bracket", "x='a b'; [[ \"$x\" == 'a b' ]] && printf 'quoted\\n' || printf 'no\\n'")
    add("conditional-double-bracket", "[[ abc =~ ^[a-z]+$ ]] && printf 'letters\\n' || printf 'no\\n'", hard=True)
    add("conditional-double-bracket", "[[ foo < bar ]] && printf 'lt\\n' || printf 'ge\\n'", edge=True)

    # Arrays.
    add("arrays", "a=(one two three); printf '%s\\n' \"${a[0]}\" \"${a[1]}\" \"${a[2]}\"")
    add("arrays", "a=(one two three); printf '%s\\n' \"${#a[@]}\"")
    add("arrays", "a=(one two three); printf '%s\\n' \"${a[@]}\"")
    add("arrays", "a=(one two three); for x in \"${a[@]}\"; do printf '[%s]' \"$x\"; done; printf '\\n'")
    add("arrays", "a=(); a+=(x); a+=(y z); printf '%s\\n' \"${#a[@]}\" \"${a[0]}\" \"${a[1]}\" \"${a[2]}\"", hard=True)
    add("arrays", "a=(one two three); a[1]=TWO; printf '%s\\n' \"${a[@]}\"")
    add("arrays", "a=(one two three); unset 'a[1]'; printf '%s\\n' \"${#a[@]}\" \"${a[0]}\" \"${a[2]}\"", hard=True)
    add("arrays", "declare -a a=(a b c); printf '%s\\n' \"${a[1]}\"")
    add("arrays", "a=(x y); printf '%s\\n' \"${!a[@]}\"")
    add("arrays", "a=(x y z); printf '%s\\n' \"${a[@]:1:1}\"", hard=True)
    add("arrays", "a=(x y z); a[5]=z; printf '%s\\n' \"${#a[@]}\" \"${!a[@]}\"", hard=True, edge=True)
    add("arrays", "a=('a b' c); for x in \"${a[@]}\"; do printf '<%s>\\n' \"$x\"; done")
    add("arrays", "declare -A a=([x]=1 [y]=2); printf '%s %s\\n' \"${a[x]}\" \"${a[y]}\"", hard=True)
    add("arrays", "a=(one two); printf '%s\\n' \"${a[*]}\"")
    add("arrays", "a=(one two); IFS=:; printf '%s\\n' \"${a[*]}\"", hard=True, edge=True)
    add("arrays", "a=(3 1 2); printf '%s\\n' \"${a[@]}\" | tr ' ' '\\n' | sort -n", hard=True)

    # Arithmetic command.
    add("arithmetic-command", "(( x = 2 + 3 )); printf '%s\\n' \"$x\"")
    add("arithmetic-command", "(( x = 2 + 3 )); printf '%s\\n' \"$?\"")
    add("arithmetic-command", "(( 1 < 2 )) && printf 'true\\n' || printf 'false\\n'")
    add("arithmetic-command", "(( 2 < 1 )) && printf 'true\\n' || printf 'false\\n'")
    add("arithmetic-command", "x=1; (( x++ )); printf '%s\\n' \"$x\"")
    add("arithmetic-command", "x=1; (( ++x )); printf '%s\\n' \"$x\"")
    add("arithmetic-command", "x=5; (( x += 2 )); printf '%s\\n' \"$x\"")
    add("arithmetic-command", "x=2; (( x = x * x * x )); printf '%s\\n' \"$x\"", hard=True)
    add("arithmetic-command", "for ((i=0; i<3; i++)); do printf '%s' \"$i\"; done; printf '\\n'")
    add("arithmetic-command", "(( x = 1 ? 10 : 20 )); printf '%s\\n' \"$x\"")

    # Here-strings and here-docs.
    add("here-strings", "read x <<< 'hello'; printf '[%s]\\n' \"$x\"")
    add("here-strings", "read a b <<< 'one two'; printf '%s|%s\\n' \"$a\" \"$b\"")
    add("here-strings", "cat <<< 'line'")
    add("here-strings", "wc -c <<< 'abc'")
    add("here-strings", "tr a-z A-Z <<< 'hello'")
    add("here-strings", "grep b <<< $'a\\nb\\n'", hard=True)
    add("here-strings", "read -a a <<< 'x y z'; printf '%s\\n' \"${a[@]}\"", hard=True)
    add("here-strings", "read x <<< ''; printf '<%s>\\n' \"$x\"", edge=True)
    add("here-strings", "cat <<'EOF'\n$x\nEOF", edge=True)
    add("here-strings", "x=value; cat <<EOF\n$x\nEOF")

    # Bash parameter expansion and builtins.
    add("bash-expansion", "x=abcabc; printf '%s\\n' \"${x/a/X}\"")
    add("bash-expansion", "x=abcabc; printf '%s\\n' \"${x//a/X}\"", hard=True)
    add("bash-expansion", "x=abc; printf '%s\\n' \"${x^^}\"", hard=True)
    add("bash-expansion", "x=ABC; printf '%s\\n' \"${x,,}\"", hard=True)
    add("bash-expansion", "x=abc; printf '%s\\n' \"${x^}\" \"${x,}\"", hard=True)
    add("bash-expansion", "x=abc; printf '%s\\n' \"${x:0:2}\" \"${x: -1}\"", hard=True, edge=True)
    add("bash-expansion", "x=abc; printf '%s\\n' \"${x@Q}\"", hard=True, edge=True)
    add("bash-expansion", "a=(one two); printf '%s\\n' \"${a[@]/o/O}\"", hard=True)
    add("bash-expansion", "printf '%s\\n' {a,b,c}")
    add("bash-expansion", "printf '%s\\n' {1..4}")
    add("bash-expansion", "printf '%s\\n' {1..5..2}", hard=True)
    add("bash-expansion", "printf '%s\\n' pre{a,b}post")
    add("bash-expansion", "printf '%s\\n' {a..c}")
    add("bash-expansion", "x=hello; printf '%s\\n' \"${x:1}\"")
    add("bash-expansion", "x=hello; printf '%s\\n' \"${x:1:3}\"")

    # Functions, locals, and misc Bash extras.
    add("bash-functions", "f() { local x=inner; printf '%s\\n' \"$x\"; }; x=outer; f; printf '%s\\n' \"$x\"")
    add("bash-functions", "function f { printf 'function-keyword\\n'; }; f")
    add("bash-functions", "f() { local a=1 b=2; printf '%s%s\\n' \"$a\" \"$b\"; }; f")
    add("bash-functions", "f() { printf '%s\\n' \"${FUNCNAME[0]}\"; }; f", hard=True)
    add("bash-functions", "f() { return 7; }; f; printf '%s\\n' \"$?\"")
    add("bash-functions", "x=global; f() { x=changed; }; f; printf '%s\\n' \"$x\"")
    add("bash-functions", "f() { local x; x=local; printf '%s\\n' \"$x\"; }; f")
    add("bash-functions", "f() { printf '%s\\n' \"$BASH_VERSION\" | cut -d. -f1; }; f", hard=True, edge=True)
    add("bash-functions", "printf '%s\\n' \"$BASH_VERSINFO\" | cut -d' ' -f1", edge=True)
    add("bash-functions", "shopt -s extglob; eval 'case abc in @(a|b)bc) printf \"extglob\\n\";; *) printf \"no\\n\";; esac'", hard=True, edge=True)
    add("bash-functions", "printf '%s\\n' \"$(( 2#101 + 8#10 ))\"", hard=True, edge=True)
    add("bash-functions", "printf '%s\\n' \"$(( 16#ff ))\"", hard=True, edge=True)
    add("bash-functions", "printf '%s\\n' \"${BASH_SOURCE[0]:-main}\"", edge=True)
    add("bash-functions", "echo -e 'a\\tb'", edge=True)
    add("bash-functions", "echo -n 'no-newline'; printf '\\n'")
    add("bash-functions", "printf '%s\\n' \"${PWD##*/}\"")
    add("bash-functions", "read -r x <<< 'a\\nb'; printf '%s\\n' \"$x\"")

    return cases
