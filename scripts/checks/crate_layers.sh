#!/bin/bash
# crate_layers.sh [repo]: the workspace's layer check (ARCHITECTURE.md "Layers"). Fails (exit 1) when
#   1. a library module names a module of a higher layer that is not on the allow-list
#      (crate_layers.py: scripts/checks/crate-layers.txt, crate-layers-allow.txt; the programs in src/bin/ too),
#      or an allow-list line is no longer needed, or one of Studio's crates (crate-layers.txt `studio` line) names
#      the library `nfsu2` at all (no path in the code, no dependency in its Cargo.toml);
#   2. a workspace package depends (normal or build edge) on a package listed above it in crate-layers.txt
#      (`cargo metadata`), so the package graph only points down;
#   3. a package's dependency tree holds a crate its `forbid` line names (`cargo tree`);
#   4. the shipped packages' dependency tree turns on `dev-harness` in any workspace crate (`cargo tree -e
#      features`: every workspace package but devprobes, default features), so the developer harness is never
#      switched on behind the shipping build's back;
#   5. a package on crate-layers.txt's `wasm` line does not build for wasm32-unknown-unknown (when that target is
#      installed; a line says when it is not).
# Prints "CRATE LAYERS: ok (...)" and one line per part when clean. Needs python3 and cargo (no build: the
# lock file is read; only the wasm32 check compiles).
# The `cargo tree` outputs of parts 3 and 4 depend only on the manifests, the lock file, cargo's config and the
# toolchain: they are kept per hash of those (CRATE_LAYERS_CACHE, default <target folder>/crate-layers-cache;
# CRATE_LAYERS_CACHE=off: none), so a gate on a loaded machine (where each cargo call waits its turn for cargo's locks)
# reads them instead of starting ~40 cargo calls. A cached output is the very text cargo printed for the same inputs.
set -u -o pipefail
REPO=${1:-$(cd "$(dirname "$0")/../.." && pwd)}
cd "$REPO" || exit 2
HERE=scripts/checks
fail=0
python3 "$HERE/crate_layers.py" "$REPO" || fail=1

# ctree ARGS…: `cargo tree ARGS…` (stdout and stderr), from the cache when the same inputs gave it before. Only a
# successful run is kept.
CL_CACHE=${CRATE_LAYERS_CACHE:-${CARGO_TARGET_DIR:-$REPO/target}/crate-layers-cache}
CL_KEY=""
if [ "$CL_CACHE" != off ]; then
  CL_KEY=$( { cargo --version; rustc -vV; git ls-files -co --exclude-standard -- Cargo.lock '*Cargo.toml' '.cargo/*' 'rust-toolchain*' \
    | LC_ALL=C sort | while IFS= read -r f; do [ -f "$f" ] && { echo "== $f"; cat "$f"; }; done; } | sha256sum | cut -c1-32) || CL_KEY=""
  [ -n "$CL_KEY" ] && mkdir -p "$CL_CACHE/$CL_KEY" 2> /dev/null || CL_KEY=""
fi
ctree() {
  local f="" out rc
  [ -z "$CL_KEY" ] || f="$CL_CACHE/$CL_KEY/$(printf '%s ' "$@" | sha256sum | cut -c1-32)"
  if [ -n "$f" ] && [ -f "$f" ]; then cat "$f"; return 0; fi
  out=$(cargo tree "$@" 2>&1); rc=$?
  if [ $rc = 0 ] && [ -n "$f" ]; then printf '%s\n' "$out" > "$f.$$" && mv "$f.$$" "$f"; fi
  printf '%s\n' "$out"; return $rc
}

# The metadata goes to the script through a file: as one argument it passed the kernel's 128 KB limit for a single argument.
meta=$(mktemp) && trap 'rm -f "$meta"' EXIT
cargo metadata --format-version 1 --no-deps --locked > "$meta" 2>/dev/null || { echo "CRATE LAYERS: cargo metadata failed"; exit 2; }
out=$(python3 -c '
import json, sys
meta = json.load(open(sys.argv[1], encoding="utf-8")); order = []; forbid = {}
for line in open(sys.argv[2], encoding="utf-8"):
    w = line.split("#")[0].split()
    if len(w) == 2 and w[0] == "package": order.append(w[1])
rank = {p: i for i, p in enumerate(order)}
names = {p["name"] for p in meta["packages"]}
bad = []
for p in meta["packages"]:
    me = p["name"]
    if me not in rank:
        bad.append(me + ": not listed in crate-layers.txt (package lines)"); continue
    for d in p["dependencies"]:
        dn, kind = d["name"], d.get("kind") or "normal"
        if dn not in names or kind == "dev": continue
        if rank.get(dn, -1) >= rank[me]:
            bad.append(f"{me} -> {dn} ({kind}): not below it")
for b in bad: print("  " + b)
print("PACKAGES " + " ".join(o for o in order if o in names))
' "$meta" "$HERE/crate-layers.txt") || { echo "CRATE LAYERS: package check failed"; exit 2; }
pk=$(echo "$out" | sed -n 's/^PACKAGES //p')
if echo "$out" | grep -q '^  '; then echo "CRATE LAYERS: package dependencies pointing up:"; echo "$out" | grep '^  '; fail=1
else echo "CRATE LAYERS: packages ok (bottom to top: $pk)"; fi

while read -r _ p crates; do
  case " $pk " in *" $p "*) ;; *) continue ;; esac
  tree=$(ctree -p "$p" -e normal,build --prefix none --locked) || { echo "CRATE LAYERS: cargo tree -p $p failed"; fail=1; continue; }
  hit=""
  for c in $crates; do grep -q "^$c v" <<< "$tree" && hit="$hit $c"; done
  if [ -n "$hit" ]; then echo "CRATE LAYERS: $p's dependency tree has:$hit"; fail=1
  else echo "CRATE LAYERS: $p has none of: $crates"; fi
done < <(grep -E '^forbid ' "$HERE/crate-layers.txt" | sed 's/#.*//')

bash "$HERE/wasm32.sh" "$REPO" || fail=1

# One tree of the shipped packages with their features: a `feature "dev-harness"` line in it is a dev-harness turned on.
# Only then the inverted tree of each package names whose (as before); none: no package's inverted tree can hold one.
harness=0
all=$(ctree --workspace --exclude devprobes -e normal,build,features --prefix none --locked) || { echo "CRATE LAYERS: cargo tree --workspace failed"; exit 2; }
if grep -q 'feature "dev-harness"' <<< "$all"; then
  for p in $pk; do
    [ "$p" = devprobes ] && continue
    n=$(ctree --workspace --exclude devprobes -e normal,build,features -i "$p" --prefix none --locked 2>/dev/null | grep -c 'feature "dev-harness"')
    [ "$n" = 0 ] || { echo "CRATE LAYERS: the shipped packages turn on $p's dev-harness"; harness=1; fail=1; }
  done
  [ $harness = 1 ] || { echo "CRATE LAYERS: the shipped packages turn on a dev-harness (no package's inverted tree names it):"; grep 'feature "dev-harness"' <<< "$all" | sort -u | head -5; fail=1; }
fi
grep -q 'feature "dev-harness"' <<< "$all" || echo "CRATE LAYERS: dev-harness off in the shipped packages"
exit $fail
