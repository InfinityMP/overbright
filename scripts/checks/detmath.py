#!/usr/bin/env python3
"""The detmath lint (issues #700, #701): the simulation crates and the handling code must not call the standard
library's transcendental float functions, whose last bit depends on the system's C library, nor `powi`, whose
helper differs between compilers and targets; they call `ob_core::detmath` (crates/ob-core/src/detmath.rs) and
write integer powers as explicit products instead. glam's own sin/cos/atan2 (Quat::from_rotation_z,
Vec2::from_angle, ...) must come from libm too: the workspace's glam has its `libm` feature on.

  detmath.py [REPO]              check the tree; exit 1 on any hit, on glam without `libm`, or on an entry in
                                 scripts/checks/detmath-allow.txt (the rollout, #701, emptied it: it stays empty)
  detmath.py --selfcheck [REPO]  plant a standard call, a powi, an allow entry and glam without libm in copies of
                                 the tree: the check must fail on each

Banned (method or path form, f32 and f64): sin cos sin_cos tan asin acos atan atan2 hypot exp exp2 exp_m1 ln ln_1p
log2 log10 cbrt powf powi mul_add sinh cosh tanh asinh acosh atanh; `f32::log` / `f64::log` in path form (a method
`.log(` is too often a logger's).
Scope: crates/ob-sim, ob-core (except detmath.rs), ob-net-proto, ob-net, ob-server, ob-world src/ and crates/ob-game/src/sim/.
Skipped: comment lines, test files (tests.rs, *_tests.rs, tests/), and `#[cfg(test)]` items.
"""
import os, re, shutil, sys, tempfile

DIRS = ["crates/ob-sim/src", "crates/ob-core/src", "crates/ob-net-proto/src", "crates/ob-net/src",
        "crates/ob-server/src", "crates/ob-world/src", "crates/ob-assets/src/handling", "crates/ob-game/src/sim"]
NAMES = ("sin|cos|sin_cos|tan|asin|acos|atan|atan2|hypot|exp|exp2|exp_m1|ln|ln_1p|log2|log10|cbrt|powf|powi|mul_add"
         "|sinh|cosh|tanh|asinh|acosh|atanh")
PAT = re.compile(r"(?:\.(?:%s)\s*\(|(?<!detmath::)\bf(?:32|64)::(?:%s|log)\b)" % (NAMES, NAMES))
# The workspace's glam line must carry the `libm` feature.
GLAM = re.compile(r'^glam\s*=\s*\{[^}]*features\s*=\s*\[[^\]]*"libm"', re.M)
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


def glam_libm(repo):
    try:
        return bool(GLAM.search(open(os.path.join(repo, "Cargo.toml"), encoding="utf-8").read()))
    except OSError:
        return False


def check(repo):
    found, allow = collect(repo), load_allow(repo)
    bad = []
    for key, lines in sorted(found.items()):
        hint = "write it as a product" if ".powi" in key[1] or "::powi" in key[1] else "use ob_core::detmath"
        bad.append("%s:%s: standard math call (%s): %s" % (key[0], ",".join(map(str, lines)), hint, key[1]))
    for key in sorted(allow):
        bad.append("%s: allow entry (the list stays empty since #701; convert the call): %s" % key)
    if not glam_libm(repo):
        bad.append('Cargo.toml: the workspace glam has no "libm" feature (its sin/cos/atan2 would be the system\'s)')
    if bad:
        print("\n".join(bad))
        print("DETMATH: FAIL (%d)" % len(bad))
        return 1
    files = sum(1 for d in DIRS for _, _, fs in os.walk(os.path.join(repo, d)) for f in fs if f.endswith(".rs"))
    print("DETMATH: ok (no standard math call in %d files; glam on libm)" % files)
    return 0


def selfcheck(repo):
    tmp = tempfile.mkdtemp(prefix="detmath-self-")
    try:
        for d in DIRS + ["scripts/checks"]:
            if os.path.isdir(os.path.join(repo, d)):
                shutil.copytree(os.path.join(repo, d), os.path.join(tmp, d), ignore=shutil.ignore_patterns("target"))
        shutil.copy(os.path.join(repo, "Cargo.toml"), os.path.join(tmp, "Cargo.toml"))
        if check(tmp) != 0:
            print("DETMATH selfcheck: FAIL (the clean copy does not pass)")
            return 1
        planted = os.path.join(tmp, "crates/ob-sim/src/detmath_planted.rs")
        allow = os.path.join(tmp, "scripts/checks/detmath-allow.txt")
        cargo = os.path.join(tmp, "Cargo.toml")
        clean_allow, clean_cargo = open(allow).read(), open(cargo).read()
        plants = [
            ("a standard call", planted, None, "pub fn planted(x: f32) -> f32 { x.sin() + f32::powf(x, 2.0) }\n"),
            ("a powi", planted, None, "pub fn planted(x: f32) -> f32 { x.powi(3) }\n"),
            ("an allow entry", allow, clean_allow, clean_allow + "crates/ob-sim/src/x.rs\tx.sin()\t1\tplanted\n"),
            ("glam without libm", cargo, clean_cargo, clean_cargo.replace('"libm", ', "").replace(', "libm"', "")),
        ]
        for what, path, restore, text in plants:
            with open(path, "w") as f:
                f.write(text)
            print("--- planted %s:" % what)
            rc = check(tmp)
            print("---")
            if restore is None:
                os.remove(path)
            else:
                with open(path, "w") as f:
                    f.write(restore)
            if rc == 0:
                print("DETMATH selfcheck: FAIL (%s passed)" % what)
                return 1
        print("DETMATH selfcheck: ok (a planted call, powi, allow entry and glam without libm each failed the check)")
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
