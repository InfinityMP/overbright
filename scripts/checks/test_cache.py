#!/usr/bin/env python3
"""test_cache.py [repo]: the test-cache rule. A crate whose dependency tree holds ob-assets (the asset cache) and that
has tests must turn on ob-core's `dev-harness` in its [dev-dependencies]; without it ob_core::platform::dirs::cache()
does not redirect a test binary to the test cache and the tests write the player's own ~/.cache/overbright.
Exempt: the game package `nfsu2` (its tests run with `--features dev-harness`) and devprobes (no tests).
Prints "TEST CACHE: ok (...)" and exits 0, or the offending crates and exits 1."""
import json, os, subprocess, sys

REPO = sys.argv[1] if len(sys.argv) > 1 else os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "../.."))
EXEMPT = {"nfsu2", "devprobes"}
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
if bad:
    for n in bad:
        print(f"TEST CACHE: {n} reaches the asset cache and has tests, but [dev-dependencies] lacks "
              f'ob-core = {{ path = "../ob-core", features = ["dev-harness"] }}')
    sys.exit(1)
print(f"TEST CACHE: ok ({len(checked)} crates with tests and the asset cache enable ob-core/dev-harness: {' '.join(checked)})")
