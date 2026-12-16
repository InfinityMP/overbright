#!/usr/bin/env python3
"""The detmath lint (issue #700): the simulation crates and the handling code must not call the standard
library's transcendental float functions, whose last bit depends on the system's C library; they call
`ob_core::detmath` (crates/ob-core/src/detmath.rs) instead.

  detmath.py [REPO]              check the tree; exit 1 on a hit not in scripts/checks/detmath-allow.txt, or on an
                                 allow entry that no longer matches (a converted call is taken off the list)
  detmath.py --selfcheck [REPO]  plant a standard call in a copy of the tree: the check must fail on it

Banned (method or path form, f32 and f64): sin cos sin_cos tan asin acos atan atan2 hypot exp exp2 ln powf mul_add.
Scope: crates/ob-sim, ob-core (except detmath.rs), ob-net-proto, ob-net, ob-server, ob-world src/ and src/bin/game/sim/.
Skipped: comment lines, test files (tests.rs, *_tests.rs, tests/), and `#[cfg(test)]` items.
Allow file: <file><TAB><the line's text, trimmed><TAB><number of hits on such lines><TAB><why>; #701 empties it.
"""
import os, re, shutil, sys, tempfile

DIRS = ["crates/ob-sim/src", "crates/ob-core/src", "crates/ob-net-proto/src", "crates/ob-net/src",
        "crates/ob-server/src", "crates/ob-world/src", "src/bin/game/sim"]
NAMES = "sin|cos|sin_cos|tan|asin|acos|atan|atan2|hypot|exp|exp2|ln|powf|mul_add"
PAT = re.compile(r"(?:\.(?:%s)\s*\(|\bf(?:32|64)::(?:%s)\b)" % (NAMES, NAMES))
SKIP_FILE = {"crates/ob-core/src/detmath.rs"}


def is_test_file(p):
    b = os.path.basename(p)
    return b == "tests.rs" or b.endswith("_tests.rs") or "/tests/" in p


def scan_file(path):
    """Yield (lineno, trimmed text) of each hit outside comments and `#[cfg(test)]` items."""
    hits, depth, skip_depth, pending = [], 0, None, False
    with open(path, encoding="utf-8", errors="replace") as f:
        for n, line in enumerate(f, 1):
            code = line.split("//", 1)[0] if not line.lstrip().startswith("//") else ""
            if re.match(r"\s*#\[cfg\(.*\btest\b.*\)\]", code):
                pending = True
            in_test = skip_depth is not None
            if not in_test and not pending and PAT.search(code):
                hits.append((n, line.strip()))
            for ch in code:
                if ch == "{":
                    if pending and skip_depth is None:
                        skip_depth = depth
                        pending = False
                    depth += 1
                elif ch == "}":
                    depth -= 1
                    if skip_depth is not None and depth == skip_depth:
                        skip_depth = None
            if pending and code.rstrip().endswith(";") and not re.match(r"\s*#\[", code):
                pending = False  # a `#[cfg(test)] use ...;` item
    return hits


def collect(repo):
    found = {}
    for d in DIRS:
        for root, _, files in os.walk(os.path.join(repo, d)):
            for fn in sorted(files):
                if not fn.endswith(".rs"):
                    continue
                full = os.path.join(root, fn)
                rel = os.path.relpath(full, repo)
                if rel in SKIP_FILE or is_test_file(rel):
                    continue
                for n, text in scan_file(full):
                    found.setdefault((rel, text), []).append(n)
    return found


def load_allow(repo):
    allow = {}
    p = os.path.join(repo, "scripts/checks/detmath-allow.txt")
    if os.path.exists(p):
        for line in open(p, encoding="utf-8"):
            if not line.strip() or line.startswith("#"):
                continue
            c = line.rstrip("\n").split("\t")
            allow[(c[0], c[1])] = int(c[2])
    return allow


def check(repo):
    found, allow = collect(repo), load_allow(repo)
    bad = []
    for key, lines in sorted(found.items()):
        if len(lines) > allow.get(key, 0):
            bad.append("%s:%s: standard math call (use ob_core::detmath): %s" % (key[0], ",".join(map(str, lines)), key[1]))
    for key, n in sorted(allow.items()):
        if len(found.get(key, [])) < n:
            bad.append("%s: stale allow entry (converted? take it off scripts/checks/detmath-allow.txt): %s" % key)
    if bad:
        print("\n".join(bad))
        print("DETMATH: FAIL (%d)" % len(bad))
        return 1
    print("DETMATH: ok (%d hits allowed, %d files)" % (sum(len(v) for v in found.values()), len({k[0] for k in found})))
    return 0


def selfcheck(repo):
    tmp = tempfile.mkdtemp(prefix="detmath-self-")
    try:
        for d in DIRS + ["scripts/checks"]:
            if os.path.isdir(os.path.join(repo, d)):
                shutil.copytree(os.path.join(repo, d), os.path.join(tmp, d), ignore=shutil.ignore_patterns("target"))
        if check(tmp) != 0:
            print("DETMATH selfcheck: FAIL (the clean copy does not pass)")
            return 1
        planted = os.path.join(tmp, "crates/ob-sim/src/detmath_planted.rs")
        with open(planted, "w") as f:
            f.write("pub fn planted(x: f32) -> f32 { x.sin() + f32::powf(x, 2.0) }\n")
        print("--- planted:")
        rc = check(tmp)
        print("---")
        if rc == 0:
            print("DETMATH selfcheck: FAIL (a planted standard call passed)")
            return 1
        print("DETMATH selfcheck: ok (the planted call failed the check)")
        return 0
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    args = sys.argv[1:]
    sc = bool(args and args[0] == "--selfcheck")
    if sc:
        args = args[1:]
    repo = os.path.abspath(args[0] if args else os.path.join(os.path.dirname(__file__), "../.."))
    sys.exit(selfcheck(repo) if sc else check(repo))
