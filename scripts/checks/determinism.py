#!/usr/bin/env python3
"""determinism.py RULE [repo]: static checks that a PC's setup cannot change a simulation result (#702).

  clock   no wall-clock read in the simulation (Instant::now, SystemTime, .elapsed(), ...)
  dirs    no direct std::fs::read_dir in code that loads data: it goes through ob_core::dir_order::read_dir
  pin     the release build's Rust toolchain is pinned to one exact version with checksums

Scope: scripts/checks/determinism-scope.txt; fine hits: scripts/checks/determinism-allow.txt.
Prints every hit as file:line and exits 1 on any (also an allow-list line that no longer matches);
prints "DETERMINISM <rule>: ok (...)" otherwise."""
import os, re, sys

RULE = sys.argv[1] if len(sys.argv) > 1 else ""
REPO = os.path.abspath(sys.argv[2]) if len(sys.argv) > 2 else os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))

CLOCK = re.compile(r"\b(?:Instant::now|SystemTime|UNIX_EPOCH|Utc::now|Local::now|OffsetDateTime::now)\b|\.elapsed\(\)|\.duration_since\(")
DIRS = re.compile(r"\bfs::read_dir\(|\bWalkDir\b|\bwalkdir::")


def read_table(name):
    p = os.path.join(REPO, "scripts/checks", name)
    rows = []
    if os.path.exists(p):
        for l in open(p, encoding="utf-8"):
            l = l.rstrip("\n")
            if l and not l.startswith("#"):
                rows.append(l.split("\t"))
    return rows


def under(rel, prefix):
    return rel == prefix or rel.startswith(prefix + "/")


def is_test_file(rel):
    b = os.path.basename(rel)
    return b == "tests.rs" or b.endswith("_tests.rs") or b.startswith("test_") or "/tests/" in rel or "/tests." in rel


def code_lines(text):
    """(number, line) of the non-test, non-comment lines of one file."""
    lines = text.split("\n")
    cut = len(lines)
    for i, s in enumerate(lines):
        if s.startswith("#[cfg(test)]") or s.startswith("#[cfg(all(test"):
            if i + 1 < len(lines) and re.match(r"(pub(\([a-z]+\))? )?mod \w+ *(\{|;)?", lines[i + 1]):
                cut = i
                break
    return [(n + 1, s) for n, s in enumerate(lines[:cut]) if not s.strip().startswith("//")]


def rs_files(prefix):
    root = os.path.join(REPO, prefix)
    if os.path.isfile(root):
        return [prefix]
    out = []
    for d, ds, fs in os.walk(root):
        ds[:] = sorted(x for x in ds if x != "target")
        for f in sorted(fs):
            if f.endswith(".rs"):
                out.append(os.path.relpath(os.path.join(d, f), REPO))
    return out


def scoped(kind):
    rows = read_table("determinism-scope.txt")
    inc = [r[1] for r in rows if r[0] == kind]
    exc = [r[1] for r in rows if r[0] == kind + "-skip"]
    files = []
    for p in inc:
        for f in rs_files(p):
            if f not in files and not any(under(f, e) for e in exc) and not is_test_file(f):
                files.append(f)
    return files


def scan(rule, regex, kind, what):
    allow = {(r[1], r[2]): False for r in read_table("determinism-allow.txt") if r[0] == rule}
    files = scoped(kind)
    bad = []
    for rel in files:
        text = open(os.path.join(REPO, rel), encoding="utf-8", errors="replace").read()
        for n, s in code_lines(text):
            if regex.search(s):
                key = (rel, s.strip())
                if key in allow:
                    allow[key] = True
                else:
                    bad.append(f"{rel}:{n}: {s.strip()}")
    stale = [f"{k[0]}\t{k[1]}" for k, used in allow.items() if not used]
    if bad:
        print(f"DETERMINISM {rule}: {what}:")
        print("\n".join("  " + b for b in bad))
    if stale:
        print(f"DETERMINISM {rule}: listed in determinism-allow.txt but gone (take it off the list):")
        print("\n".join("  " + s for s in stale))
    if bad or stale:
        sys.exit(1)
    print(f"DETERMINISM {rule}: ok ({len(files)} files, {len(allow)} allowed)")


def pin():
    dirs = os.path.join(REPO, "scripts/release/container")
    files = sorted(f for f in os.listdir(dirs) if f.startswith("Containerfile")) if os.path.isdir(dirs) else []
    if not files:
        print("DETERMINISM pin: no Containerfile in scripts/release/container: the release's toolchain is not pinned")
        sys.exit(1)
    bad, versions = [], {}
    for f in files:
        text = open(os.path.join(dirs, f), encoding="utf-8").read()
        m = re.search(r"^ARG RUST_VERSION=(\S+)\s*$", text, re.M)
        if not m:
            bad.append(f"{f}: no `ARG RUST_VERSION=<x.y.z>` line")
            continue
        if not re.fullmatch(r"\d+\.\d+\.\d+", m.group(1)):
            bad.append(f"{f}: RUST_VERSION={m.group(1)} is not one exact release (x.y.z; no stable, beta or nightly)")
        versions[f] = m.group(1)
        shas = re.findall(r"^ARG (SHA_\w+)=(\S*)\s*$", text, re.M)
        names = {n for n, _ in shas}
        for need in ("SHA_RUSTC", "SHA_CARGO", "SHA_STD_LINUX"):
            if need not in names:
                bad.append(f"{f}: no `ARG {need}=<sha256>` line")
        for n, v in shas:
            if not re.fullmatch(r"[0-9a-f]{64}", v):
                bad.append(f"{f}: {n} is not a 64-digit sha256")
        for n in names:
            if f"${n}" not in text:
                bad.append(f"{f}: {n} is declared but never checked against a download")
        if "$RUST_VERSION" not in text.replace("${RUST_VERSION}", "$RUST_VERSION").split("RUN", 1)[-1]:
            bad.append(f"{f}: the download does not use $RUST_VERSION")
        code = "\n".join(l for l in text.split("\n") if not l.lstrip().startswith("#"))
        if re.search(r"rustup|rust:latest|rustlang/rust|toolchain install|curl[^\n]*sh\.rustup", code):
            bad.append(f"{f}: installs Rust another way than the pinned archives")
    if len(set(versions.values())) > 1:
        bad.append("the Containerfiles pin different versions: " + ", ".join(f"{f} {v}" for f, v in sorted(versions.items())))
    if bad:
        print("DETERMINISM pin: the release toolchain pin is broken:")
        print("\n".join("  " + b for b in bad))
        sys.exit(1)
    print(f"DETERMINISM pin: ok (rustc {next(iter(versions.values()))}, {len(files)} Containerfiles)")


if RULE == "clock":
    scan("clock", CLOCK, "sim", "a wall-clock read in the simulation (a tick reads the tick clocks, ob_core::game_clock; or list it in scripts/checks/determinism-allow.txt with its reason)")
elif RULE == "dirs":
    scan("dirs", DIRS, "load", "a direct directory listing (use ob_core::dir_order::read_dir and do not depend on the order; or list it in scripts/checks/determinism-allow.txt with its reason)")
elif RULE == "pin":
    pin()
else:
    print(__doc__)
    sys.exit(2)
