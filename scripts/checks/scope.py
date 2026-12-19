#!/usr/bin/env python3
"""Affected-test scope of a diff (docs/developing/checks.md "Affected tests").

  scope.py [--repo DIR] (--base COMMIT | --files FILE|-) [--all]

Prints shell-evaluable lines: SCOPE_MODE (scoped|all), SCOPE_CRATES (the affected crates), SCOPE_TEST (the crates whose
tests run), SCOPE_RUN (the parts that run, scope-parts.txt; `tests` and the cheap lint steps always), SCOPE_SKIP (the
parts left out), SCOPE_LINE (the line the checks and the GATE line show).

The changed files are the working tree against BASE (committed, staged, unstaged and untracked), or the lines of FILE.
Safety: anything that is not a `.rs` file inside a crate's src/, tests/ or examples/ (a manifest, the lock file, a build
script, a shader, a fixture, a script) runs everything, as does an empty diff, `--all` or CHECKS_SCOPE=all.
The one exception is documentation that no code reads (doc_kind, doc_readers): a Markdown page of docs/ or of the
root, or a picture of docs/ (not docs/evidence, not the asset-format examples). Such a file counts only for the crates
whose Rust code names it (its path, a folder above it, or its file name when that is unique); a page no code names
affects no crate at all (SCOPE_NONE=1: checks.sh runs its lints and no build or test). SCOPE_NONE is 0 otherwise.
"""
import json, os, re, shlex, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
PARTS = ["bin", "parity.images", "parity.window", "parity.enhanced", "parity.shots", "parity.audio", "parity.sim",
         "parity.rate", "studio_shots", "crossbuild"]


def sh(cmd, cwd):
    return subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, check=True).stdout


def metadata(repo):
    m = json.loads(sh(["cargo", "metadata", "--no-deps", "--format-version", "1", "--offline"], repo))
    ws = set(m["workspace_members"])
    pk = {}
    for p in m["packages"]:
        if p["id"] in ws:
            pk[p["name"]] = {"dir": os.path.relpath(os.path.dirname(p["manifest_path"]), repo),
                             "deps": {d["name"] for d in p["dependencies"]}}
    default = {p["name"] for p in m["packages"] if p["id"] in set(m["workspace_default_members"])}
    for v in pk.values():
        v["deps"] &= set(pk)
    return pk, default


def changed_files(repo, base):
    out = sh(["git", "diff", "--name-only", "--no-renames", base], repo).splitlines()
    out += sh(["git", "ls-files", "--others", "--exclude-standard"], repo).splitlines()
    return sorted({f for f in out if f})


def owner(path, pk):
    """The crate a .rs file under src/, tests/ or examples/ belongs to, else None."""
    best = None
    for n, v in pk.items():
        d = v["dir"]
        rel = path if d == "." else (path[len(d) + 1:] if path.startswith(d + "/") else None)
        if rel is None or not path.endswith(".rs"):
            continue
        if rel.split("/")[0] not in ("src", "tests", "examples"):
            continue
        if best is None or len(v["dir"]) > len(pk[best]["dir"]):
            best = n
    return best


IMAGES = (".png", ".jpg", ".jpeg", ".gif", ".svg", ".webp")
# Folders whose files tests read as data (and build paths for with format!): never ignored.
DATA_DIRS = ("docs/evidence/", "docs/modding/asset-format/")


def doc_kind(f):
    """"text" for a Markdown page of the root or of docs/, "image" for a picture of docs/, else None (not ignorable)."""
    if f.startswith(DATA_DIRS):
        return None
    if f.endswith(".md") and ("/" not in f or f.startswith("docs/")):
        return "text"
    if f.startswith("docs/") and f.lower().endswith(IMAGES):
        return "image"
    return None


def rust_sources(repo):
    """[(path, text without whole-line comments)] of every Rust file of the tree, or None when one cannot be read."""
    out = sh(["git", "ls-files", "-co", "--exclude-standard", "-z"], repo).split("\0")
    res = []
    for f in out:
        if f.endswith(".rs") and os.path.isfile(os.path.join(repo, f)):
            try:
                with open(os.path.join(repo, f), encoding="utf-8", errors="replace") as fh:
                    t = fh.read()
            except OSError:
                return None
            res.append((f, "\n".join(l for l in t.splitlines() if not l.lstrip().startswith("//"))))
    return res


def doc_readers(repo, pk, docs):
    """The crates whose Rust code names one of the doc files, or None when that cannot be told (-> everything).
    Named: the repository path (`docs/x/y.md`, any `../` before it), a folder above it with at least two parts
    (`docs/modding/asset-format"`, `docs/x/{name}`), or its file name when no other tracked file has that name.
    A root file is named by `../NAME`, or by `"NAME"` in the root package's code and in Rust files outside every
    crate's src/tests/examples (build scripts, probes). A Rust file outside the crates that names the file counts as
    every crate (None)."""
    srcs = rust_sources(repo)
    if srcs is None:
        return None
    names = {}
    for f in sh(["git", "ls-files", "-co", "--exclude-standard"], repo).splitlines():
        names[os.path.basename(f)] = names.get(os.path.basename(f), 0) + 1
    pats = []
    for d in docs:
        if "/" in d:
            ps, rq = [r"(?<![\w.-])" + re.escape(d) + r"(?![\w-])"], None
        else:
            ps, rq = [r"(?:\.\./)+" + re.escape(d) + r"(?![\w-])"], re.compile(r"\"/?" + re.escape(d) + r"(?![\w-])")
        parts = d.split("/")
        for i in range(2, len(parts)):
            ps.append(r"(?<![\w.-])" + re.escape("/".join(parts[:i])) + r"(?:/?[\"']|/[{%])")
        if names.get(parts[-1], 0) == 1:
            ps.append(r"(?<![\w.-])" + re.escape(parts[-1]) + r"(?![\w-])")
        needles = ["/".join(parts[:i]) for i in range(2, len(parts))] + [d] + ([parts[-1]] if names.get(parts[-1], 0) == 1 else [])
        pats.append((re.compile("|".join(ps)), rq, tuple(needles)))
    crates = set()
    for f, text in srcs:
        c = owner(f, pk)
        for rx, rq, nd in pats:
            if not any(n in text for n in nd):
                continue
            if rx.search(text) or (rq is not None and (c is None or pk[c]["dir"] == ".") and rq.search(text)):
                if c is None:
                    return None
                crates.add(c)
    return crates


def closure(pk, name):
    seen, todo = set(), [name]
    while todo:
        n = todo.pop()
        if n in seen or n not in pk:
            continue
        seen.add(n)
        todo += pk[n]["deps"]
    return seen


def part_crates(pk, spec):
    cs = []
    for w in spec:
        if w.startswith("@"):
            cs = sorted(set(cs) | closure(pk, w[1:]))
        elif w.startswith("-"):
            cs = [c for c in cs if c != w[1:]]
        else:
            cs = sorted(set(cs) | {w})
    return set(cs)


def parts_table():
    t = {}
    for line in open(os.path.join(HERE, "scope-parts.txt")):
        w = line.split("#")[0].split()
        if w:
            t[w[0]] = w[1:]
    return t


def decide(pk, default, files, force_all=False, force_why="", repo=None):
    """-> (mode, why, affected)"""
    if force_all:
        return "all", force_why, set()
    if not files:
        return "all", "no changed file found", set()
    changed, docs = set(), []
    for f in files:
        base = os.path.basename(f)
        if base in ("Cargo.toml", "Cargo.lock") or base == "build.rs" or f.startswith("build_support/"):
            return "all", f"{f} (manifest, lock file or build script)", set()
        c = owner(f, pk)
        if c is None and doc_kind(f) and repo is not None:
            docs.append(f)
        elif c is None:
            return "all", f"{f} (not a Rust file in a crate's src/tests/examples)", set()
        else:
            changed.add(c)
    if docs:
        rd = doc_readers(repo, pk, docs)
        if rd is None:
            return "all", f"{docs[0]} (a doc that Rust code outside the crates may read)", set()
        changed |= rd
    aff, todo = set(), sorted(changed)
    while todo:
        n = todo.pop()
        if n in aff:
            continue
        aff.add(n)
        todo += [k for k, v in pk.items() if n in v["deps"]]
    return "scoped", "", aff


def main():
    a = sys.argv[1:]
    repo, base, files_from, force = os.getcwd(), None, None, False
    while a:
        k = a.pop(0)
        if k == "--repo": repo = a.pop(0)
        elif k == "--base": base = a.pop(0)
        elif k == "--files": files_from = a.pop(0)
        elif k == "--all": force = True
        else: sys.exit(f"scope.py: unknown argument {k}")
    pk, default = metadata(repo)
    why = "CHECKS_SCOPE=all" if force or os.environ.get("CHECKS_SCOPE") == "all" else ""
    if files_from:
        files = [l.strip() for l in (sys.stdin if files_from == "-" else open(files_from)) if l.strip()]
    elif base:
        files = changed_files(repo, base)
        br = sh(["git", "rev-parse", "--abbrev-ref", "HEAD"], repo).strip()
        if not why and (br in ("master", "main") or br.startswith("release")):
            why = f"branch {br}"
    else:
        sys.exit("scope.py: --base or --files needed")
    mode, why2, aff = decide(pk, default, files, bool(why), why, repo)
    why = why or why2
    table = parts_table()
    if mode == "all":
        run, skip, tests, crates = PARTS, [], sorted(default), sorted(default)
        line = f"scope: all ({why})"
    elif not aff:
        run, skip, tests, crates = [], PARTS, [], []
        line = "scope: none (only documentation no code reads: " + ", ".join(files[:3]) + (", ..." if len(files) > 3 else "") + ")"
    else:
        run = [p for p in PARTS if part_crates(pk, table[p]) & aff]
        skip = [p for p in PARTS if p not in run]
        tests = sorted(aff & default)
        crates = sorted(aff)
        shown = ", ".join(c for c in crates if c in default) or "none"
        sk = []
        if "bin" in skip: sk.append("game binary checks (selftest, prepare, shots, flows)")
        par = [p for p in skip if p.startswith("parity.")]
        if len(par) == 7: sk.append("parity")
        elif par: sk.append("parity " + ", ".join(p[7:] for p in par))
        line = f"scope: {shown} (affected)" + ("".join(f" - {s} skipped: no affected crate" for s in sk) if sk else "")
        if not tests: line = f"scope: no tested crate affected ({', '.join(crates)})"
    for k, v in (("SCOPE_MODE", mode), ("SCOPE_CRATES", " ".join(crates)), ("SCOPE_TEST", " ".join(tests)),
                 ("SCOPE_NONE", "1" if mode == "scoped" and not aff else "0"),
                 ("SCOPE_RUN", " ".join(run)), ("SCOPE_SKIP", " ".join(skip)), ("SCOPE_LINE", line)):
        print(f"{k}={shlex.quote(v)}")


if __name__ == "__main__":
    main()
