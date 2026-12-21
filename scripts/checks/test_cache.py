#!/usr/bin/env python3
"""test_cache.py [repo]: the test-cache rule. A crate whose dependency tree holds ob-assets (the asset cache) and that
has tests must turn on ob-core's `dev-harness` in its [dev-dependencies]; without it ob_core::platform::dirs::cache()
does not redirect a test binary to the test cache and the tests write the player's own ~/.cache/overbright.
Second rule: a source file of such a crate that starts a program with the game's data root (`Command::new(` and
`.env("NFSU2_ROOT"` in one file: the real game as a child) must hand it this process's cache folder (`pass_to_child` or
`NFSU2_CACHE_DIR` in the file); a child's own defaults are the player's or the developer's folder (`~/.cache/overbright-dev`),
whatever redirects the test process itself. Launcher files are exempt (their tests start a stub game).
Exempt: the game package `nfsu2`, the game program's library `ob-game` and its harness `ob-game-dev` (their tests run with `--features dev-harness`)
and devprobes (no tests).
Prints "TEST CACHE: ok (...)" and exits 0, or the offending crates and exits 1."""
import json, os, subprocess, sys

REPO = sys.argv[1] if len(sys.argv) > 1 else os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "../.."))
EXEMPT = {"nfsu2", "ob-game", "ob-game-dev", "devprobes"}
m = json.loads(subprocess.run(["cargo", "metadata", "--format-version", "1", "--offline", "--no-deps"], cwd=REPO,
                              check=True, capture_output=True, text=True).stdout)
P = {p["name"]: p for p in m["packages"]}


def closure(n, seen):
    for d in P[n]["dependencies"]:
        if d["name"] in P and d["kind"] != "dev" and d["name"] not in seen:
            seen.add(d["name"])
            closure(d["name"], seen)
    return seen


def has_tests(p):
    d = os.path.dirname(p["manifest_path"])
    if any("test" in t["kind"] for t in p["targets"]):
        return True
    for root, _, files in os.walk(os.path.join(d, "src")):
        for f in files:
            if f.endswith(".rs") and "#[cfg(test)]" in open(os.path.join(root, f), encoding="utf-8", errors="replace").read():
                return True
    return False


bad, checked = [], []
for n, p in sorted(P.items()):
    if n in EXEMPT or n == "ob-assets" or "ob-assets" not in closure(n, set()) or not has_tests(p):
        continue
    checked.append(n)
    if not any(d["name"] == "ob-core" and d["kind"] == "dev" and "dev-harness" in d["features"] for d in p["dependencies"]):
        bad.append(n)
# Second rule: children that are the real game.
CHILD_EXEMPT_DIRS = {"ob-launcher"}
child_bad = []
for n in checked:
    if n in CHILD_EXEMPT_DIRS:
        continue
    d = os.path.dirname(P[n]["manifest_path"])
    for sub in ("src", "tests"):
        for root, _, files in os.walk(os.path.join(d, sub)):
            for f in files:
                if not f.endswith(".rs"):
                    continue
                path = os.path.join(root, f)
                t = open(path, encoding="utf-8", errors="replace").read()
                if "Command::new(" in t and '.env("NFSU2_ROOT"' in t and "pass_to_child" not in t and "NFSU2_CACHE_DIR" not in t:
                    child_bad.append(os.path.relpath(path, REPO))
for f in child_bad:
    print(f"TEST CACHE: {f} starts a program with NFSU2_ROOT (the game) but does not pass it the cache folder "
          f"(ob_core::cache::pass_to_child(&mut cmd))")
if child_bad:
    sys.exit(1)
if bad:
    for n in bad:
        print(f"TEST CACHE: {n} reaches the asset cache and has tests, but [dev-dependencies] lacks "
              f'ob-core = {{ path = "../ob-core", features = ["dev-harness"] }}')
    sys.exit(1)
print(f"TEST CACHE: ok ({len(checked)} crates with tests and the asset cache enable ob-core/dev-harness: {' '.join(checked)})")
