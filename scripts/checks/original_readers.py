#!/usr/bin/env python3
"""original_readers.py [repo] [--list]: the original-encoding ratchet (docs/modding/asset-format/import.md §4.3).

Overbright reads the original's files through parsers (crates/ob-formats/src/formats/*). Every kind that graduates
into open files (import.md §4.1) removes the need for its parsers outside the importer, and the goal is that none
is left in the game (#97). This check keeps the number from growing while that happens:

  * a crate or program that is not listed in scripts/checks/original-readers.txt must not name an original-encoding
    parser module of ob-formats (the `reader` lines of that file), and must not depend on ob-formats at all;
  * a listed crate must not name a parser module that its line does not list;
  * a line that no longer matches (the crate stopped using the module, or stopped depending on ob-formats) must be
    taken off the list: it only shrinks.

A new crate that needs a kind's data reads the kind's open files through the asset layer (a kind's loader in
ob-asset-format); a test or tool that only needs bytes of the install uses game_fs. Test code (from the first
`#[cfg(test)]` at the start of a line on, tests/, tests.rs, *_tests.rs) and the crate ob-formats itself are not counted.

Prints "ORIGINAL READERS: ok (...)" and exits 0, or the offending references and exits 1.
  --list   print the current uses in the list's format
"""
import os
import re
import sys

ARGS = [a for a in sys.argv[1:] if not a.startswith("--")]
REPO = ARGS[0] if ARGS else os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "../.."))
LIST = "--list" in sys.argv
LISTFILE = os.path.join(REPO, "scripts/checks/original-readers.txt")

readers, allow, depends = set(), {}, {}
for n, line in enumerate(open(LISTFILE, encoding="utf-8"), 1):
    line = line.split("#")[0].strip()
    if not line:
        continue
    w = line.split()
    if w[0] == "reader":
        readers.update(w[1:])
    elif w[0] == "uses":
        allow[w[1]] = set(w[2:])
    elif w[0] == "depends":
        depends[w[1]] = n
    else:
        print(f"original-readers.txt:{n}: unknown line {line!r}")
        sys.exit(2)

SKIP = ("/tests/", "/fuzz/", "/devprobes/", "/target/", "/ob-testkit/")


def unit_of(rel):
    """The crate (folder name) or program a file belongs to."""
    p = rel.split("/")
    if p[0] == "crates":
        return p[1]
    if p[0] == "src":
        return "nfsu2"
    return p[0]  # examples, tools, tests...


MOD = "|".join(sorted(readers, key=len, reverse=True))
PATH = re.compile(r"\bformats::(%s)\b" % MOD)
TREE = re.compile(r"\bformats::\{([^}]*)\}", re.S)


def uses_in(text):
    found = set()
    for line in text.splitlines():
        if line.startswith("#[cfg(test)]") or line.startswith("#[cfg(all(test"):
            break
        t = line.strip()
        if t.startswith("//"):
            continue
        for m in PATH.finditer(line):
            found.add(m.group(1))
    # `use ob_formats::formats::{a, b::C, self}` over several lines
    body = text.split("\n#[cfg(test)]")[0]
    for m in TREE.finditer(body):
        for item in m.group(1).split(","):
            head = item.strip().split("::")[0].split(" ")[0]
            if head in readers:
                found.add(head)
    return found


now = {}
for top in ("src", "crates", "examples", "tools"):
    for d, _, fs in os.walk(os.path.join(REPO, top)):
        for f in fs:
            if not f.endswith(".rs") or f == "tests.rs" or f.endswith("_tests.rs"):
                continue
            p = os.path.join(d, f)
            rel = os.path.relpath(p, REPO).replace(os.sep, "/")
            if any(s in "/" + rel for s in SKIP):
                continue
            u = unit_of(rel)
            if u == "ob-formats":
                continue
            m = uses_in(open(p, encoding="utf-8", errors="replace").read())
            if m:
                now.setdefault(u, set()).update(m)

# crates that depend on ob-formats (Cargo.toml: a [dependencies] line, not dev-dependencies)
deps = set()
for d in sorted(os.listdir(os.path.join(REPO, "crates"))) + ["."]:
    ct = os.path.join(REPO, "crates", d, "Cargo.toml") if d != "." else os.path.join(REPO, "Cargo.toml")
    if not os.path.isfile(ct):
        continue
    sect = ""
    for line in open(ct, encoding="utf-8"):
        s = line.strip()
        if s.startswith("["):
            sect = s
        elif sect in ("[dependencies]",) and re.match(r"ob-formats\s*=", s):
            deps.add("nfsu2" if d == "." else d)

if LIST:
    for u in sorted(deps):
        print(f"depends {u}")
    for u in sorted(now):
        print(f"uses {u} " + " ".join(sorted(now[u])))
    sys.exit(0)

bad = []
for u in sorted(now):
    extra = now[u] - allow.get(u, set())
    if extra:
        what = "a crate not on the list" if u not in allow else "a parser module its line does not list"
        bad.append(f"{u} reads the original's encoding directly ({what}): {' '.join(sorted(extra))}")
for u in sorted(deps):
    if u not in depends:
        bad.append(f"{u} depends on ob-formats (the original's parsers) and is not on the list")
for u in sorted(allow):
    stale = allow[u] - now.get(u, set())
    if stale:
        bad.append(f"original-readers.txt: {u} no longer uses {' '.join(sorted(stale))}: take it off the list")
for u in sorted(depends):
    if u not in deps:
        bad.append(f"original-readers.txt: {u} no longer depends on ob-formats: take it off the list")
if bad:
    print("\n".join(bad))
    print("ORIGINAL READERS: FAIL: read a kind's data through the asset layer (docs/modding/asset-format/import.md §4.3), "
          "or add the crate to scripts/checks/original-readers.txt with the reason it cannot yet")
    sys.exit(1)
print(f"ORIGINAL READERS: ok ({len(now)} crates read {sum(len(v) for v in now.values())} parser modules, {len(deps)} depend on ob-formats)")
