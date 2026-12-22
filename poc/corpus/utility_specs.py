#!/usr/bin/env python3
"""Deterministic utility corpus specifications (T02).

All expected outputs come from the pinned GNU tools in the T01 oracle
container. Fixtures are synthetic and CC0-compatible.
"""

from __future__ import annotations

FIXTURES: dict[str, str] = {
    "grep/a.txt": "alpha one\nbeta two\nalpha three\nfoo bar\n",
    "grep/b.txt": "gamma\nbeta four\nALPHA five\n",
    "grep/empty.txt": "",
    "grep/patterns.txt": "alpha\nbeta\n",
    "grep/tree/one.txt": "alpha\n",
    "grep/tree/sub/three.txt": "alpha beta\n",
    "grep/tree/sub/ignored.log": "nothing\n",
    "grep/single_tree/only.txt": "alpha one\n",
    "text/alpha.txt": "alpha 1\nbeta 2\ngamma 3\n",
    "text/multi.txt": "one two three\nfour five six\nseven eight nine\n",
    "text/numbers.txt": "10\n2\n33\n4\n21\n",
    "text/words.txt": "banana\nApple\napple\nBanana\ncherry\n",
    "text/dupes.txt": "a\na\nb\nb\nb\nc\n",
    "text/csv.txt": "a,1,x\nb,2,y\nc,3,z\n",
    "text/empty.txt": "",
    "text/colons.txt": "alice:1001:/home/alice\nbob:1002:/home/bob\n",
    "sed/input.txt": "alpha 1\nbeta 2\ngamma 3\nalpha 4\n",
    "sed/script.sed": "s/a/A/\n2d\n",
    "awk/data.txt": "alice 10 20\nbob 5 15\ncarol 8 7\n",
    "awk/relative/input.txt": "one 1\ntwo 2\n",
    "awk/script.awk": "{ print $1 \"-\" $2 }\n",
    "awk/records.txt": "a:1\nb:2\nc:3\n",
    "awk/paragraph.txt": "line1\nline2\n\nline3\n\n\nline4\n",
    "tree/a.txt": "alpha\n",
    "tree/b.log": "beta\n",
    "tree/sub/c.txt": "gamma\n",
    "tree/sub/d.log": "delta\n",
    "tree/sub/empty.txt": "",
}


def utility_cases() -> list[dict]:
    cases: list[dict] = []
    n = 0

    def add(group, tool, args, *, stdin=None, fixture_dir=None, hard=False, edge=False, feature=None, note=""):
        nonlocal n
        n += 1
        cases.append(
            {
                "id": f"util-{n:03d}",
                "group": group,
                "tool": tool,
                "args": list(args),
                "stdin": stdin,
                "fixture_dir": fixture_dir,
                "hard": hard,
                "edge": edge,
                "feature": feature or group,
                "note": note,
            }
        )

    def grep(args, **kwargs):
        add("grep", "grep", args, **kwargs)

    gdata = "alpha one\nbeta two\nalpha three\nfoo bar\ngamma\n"

    # -E (ERE)
    for i, pattern in enumerate(
        ["alpha|gamma", "^(alpha|beta)", "[a-z]+ [0-9]+", "foo|bar", "^$", "a.{2}e", "(alpha|beta) (one|two)", "z+"],
        start=1,
    ):
        grep(["-E", pattern], stdin=gdata, hard=(i in (3, 7)), edge=(i in (5, 8)))
    # -F (fixed strings)
    for i, pattern in enumerate(["alpha", "a.b", "foo bar", "[a-z]", "^alpha", "alpha one"], start=1):
        grep(["-F", pattern], stdin=gdata if pattern != "a.b" else "a.b\naxb\n", hard=(i == 2), edge=(i in (2, 4)))
    # -G (BRE)
    for i, pattern in enumerate(["alpha", "^beta", "a.*e", "[0-9]$", "foo\\|bar", "a\\{2\\}"], start=1):
        grep(["-G", pattern], stdin=gdata, hard=(i in (5, 6)), edge=(i in (5, 6)))
    # -e
    grep(["-e", "alpha", "-e", "beta"], stdin=gdata)
    grep(["-e", "alpha", "-e", "gamma"], stdin=gdata, hard=True)
    grep(["-E", "-e", "alpha", "-e", "foo"], stdin=gdata)
    grep(["-e", "one", "-e", "three", "-n"], stdin=gdata)
    grep(["-e", "z", "-e", "q"], stdin=gdata, edge=True)
    grep(["-e", "^alpha", "-e", "bar$", "-c"], stdin=gdata)
    # -f
    grep(["-f", "/fixtures/grep/patterns.txt", "/fixtures/grep/a.txt"])
    grep(["-f", "/fixtures/grep/patterns.txt", "/fixtures/grep/b.txt"])
    grep(["-f", "/fixtures/grep/patterns.txt", "-n", "/fixtures/grep/a.txt"])
    grep(["-f", "/fixtures/grep/patterns.txt", "-c", "/fixtures/grep/a.txt"])
    grep(["-f", "/fixtures/grep/patterns.txt", "-v", "/fixtures/grep/a.txt"], hard=True)
    grep(["-f", "/fixtures/grep/patterns.txt"], stdin=gdata)
    # -i
    grep(["-i", "alpha", "/fixtures/grep/b.txt"])
    grep(["-i", "ALPHA", "/fixtures/grep/a.txt"])
    grep(["-i", "-c", "alpha", "/fixtures/grep/a.txt", "/fixtures/grep/b.txt"])
    grep(["-i", "-n", "alpha", "/fixtures/grep/b.txt"])
    grep(["-i", "-v", "alpha", "/fixtures/grep/a.txt"], hard=True)
    grep(["-i", "-E", "alpha|gamma", "/fixtures/grep/a.txt", "/fixtures/grep/b.txt"], hard=True)
    # -v
    grep(["-v", "alpha", "/fixtures/grep/a.txt"])
    grep(["-v", "a"], stdin=gdata)
    grep(["-v", "^$", "/fixtures/grep/empty.txt"], edge=True)
    grep(["-v", "-n", "beta", "/fixtures/grep/a.txt"])
    grep(["-v", "-c", "alpha", "/fixtures/grep/a.txt"])
    grep(["-v", "-E", "alpha|gamma", "/fixtures/grep/a.txt"], hard=True)
    # -c
    grep(["-c", "alpha", "/fixtures/grep/a.txt"])
    grep(["-c", "alpha", "/fixtures/grep/a.txt", "/fixtures/grep/b.txt"])
    grep(["-c", "zzz", "/fixtures/grep/a.txt"])
    grep(["-c", "^$", "/fixtures/grep/empty.txt"])
    grep(["-c", "-E", "alpha|beta", "/fixtures/grep/a.txt"])
    grep(["-c", "-i", "alpha", "/fixtures/grep/b.txt"])
    # -n
    grep(["-n", "alpha", "/fixtures/grep/a.txt"])
    grep(["-n", "beta", "/fixtures/grep/b.txt"])
    grep(["-n", "-E", "alpha|foo", "/fixtures/grep/a.txt"])
    grep(["-n", "zzz", "/fixtures/grep/a.txt"])
    grep(["-n", "-c", "alpha", "/fixtures/grep/a.txt"], hard=True)
    grep(["-n", "alpha"], stdin=gdata)
    # -o
    grep(["-o", "alpha", "/fixtures/grep/a.txt"])
    grep(["-o", "-E", "[a-z]+"], stdin=gdata)
    grep(["-o", "-E", "a|ab"], stdin="ab\n", hard=True, edge=True, note="leftmost-longest alternation probe")
    grep(["-o", "-E", "alpha|beta", "/fixtures/grep/a.txt", "/fixtures/grep/b.txt"])
    grep(["-o", "-i", "alpha", "/fixtures/grep/b.txt"])
    grep(["-o", "-n", "alpha", "/fixtures/grep/a.txt"])
    grep(["-o", "-w", "alpha"], stdin="alpha alphabet alpha\n", hard=True)
    grep(["-o", "-E", "[0-9]+"], stdin="a1 b22 c333\n")
    # -w
    grep(["-w", "alpha"], stdin="alpha alphabet alpha\n")
    grep(["-w", "beta", "/fixtures/grep/a.txt"])
    grep(["-w", "alpha", "/fixtures/grep/a.txt", "/fixtures/grep/b.txt"])
    grep(["-w", "-c", "alpha", "/fixtures/grep/a.txt"])
    grep(["-w", "-v", "alpha", "/fixtures/grep/a.txt"], hard=True)
    grep(["-w", "-n", "foo", "/fixtures/grep/a.txt"])
    # -x
    grep(["-x", "beta two", "/fixtures/grep/a.txt"])
    grep(["-x", "alpha"], stdin="alpha\nalpha one\n")
    grep(["-x", "-c", "alpha"], stdin="alpha\nalpha one\n")
    grep(["-x", "-v", "alpha"], stdin="alpha\nalpha one\n", hard=True)
    grep(["-x", "-i", "alpha"], stdin="ALPHA\nalpha one\n")
    grep(["-x", "-n", "foo bar", "/fixtures/grep/a.txt"])
    # -l
    grep(["-l", "alpha", "/fixtures/grep/a.txt", "/fixtures/grep/b.txt"])
    grep(["-l", "gamma", "/fixtures/grep/a.txt", "/fixtures/grep/b.txt"])
    grep(["-l", "zzz", "/fixtures/grep/a.txt", "/fixtures/grep/b.txt"])
    grep(["-l", "-i", "alpha", "/fixtures/grep/a.txt", "/fixtures/grep/b.txt"])
    grep(["-l", "alpha", "/fixtures/grep/single_tree/only.txt"])
    # -L
    grep(["-L", "alpha", "/fixtures/grep/a.txt", "/fixtures/grep/b.txt"])
    grep(["-L", "gamma", "/fixtures/grep/a.txt", "/fixtures/grep/b.txt"])
    grep(["-L", "zzz", "/fixtures/grep/a.txt", "/fixtures/grep/b.txt"])
    grep(["-L", "-i", "alpha", "/fixtures/grep/a.txt", "/fixtures/grep/b.txt"])
    grep(["-L", "alpha", "/fixtures/grep/single_tree/only.txt"])
    # -q
    grep(["-q", "alpha", "/fixtures/grep/a.txt"])
    grep(["-q", "zzz", "/fixtures/grep/a.txt"])
    grep(["-q", "-i", "alpha", "/fixtures/grep/b.txt"])
    grep(["-q", "-E", "alpha|gamma", "/fixtures/grep/a.txt", "/fixtures/grep/b.txt"])
    grep(["-q", "alpha", "/fixtures/grep/empty.txt"])
    grep(["-q", "zzz", "/fixtures/grep/empty.txt"])
    # -s
    grep(["-s", "alpha", "/fixtures/grep/a.txt", "/fixtures/grep/missing.txt"])
    grep(["-s", "alpha", "/fixtures/grep/missing.txt"])
    grep(["-s", "-c", "alpha", "/fixtures/grep/missing.txt"], edge=True)
    grep(["-s", "zzz", "/fixtures/grep/missing.txt"], edge=True)
    grep(["-s", "-r", "alpha", "/fixtures/grep/single_tree", "/fixtures/grep/missing"], hard=True)
    # -H
    grep(["-H", "alpha", "/fixtures/grep/a.txt"])
    grep(["-H", "alpha", "/fixtures/grep/a.txt", "/fixtures/grep/b.txt"])
    grep(["-H", "-n", "alpha", "/fixtures/grep/a.txt"])
    grep(["-H", "-c", "alpha", "/fixtures/grep/a.txt", "/fixtures/grep/b.txt"])
    grep(["-H", "zzz", "/fixtures/grep/a.txt"])
    # -h
    grep(["-h", "alpha", "/fixtures/grep/a.txt", "/fixtures/grep/b.txt"])
    grep(["-h", "-n", "alpha", "/fixtures/grep/a.txt", "/fixtures/grep/b.txt"])
    grep(["-h", "-c", "alpha", "/fixtures/grep/a.txt", "/fixtures/grep/b.txt"])
    grep(["-h", "gamma", "/fixtures/grep/a.txt", "/fixtures/grep/b.txt"])
    grep(["-h", "-i", "alpha", "/fixtures/grep/a.txt", "/fixtures/grep/b.txt"])
    # -r
    grep(["-r", "alpha", "/fixtures/grep/single_tree"])
    grep(["-r", "-n", "alpha", "/fixtures/grep/single_tree"])
    grep(["-r", "-l", "alpha", "/fixtures/grep/single_tree"])
    grep(["-r", "-i", "alpha", "/fixtures/grep/single_tree"])
    grep(["-r", "-c", "alpha", "/fixtures/grep/single_tree"])
    # -m
    grep(["-m", "1", "alpha", "/fixtures/grep/a.txt"])
    grep(["-m", "2", "alpha", "/fixtures/grep/a.txt"])
    grep(["-m", "0", "alpha", "/fixtures/grep/a.txt"], edge=True)
    grep(["-m", "1", "-n", "alpha", "/fixtures/grep/a.txt"])
    grep(["-m", "1", "alpha", "/fixtures/grep/a.txt", "/fixtures/grep/b.txt"])
    # -A
    grep(["-A", "1", "alpha", "/fixtures/grep/a.txt"])
    grep(["-A", "2", "alpha", "/fixtures/grep/a.txt"])
    grep(["-A", "0", "alpha", "/fixtures/grep/a.txt"], edge=True)
    grep(["-A", "1", "-n", "beta", "/fixtures/grep/b.txt"])
    grep(["-A", "1", "alpha"], stdin=gdata)
    # -B
    grep(["-B", "1", "alpha", "/fixtures/grep/a.txt"])
    grep(["-B", "2", "alpha", "/fixtures/grep/a.txt"])
    grep(["-B", "0", "alpha", "/fixtures/grep/a.txt"], edge=True)
    grep(["-B", "1", "-n", "beta", "/fixtures/grep/b.txt"])
    grep(["-B", "1", "beta"], stdin=gdata)
    # -C
    grep(["-C", "1", "alpha", "/fixtures/grep/a.txt"])
    grep(["-C", "2", "beta", "/fixtures/grep/a.txt"])
    grep(["-C", "0", "alpha", "/fixtures/grep/a.txt"], edge=True)
    grep(["-C", "1", "-n", "beta", "/fixtures/grep/b.txt"])
    grep(["-C", "1", "alpha"], stdin=gdata)
    # Combined options.
    grep(["-E", "-n", "-i", "alpha|beta", "/fixtures/grep/a.txt", "/fixtures/grep/b.txt"], hard=True)
    grep(["-F", "-n", "alpha", "/fixtures/grep/a.txt"])
    grep(["-E", "-o", "-n", "alpha|beta", "/fixtures/grep/a.txt"], hard=True)
    grep(["-E", "-c", "-v", "alpha", "/fixtures/grep/a.txt"])
    grep(["-i", "-H", "-n", "alpha", "/fixtures/grep/a.txt", "/fixtures/grep/b.txt"])
    grep(["-r", "-E", "-n", "alpha|gamma", "/fixtures/grep/single_tree"], hard=True)
    grep(["-m", "1", "-A", "1", "alpha", "/fixtures/grep/a.txt"], hard=True)
    grep(["-w", "-o", "alpha"], stdin="alpha alphabet alpha\n", hard=True)
    grep(["-x", "-n", "foo bar", "/fixtures/grep/a.txt"])
    grep(["-s", "-q", "alpha", "/fixtures/grep/a.txt", "/fixtures/grep/missing.txt"], hard=True)

    # Coreutils.
    def core(tool, args, **kwargs):
        add("coreutils", tool, args, **kwargs)

    core("cat", ["/fixtures/text/alpha.txt"])
    core("cat", ["-n", "/fixtures/text/alpha.txt"])
    core("cat", ["-b", "/fixtures/text/alpha.txt"])
    core("cat", ["-s", "/fixtures/text/empty.txt"])
    core("cat", ["-E", "/fixtures/text/alpha.txt"])
    core("cat", ["-T", "/fixtures/text/alpha.txt"])
    core("cat", [], stdin="from stdin\n")
    core("cat", ["-n"], stdin="a\nb\n")
    core("cat", ["/fixtures/text/alpha.txt", "/fixtures/text/csv.txt"])
    core("cat", ["-n", "/fixtures/text/alpha.txt", "/fixtures/text/csv.txt"], hard=True)

    core("wc", ["-l", "/fixtures/text/alpha.txt"])
    core("wc", ["-w", "/fixtures/text/alpha.txt"])
    core("wc", ["-c", "/fixtures/text/alpha.txt"])
    core("wc", ["-m", "/fixtures/text/alpha.txt"])
    core("wc", ["-l", "-w", "/fixtures/text/alpha.txt"])
    core("wc", ["-l", "-c", "/fixtures/text/alpha.txt"])
    core("wc", ["-l"], stdin="a\nb\nc\n")
    core("wc", ["-w"], stdin="one two three\n")
    core("wc", ["-c"], stdin="abc\n")
    core("wc", ["-l", "/fixtures/text/alpha.txt", "/fixtures/text/csv.txt"])
    core("wc", ["-l", "/fixtures/text/empty.txt"], edge=True)
    core("wc", ["-l", "-w", "-c"], stdin="a b\nc d\n", hard=True)

    core("cut", ["-c", "1-3", "/fixtures/text/alpha.txt"])
    core("cut", ["-c", "2", "/fixtures/text/alpha.txt"])
    core("cut", ["-c", "2-", "/fixtures/text/alpha.txt"])
    core("cut", ["-c", "-3", "/fixtures/text/alpha.txt"])
    core("cut", ["-d", ",", "-f", "1", "/fixtures/text/csv.txt"])
    core("cut", ["-d", ",", "-f", "2", "/fixtures/text/csv.txt"])
    core("cut", ["-d", ",", "-f", "1,3", "/fixtures/text/csv.txt"])
    core("cut", ["-d", ",", "-f", "2-", "/fixtures/text/csv.txt"])
    core("cut", ["-d", ",", "-f", "2", "-s", "/fixtures/text/csv.txt"])
    core("cut", ["-d", ",", "-f", "1", "--complement", "/fixtures/text/csv.txt"], hard=True)
    core("cut", ["-c", "2-3"], stdin="abcd\n")
    core("cut", ["-d", ":", "-f", "1,3", "/fixtures/text/colons.txt"])

    core("sort", ["/fixtures/text/words.txt"])
    core("sort", ["-r", "/fixtures/text/words.txt"])
    core("sort", ["-n", "/fixtures/text/numbers.txt"])
    core("sort", ["-nr", "/fixtures/text/numbers.txt"])
    core("sort", ["-u", "/fixtures/text/dupes.txt"])
    core("sort", ["-c", "/fixtures/text/alpha.txt"], edge=True)
    core("sort", ["-k", "2,2n", "/fixtures/text/multi.txt"], hard=True)
    core("sort", ["-t", ",", "-k", "2,2n", "/fixtures/text/csv.txt"], hard=True)
    core("sort", ["-f", "/fixtures/text/words.txt"])
    core("sort", ["-b", "/fixtures/text/alpha.txt"])
    core("sort", ["-n"], stdin="10\n2\n33\n")
    core("sort", ["-r", "-u"], stdin="b\na\nb\n")

    core("uniq", ["/fixtures/text/dupes.txt"])
    core("uniq", ["-c", "/fixtures/text/dupes.txt"])
    core("uniq", ["-d", "/fixtures/text/dupes.txt"])
    core("uniq", ["-u", "/fixtures/text/dupes.txt"])
    core("uniq", ["-i", "/fixtures/text/words.txt"])
    core("uniq", ["-c", "-i", "/fixtures/text/words.txt"])
    core("uniq", ["-f", "1", "/fixtures/text/alpha.txt"], hard=True)
    core("uniq", ["-s", "1", "/fixtures/text/alpha.txt"], hard=True)
    core("uniq", [], stdin="a\na\nb\n")
    core("uniq", ["-c"], stdin="a\na\nb\nb\nb\n")

    core("tr", ["a-z", "A-Z"], stdin="hello world\n")
    core("tr", ["-d", "aeiou"], stdin="hello world\n")
    core("tr", ["-s", " "], stdin="a  b   c\n")
    core("tr", ["-c", "a-z", "?"], stdin="abc123\n")
    core("tr", ["-d", "0-9"], stdin="a1b2c3\n")
    core("tr", ["-s", "0-9"], stdin="a111b22\n")
    core("tr", ["abc", "xyz"], stdin="abcabc\n")
    core("tr", ["-t", "abc", "xy"], stdin="abcabc\n", hard=True)

    core("head", ["-n", "2", "/fixtures/text/alpha.txt"])
    core("head", ["-n", "1", "/fixtures/text/alpha.txt"])
    core("head", ["-c", "5", "/fixtures/text/alpha.txt"])
    core("head", ["-n", "0", "/fixtures/text/alpha.txt"], edge=True)
    core("head", ["-n", "2", "/fixtures/text/alpha.txt", "/fixtures/text/csv.txt"])
    core("head", ["-q", "-n", "1", "/fixtures/text/alpha.txt", "/fixtures/text/csv.txt"])
    core("head", ["-v", "-n", "1", "/fixtures/text/alpha.txt"], hard=True)
    core("head", ["-n", "2"], stdin="a\nb\nc\n")

    core("tail", ["-n", "2", "/fixtures/text/alpha.txt"])
    core("tail", ["-n", "1", "/fixtures/text/alpha.txt"])
    core("tail", ["-c", "5", "/fixtures/text/alpha.txt"])
    core("tail", ["-n", "+2", "/fixtures/text/alpha.txt"])
    core("tail", ["-n", "0", "/fixtures/text/alpha.txt"], edge=True)
    core("tail", ["-n", "1", "/fixtures/text/alpha.txt", "/fixtures/text/csv.txt"])
    core("tail", ["-q", "-n", "1", "/fixtures/text/alpha.txt", "/fixtures/text/csv.txt"])
    core("tail", ["-v", "-n", "1", "/fixtures/text/alpha.txt"], hard=True)

    core("echo", ["hello"])
    core("echo", ["-n", "hello"])
    core("echo", ["-e", "a\\tb"])
    core("echo", ["a", "b", "c"])
    core("echo", [""], edge=True)
    core("echo", ["--", "-n"], hard=True)

    core("printf", ["%s\\n", "hello"])
    core("printf", ["%s %s\\n", "a", "b"])
    core("printf", ["%d\\n", "42"])
    core("printf", ["%05d\\n", "42"])
    core("printf", ["%.2f\\n", "3.14159"])
    core("printf", ["%x %o\\n", "255", "8"], hard=True)

    core("seq", ["1", "5"])
    core("seq", ["2", "2", "8"])
    core("seq", ["5", "1"])
    core("seq", ["-w", "8", "11"])
    core("seq", ["-s", ",", "1", "4"])
    core("seq", ["-s", ":", "1", "3"])
    core("seq", ["3"])
    core("seq", ["-w", "98", "102"], hard=True)

    core("basename", ["/a/b/c.txt"])
    core("basename", ["/a/b/c.txt", ".txt"])
    core("basename", ["/a/b/"])
    core("dirname", ["/a/b/c.txt"])
    core("dirname", ["/a/b/"])
    core("dirname", ["plain"])
    core("basename", ["a.b.c", ".c"], hard=True)
    core("dirname", ["/"], edge=True)

    core("xargs", ["echo"], stdin="a b\nc d\n")
    core("xargs", ["-n1", "echo"], stdin="a b\nc d\n")
    core("xargs", ["-n2", "echo"], stdin="a b c d\n")
    core("xargs", ["-I", "{}", "echo", "item:{}"], stdin="a\nb\n")
    core("xargs", ["-0", "echo"], stdin="a b\0c d\0", hard=True)
    core("xargs", ["-r", "echo"], stdin="", edge=True)
    core("xargs", ["-n1", "printf", "%s\\n"], stdin="x y\n")
    core("xargs", ["-t", "echo"], stdin="a\n", edge=True)

    core("tee", ["/work/out.txt"], stdin="a\nb\n")
    core("tee", ["-a", "/work/out.txt"], stdin="a\n")
    core("tee", ["/work/a.txt", "/work/b.txt"], stdin="x\n")
    core("tee", ["-p", "/work/out.txt"], stdin="a\nb\n")
    core("tee", ["/work/out.txt"], stdin="", edge=True)
    core("tee", ["--output-error=warn", "/work/out.txt"], stdin="a\n", hard=True)

    core("pwd", [])
    core("true", [])
    core("false", [])
    core("env", [], stdin=None, hard=True)
    core("ls", ["-1", "/fixtures/tree"])
    core("ls", ["-1", "/fixtures/tree/sub"])
    core("ls", ["-1", "/fixtures/text"])
    core("touch", ["/work/touched.txt"])
    core("mkdir", ["-p", "/work/a/b"])
    core("rm", ["-f", "/work/does-not-exist"])
    core("cp", ["/fixtures/tree/a.txt", "/work/a.txt"])
    core("mv", ["/work/a.txt", "/work/b.txt"])

    # sed.
    def sed(args, **kwargs):
        add("sed", "sed", args, **kwargs)

    sed(["-n", "2p", "/fixtures/sed/input.txt"])
    sed(["-n", "1,2p", "/fixtures/sed/input.txt"])
    sed(["-n", "$p", "/fixtures/sed/input.txt"])
    sed(["2d", "/fixtures/sed/input.txt"])
    sed(["1,2d", "/fixtures/sed/input.txt"])
    sed(["s/a/A/", "/fixtures/sed/input.txt"])
    sed(["s/a/A/g", "/fixtures/sed/input.txt"])
    sed(["s/[0-9]/X/g", "/fixtures/sed/input.txt"])
    sed(["-E", "s/(alpha|beta)/X/", "/fixtures/sed/input.txt"], hard=True)
    sed(["-E", "s/[0-9]+/N/g", "/fixtures/sed/input.txt"], hard=True)
    sed(["-n", "/alpha/p", "/fixtures/sed/input.txt"])
    sed(["-n", "/alpha/!p", "/fixtures/sed/input.txt"], hard=True)
    sed(["s/^/> /", "/fixtures/sed/input.txt"])
    sed(["s/$/ </", "/fixtures/sed/input.txt"])
    sed(["y/abc/xyz/", "/fixtures/sed/input.txt"], hard=True)
    sed(["-n", "1p;3p", "/fixtures/sed/input.txt"], hard=True)
    sed(["-e", "s/a/A/", "-e", "s/b/B/", "/fixtures/sed/input.txt"])
    sed(["-f", "/fixtures/sed/script.sed", "/fixtures/sed/input.txt"])
    sed(["-s", "s/a/A/", "/fixtures/sed/input.txt", "/fixtures/text/alpha.txt"], hard=True)
    sed(["s/a/A/2", "/fixtures/sed/input.txt"], hard=True)
    sed(["s/a/A/gp"], stdin="alpha beta\n", edge=True)
    sed(["-n", "s/a/A/p"], stdin="alpha beta\n")
    sed(["s/a/A/"], stdin="alpha beta\n")
    sed(["s/^$/EMPTY/"], stdin="a\n\nb\n")
    sed(["/^$/d"], stdin="a\n\nb\n")
    sed(["2a\\added"], stdin="a\nb\n", hard=True)
    sed(["2i\\inserted"], stdin="a\nb\n", hard=True)
    sed(["2c\\changed"], stdin="a\nb\n", hard=True)
    sed(["1q"], stdin="a\nb\nc\n", edge=True)
    sed(["-n", "1q; p"], stdin="a\nb\n", hard=True)
    sed(["$a\\end"], stdin="a\nb\n", hard=True)
    sed(["s/\\(a\\)\\(l\\)/\\2\\1/g"], stdin="alpha\n", hard=True, edge=True)
    sed(["s/alpha/ALPHA/", "/fixtures/sed/input.txt"])
    sed(["s/.*/[&]/", "/fixtures/sed/input.txt"], hard=True)
    sed(["-n", "/alpha/{p;}", "/fixtures/sed/input.txt"], hard=True)
    sed(["1!s/a/A/", "/fixtures/sed/input.txt"], hard=True)
    sed(["s/a/A/w /work/sed-out.txt"], stdin="a\n", edge=True)
    sed(["s/a/A/", "-"], stdin="a\n")
    sed(["-n", "2,3p", "-"], stdin="1\n2\n3\n4\n")
    sed(["-E", "s/[[:digit:]]+/D/g"], stdin="a1 b22\n", hard=True)
    sed(["s/[[:space:]]\\+/ /g"], stdin="a   b\n", hard=True)
    sed(["-n", "$="], stdin="a\nb\n")
    sed(["s/./X/"], stdin="abc\n")
    sed(["s/./X/2"], stdin="abc\n", hard=True)
    sed(["-e", "1d", "-e", "s/a/A/"], stdin="a\na\n")

    # findutils.
    def findutil(tool, args, **kwargs):
        add("findutils", tool, args, **kwargs)

    findutil("find", ["/fixtures/tree/a.txt"])
    findutil("find", ["/fixtures/tree", "-maxdepth", "1", "-name", "a.txt"])
    findutil("find", ["/fixtures/tree", "-maxdepth", "1", "-type", "f", "-name", "a.txt", "-print"])
    findutil("find", ["/fixtures/tree", "-maxdepth", "2", "-name", "c.txt"])
    findutil("find", ["/fixtures/tree", "-path", "*/sub/c.txt"])
    findutil("find", ["/fixtures/tree", "-name", "b.log"])
    findutil("find", ["/fixtures/tree", "-name", "*.log", "-maxdepth", "1"])
    findutil("find", ["/fixtures/tree", "-iname", "A.TXT"])
    findutil("find", ["/fixtures/tree", "-type", "d", "-name", "sub"])
    findutil("find", ["/fixtures/tree", "-type", "f", "-name", "empty.txt"])
    findutil("find", ["/fixtures/tree", "-empty", "-name", "empty.txt"])
    findutil("find", ["/fixtures/tree", "-maxdepth", "1", "-name", "a.txt", "-printf", "%f\\n"])
    findutil("find", ["/fixtures/tree", "-maxdepth", "1", "-name", "a.txt", "-printf", "%p|%f|%y\\n"])
    findutil("find", ["/fixtures/tree", "-maxdepth", "1", "-name", "a.txt", "-exec", "echo", "found", "{}", ";"])
    findutil("find", ["/fixtures/tree", "-maxdepth", "1", "-name", "a.txt", "-exec", "printf", "%s\\n", "{}", ";"], hard=True)
    findutil("find", ["/fixtures/tree", "-maxdepth", "1", "!", "-name", "a.txt", "-name", "b.log"])
    findutil("find", ["/fixtures/tree", "-maxdepth", "1", "-name", "a.txt", "-o", "-name", "missing.log"], hard=True)
    findutil("find", ["/fixtures/tree", "-maxdepth", "1", "-mindepth", "1", "-name", "a.txt"], hard=True)
    findutil("find", ["/fixtures/tree", "-maxdepth", "0"])
    findutil("find", ["/fixtures/tree", "-maxdepth", "1", "-type", "f", "-name", "*.txt", "-printf", "%f\\n"], hard=True)
    findutil("xargs", ["echo"], stdin="a b\nc d\n")
    findutil("xargs", ["-n1", "echo"], stdin="a b\nc d\n")
    findutil("xargs", ["-I", "{}", "echo", "found:{}"], stdin="a\nb\n")
    findutil("xargs", ["-0", "printf", "<%s>\\n"], stdin="a b\0c\0", hard=True)
    findutil("xargs", ["-n2", "printf", "%s-%s\\n"], stdin="a b c d\n")
    findutil("xargs", ["-r", "echo"], stdin="", edge=True)
    findutil("xargs", ["-t", "echo"], stdin="a\n", edge=True)
    findutil("xargs", ["-L1", "echo"], stdin="a b\nc d\n", hard=True)

    return cases
