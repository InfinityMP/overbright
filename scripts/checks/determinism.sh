#!/bin/bash
# determinism.sh RULE [repo]: the static checks of #702 (docs/developing/determinism.md); RULE is
#   clock  no wall-clock read in the simulation crates
#   dirs   no direct directory listing in code that loads data (ob_core::dir_order::read_dir)
#   pin    the release's Rust toolchain is pinned (scripts/release/container/Containerfile*)
#   maps   no iteration of a hash map or set in the simulation whose order is not sorted away (clippy's
#          disallowed_methods, clippy.toml; the audited sites carry #[allow(..., reason = "...")]); needs cargo clippy
#   all    the four
# Exit status: 0 only when the rule holds.
HERE=$(cd "$(dirname "$0")" && pwd)
RULE=${1:-}; REPO=${2:-$(cd "$HERE/../.." && pwd)}
maps() {
  cd "$REPO" || return 2
  [ -f clippy.toml ] || { echo "DETERMINISM maps: no clippy.toml (the list of banned hash-order methods)"; return 1; }
  # The deny attribute must stand at the root of every part under the audit, or the lint does nothing there.
  # The simulation, and the whole dev harness (dev/mod.rs; shots and their targets, flows and their
  # parity lines, state hashes, traffic traces, the generated test set, the career bot's log).
  # MAPS_ROOTS (space-separated paths; selfcheck.sh's stub trees, which hold only a small package) replaces the list; the
  # default list is the real repository's, and there a missing root is a failure.
  local miss=0 f roots=${MAPS_ROOTS:-"crates/ob-sim/src/lib.rs crates/ob-assets/src/world/mod.rs crates/ob-game/src/sim/mod.rs crates/ob-game/src/update/mod.rs \
      crates/ob-game-dev/src/dev/mod.rs crates/ob-game-dev/src/dev/shot/mod.rs crates/ob-game-dev/src/dev/flow/mod.rs crates/ob-game-dev/src/dev/parity.rs crates/ob-game-dev/src/dev/state_hash.rs \
      crates/ob-game-dev/src/dev/traffic_tap.rs crates/ob-game-dev/src/dev/testset.rs crates/ob-game-dev/src/dev/playthrough.rs"}
  for f in $roots; do
    [ -f "$f" ] || { echo "DETERMINISM maps: $f is missing (an audited root; update scripts/checks/determinism.sh)"; miss=1; continue; }
    grep -q '^#!\[deny(clippy::disallowed_methods)\]' "$f" || { echo "DETERMINISM maps: $f lacks #![deny(clippy::disallowed_methods)]"; miss=1; }
  done
  [ $miss = 0 ] || return 1
  # The dev harness is a feature: without it the dev code is not compiled and the lint never sees it.
  local pk=${MAPS_PACKAGES:--p ob-sim -p ob-assets -p ob-game -p ob-game-dev -p nfsu2 --bins --lib --features nfsu2/dev-harness}
  # --no-deps: only the simulation's own packages are linted; -A clippy::all: only this one lint is a finding.
  # shellcheck disable=SC2086
  local out; out=$(cargo clippy -j "${CARGO_BUILD_JOBS:-6}" --no-deps $pk -- -A clippy::all 2>&1); local rc=$?
  local hits; hits=$(grep -A3 'use of a disallowed method' <<< "$out" | grep -E '^\s+--> ' | sed 's/^ *--> //' | sort -u)
  if [ -n "$hits" ]; then
    echo "DETERMINISM maps: iteration of a hash map or set in the simulation (sort it, use a BTreeMap, or audit the site with #[allow(clippy::disallowed_methods, reason = \"...\")]):"
    sed 's/^/  /' <<< "$hits"; return 1
  fi
  if [ $rc != 0 ]; then echo "DETERMINISM maps: clippy failed (rc $rc):"; tail -15 <<< "$out"; return 1; fi
  echo "DETERMINISM maps: ok (clippy, disallowed_methods: none left unaudited)"
}
case $RULE in
  clock|dirs|pin) exec python3 "$HERE/determinism.py" "$RULE" "$REPO" ;;
  maps) maps ;;
  all) rc=0; for r in clock dirs pin maps; do "$0" $r "$REPO" || rc=1; done; exit $rc ;;
  *) sed -n '2,10p' "$0"; exit 2 ;;
esac
