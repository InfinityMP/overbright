#!/bin/bash
# Merge gate (docs/developing/checks.md): the checks plus the parity of a base against this tree.
#
#   gate.sh OUTDIR BASE [extreme]
#
# BASE: a git commit of this repo (git archive) or a source directory (another copy of the repo).
# Runs checks.sh (CHECKS=fast|full, default fast) on this tree into OUTDIR/chk, builds BASE and this tree
# with perf.sh's full release profile (one target dir per tree), prints both md5s, and runs perf.sh parity
# with the deterministic shot targets (fast-shots.txt minus nondeterministic.txt, minus targets the base
# does not have; a target renamed since the base, scripts/checks/shot-renames.txt, runs under its old name on the
# base side: SHOT_BASE_MAP; a private fixture renamed since the base, scripts/checks/fixture-renames.txt, is linked
# under its old name in the parity's private set). "extreme": also the Extreme presets in the enhanced gate. The rate gate v2 on the new binary runs
# by default (in checks.sh full, else in the parity) and counts: RATE=strict (the default) fails on any difference
# across rates, RATE=1 on what scripts/checks/rate-columns.txt marks "fail" (since the final policy the same set),
# RATE=0 leaves it out; docs/developing/checks.md "Rate gate".
# Identical binaries: fine when the game's sources (src/, crates/, build_support/, build.rs, Cargo.*) are identical
# too (a docs, scripts or tools-only change such as examples/; reported as such); a FAILURE when they differ (a stale
# or wrong build: the parity would compare a binary with itself).
# GATE_EXCLUDE: extra rsync --exclude patterns (space separated) when copying the trees (scripts/local.env).
# Everything goes to OUTDIR (big disk, never /tmp); the source copies and perf-work are removed at the end.
set -u -o pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
. "$HERE/../lib/common.sh"
ck_local_env
# NFSU2_ROOT unset (the caller did not export it, and this tree has no scripts/local.env: it is git-ignored, so a fresh
# worktree has none): take the machine's file from this tree, else from the main worktree of the same repository.
if [ -z "${NFSU2_ROOT:-}" ]; then
  for f in "$REPO/scripts/local.env" "$(dirname "$(git -C "$REPO" rev-parse --path-format=absolute --git-common-dir 2>/dev/null)")/scripts/local.env"; do
    if [ -f "$f" ]; then
      . "$f" || ck_die "error while sourcing $f"
      if [ -n "${NFSU2_ROOT:-}" ]; then CK_LOCAL_ENV=$f; export CK_LOCAL_ENV; echo "gate: NFSU2_ROOT was not set; took it from $f"; break; fi
    fi
  done
fi
G=${1:?usage: gate.sh OUTDIR BASE [extreme]}; B=${2:?usage: gate.sh OUTDIR BASE [extreme]}
ck_need_root
ck_need_tools rsync git tar md5sum python3 cargo
rm -rf "$G"; mkdir -p "$G"; G=$(cd "$G" && pwd)
cd "$REPO" || exit 2
echo "gate: $(date -Is) repo $REPO base $B local env $CK_LOCAL_ENV"
export RATE=${RATE:-strict}
# Inside a gate: a check that would skip for lack of a tool or image it needs fails instead (crossbuild.sh).
export OB_IN_GATE=1
# Every tick of every run of the gate checks the floating-point control state (ob_core::float_env).
export NFSU2_FLOAT_ENV_CHECK=${NFSU2_FLOAT_ENV_CHECK:-1}
# The checks step builds with the gate profile (CHECKS_PROFILE, docs/developing/build-times.md); the parity's base and
# candidate are both built by perf.sh build with the shipped release profile, so the parity compares like with like.
export CHECKS_PROFILE=$CK_PROFILE
echo "gate: checks profile $CK_PROFILE; parity builds: release (both sides)"
# The player's folders before the gate (its builds, checks and parity); compared at the end (ck_player_snapshot).
ck_player_snapshot > "$G/player-before.txt"
[ -z "$PLAYER_DIRS" ] || ck_player_watch "$G/player-games.txt"
# CK_FAST_TMP (scripts/local.env, docs/developing/checks.md "RAM temp folders"): one per-gate folder in RAM (when there is
# room) for the short-lived outputs: this script's scratch data folders, and, through CK_FAST_RUN, the checks' scratch
# folders, asset cache and Wine prefix. Removed at the end and on any exit. Build outputs and results stay on the disk.
GT=$G/tmp
if ck_fast_open gate 6144; then
  GT=$(ck_fast_sub gate-tmp) || GT=$G/tmp
  echo "gate: scratch folders in RAM ($CK_FAST_DIR)"; trap 'ck_fast_close' EXIT
fi
# Affected tests (scope.py, docs/developing/checks.md "Affected tests"): the fast set against a commit base runs only what the
# diff can affect. CHECKS_SCOPE=all, the full set, a base folder, or a safety trigger (manifest, lock file, build script, shader,
# fixture, script, doc: anything but a Rust file in a crate) runs everything. checks.sh reads the same base (CHECKS_BASE).
GATE_SCOPED=0; SCOPE_RUN=""; SCOPE_LINE="scope: all (CHECKS_SCOPE=all)"
if [ "${CHECKS_SCOPE:-}" = all ]; then :
elif [ "${CHECKS:-fast}" != fast ]; then SCOPE_LINE="scope: all (${CHECKS} set)"
elif ! git rev-parse --verify -q "$B^{commit}" > /dev/null; then SCOPE_LINE="scope: all (base is a folder)"
else
  if SCOPE_OUT=$(python3 -I "$HERE/scope.py" --repo "$REPO" --base "$B"); then
    eval "$SCOPE_OUT"; [ "$SCOPE_MODE" != scoped ] || GATE_SCOPED=1; export CHECKS_BASE=$B
  else SCOPE_LINE="scope: all (scope.py failed)"; fi
fi
echo "gate: $SCOPE_LINE"
# The parity gates this diff can affect (scope-parts.txt); none: the parity, its two release builds included, is left out.
PG=${GATES:-images window enhanced shots audio sim}
case ${RATE:-strict} in 1|strict) [ "${CHECKS:-fast}" = full ] || PG="$PG rate" ;; esac
if [ $GATE_SCOPED = 1 ]; then F=""; for g in $PG; do case " $SCOPE_RUN " in *" parity.$g "*) F="$F $g" ;; esac; done; PG=${F# }; fi
PW="$G/perf-work"
PARITY_ON=1; [ $GATE_SCOPED = 0 ] || [ -n "$PG" ] || PARITY_ON=0
BINTXT=""
# The checks and the parity side by side (GATE_PARALLEL, default 1; 0: the checks first, then the parity, as before): the
# parity's builds and runs need nothing of the checks'. Its lines are printed after the checks' lines, as before; an early
# stop of the parity part (a failed build) ends the gate with its status after the checks have printed theirs.
checks_part() {
"$HERE/checks.sh" "${CHECKS:-fast}" "$G/chk" > "$G/checks.log" 2>&1; CRC=$?
if [ -f "$G/chk/checks.txt" ]; then
  grep -E '^(build|tests|data tests|selftest|online_off|prepare|shots|determinism|firstrace|firstdrag|postrace|playthrough|matrix|resolutions|lavapipe|wine_smoke|release_features|devprobes|fuzz|release|fresh|mouse[12]|wayland|selfcheck|soak|rate|player folders|FAIL|CHECKS)' "$G/chk/checks.txt"
else
  echo "gate: checks.sh wrote no checks.txt (rc $CRC): $(tail -3 "$G/checks.log" | tr '\n' ' ')"; [ $CRC != 0 ] || CRC=1
fi
}
parity_part() {
if [ $PARITY_ON = 0 ]; then
  echo "gate: parity skipped: no affected crate (${SCOPE_LINE#scope: })"
  PRC=0; SAME=0; SRC_SAME=1; BINTXT="not built (parity skipped)"
else
mkdir -p "$G/src-a" "$G/src-b" "$G/a" "$G/b"
EXC=(--exclude /target --exclude '/target-*' --exclude .git --exclude /scripts/local.env)
for x in ${GATE_EXCLUDE:-}; do EXC+=(--exclude "$x"); done
if [ -d "$B" ]; then rsync -a "${EXC[@]}" "$B/" "$G/src-a/" || { echo "gate: copying BASE $B failed"; exit 2; }
else git archive "$B" | tar -x -C "$G/src-a" || { echo "gate: BASE $B is neither a directory nor a commit"; exit 2; }; fi
rsync -a "${EXC[@]}" ./ "$G/src-b/" || { echo "gate: copying this tree failed"; exit 2; }
PW="$G/perf-work"
# The base binaries (game, pixdiff) are the same for every unit gated against one base commit: with GATE_BASE_CACHE=<dir>
# (machine-local, scripts/local.env) they are built once per key (base_cache.sh: the commit's tree, perf.sh's build
# step, toolchain, build environment) and reused, every sha256 checked; a base folder always builds.
BUILD_A=(env PERF_WORK="$PW" bash -c 'scripts/perf/perf.sh build "$1" "$2" > "$3" 2>&1' _ "$G/src-a" "$G/a/game" "$G/build-a.log")
BT0=$(date +%s)
if [ -n "${GATE_BASE_CACHE:-}" ] && git rev-parse --verify -q "$B^{commit}" > /dev/null; then
  BKEY=$(cd "$G/src-a" && "$HERE/base_cache.sh" key "$REPO" "$B" "$REPO/scripts/perf/perf.sh") || { echo "gate: base cache key failed"; exit 2; }
  (cd "$G/src-a" && "$HERE/base_cache.sh" inputs "$REPO" "$B" "$REPO/scripts/perf/perf.sh") > "$G/base-key.txt"
  BC=$("$HERE/base_cache.sh" get "$GATE_BASE_CACHE" "$BKEY" "$G/a" game pixdiff -- "${BUILD_A[@]}" 2> "$G/base-cache.log") \
    || { echo "gate: base build failed (see $G/build-a.log, $G/base-cache.log)"; exit 1; }
  case $BC in hit\ *) echo "base build from the cache: $BC" > "$G/build-a.log" ;; esac
  echo "gate: base build: cache ${BC%% *} ${BC#* } ($(( $(date +%s) - BT0 )) s)"
else
  "${BUILD_A[@]}" || { echo "gate: base build failed (see $G/build-a.log)"; exit 1; }
  echo "gate: base build: miss, no cache ($([ -n "${GATE_BASE_CACHE:-}" ] && echo "base is a folder" || echo "GATE_BASE_CACHE unset"); $(( $(date +%s) - BT0 )) s)"
fi
PERF_WORK=$PW scripts/perf/perf.sh build "$G/src-b" "$G/b/game" > "$G/build-b.log" 2>&1 || { echo "gate: new build failed (see $G/build-b.log)"; exit 1; }
md5sum "$G/a/game" "$G/b/game" | tee "$G/md5.txt"
SAME=0; SRC_SAME=1; SRC_DIFF=""
if [ "$(md5sum < "$G/a/game")" = "$(md5sum < "$G/b/game")" ]; then
  SAME=1
  for p in src crates build_support build.rs Cargo.toml Cargo.lock; do
    if [ -e "$G/src-a/$p" ] || [ -e "$G/src-b/$p" ]; then
      diff -rq "$G/src-a/$p" "$G/src-b/$p" > /dev/null 2>&1 || { SRC_SAME=0; SRC_DIFF="$SRC_DIFF $p"; }
    fi
  done
  if [ $SRC_SAME = 1 ]; then echo "gate: note: base and new binaries are identical and so are the game's sources (a change outside the game: docs, scripts, tools)"
  else echo "gate: FAIL: base and new binaries are identical although the game's sources differ ($SRC_DIFF ): a stale or wrong build; the parity would compare a binary with itself"; fi
fi
# The online-off check against the base (online_off.sh, #746): both builds under the socket tracer on the play and the LAN
# and Online tabs (no socket call), and the tabs' shots byte for byte the base's. Online stays opt-in; this must always hold.
OOC=0
scripts/checks/online_off.sh "$G/online-off" "$G/b/game" "$G/a/game" > "$G/online-off.log" 2>&1; OOC=$?
grep -E '^online_off: (PASS|FAIL)' "$G/online-off.log" | cut -c1-400 | sed 's/^/gate: /'
[ -n "${3:-}" ] && export ENH_PRESETS="${GATE_ENH_PRESETS:-extreme extreme_fsr}"
SC=${SHOT_CLOCK-0}
NONDET=" $(awk -v wall="$([ -z "$SC" ] && echo 1)" '!/^#/ && NF && ($2 == "always" || ($2 == "wallclock" && wall == 1)) {print $1}' "$HERE/nondeterministic.txt" | tr '\n' ' ') " || { echo "gate: cannot read nondeterministic.txt"; exit 2; }
# Only targets the base knows too (a new target has no base image), minus the nondeterministic ones.
KNOWN=" $(python3 "$HERE/shot_targets.py" "$G/src-a" "$G/a/game" | tr '\n' ' ') " || { echo "gate: shot_targets.py failed on the base"; exit 2; }
FAST=$(grep -v '^#' "$HERE/fast-shots.txt") || { echo "gate: no fast-shots.txt"; exit 2; }
CAND=""; for s in $FAST; do case $NONDET in *" $s "*) continue ;; esac; CAND="$CAND $s"; done
# A target the base knows under an old name (shot-renames.txt) is compared too: base OLD against new NEW.
PICK=$(printf '%s\n' $KNOWN | python3 "$HERE/shot_renames.py" pick - $CAND) || { echo "gate: shot_renames.py failed"; exit 2; }
SHOTS=$(awk '{printf " %s", $1}' <<< "$PICK"); SHOT_BASE_MAP=$(awk '$1 != $2 {printf "%s=%s ", $1, $2}' <<< "$PICK")
[ -n "$SHOTS" ] || { echo "gate: no parity shots (fast-shots.txt minus nondeterministic minus unknown to the base is empty)"; exit 2; }
echo "gate: parity shots:$SHOTS"
[ -z "$SHOT_BASE_MAP" ] || echo "gate: renamed shots (new=base): $SHOT_BASE_MAP"
# The shots with the clock pinned at 0, as checks.sh (all of fast-shots.txt repeat run to run).
export SHOTS SHOT_BASE_MAP NFSU2_SHOT_CLOCK=$SC
# The rate gate (RATE=strict by default, 1, or 0 = off): checks.sh full runs it (inherited RATE); with CHECKS=fast
# the parity's rate gate does. PG: the gates above, as far as the scope reaches them.
export RATE=${RATE:-strict}
GATES_RUN=$PG
# A differing rate flow keeps its tables and WAVs here (perf.sh rate_keep_evidence); not a folder gates-prune removes.
export RATE_FLOW_EVIDENCE_DIR=${RATE_FLOW_EVIDENCE_DIR:-$G/rate-evidence}
# The game binaries' own data folders (std::env::temp_dir) under OUTDIR, not /tmp.
mkdir -p "$GT"
# The harness reads the maintainer's private set from $OB_PRIVATE, else from the source folder its binary was built
# in (crates/ob-game-dev/src/dev/private.rs). A base binary taken from the cache was built in another gate's folder, which may
# be gone: both binaries read this gate's copy of the new tree unless the caller names a set.
# A private fixture renamed since the base (scripts/checks/fixture-renames.txt): the base binary reads it under its old
# name, so the parity's set has both names (a link OLD -> NEW). The links go into this gate's own copy: $G/src-b, or a
# copy of the caller's set made of links (cp -as), never into the caller's set itself.
PRIV="$G/src-b"
if [ -n "${OB_PRIVATE:-}" ]; then
  PRIV="$G/private-set"; mkdir -p "$PRIV" && cp -as "$(cd "$OB_PRIVATE" && pwd)/." "$PRIV/" || { echo "gate: cannot link the private set $OB_PRIVATE"; exit 2; }
fi
AL=$(python3 "$HERE/fixture_renames.py" alias "$PRIV") || { echo "gate: fixture_renames.py failed"; exit 2; }
[ "$AL" = "aliased 0" ] || echo "gate: renamed private fixtures: $AL under their old names for the base"
# ASSET_LAYER=1 (or a finished base set's folder): the parity with the new binary reading the game's files through the
# asset layer (NFSU2_BASE, crates/ob-assets/src/asset_layer.rs; the base binary ignores the variable): the same bytes from another
# source, so every hash must still match. With 1, NFSU2_ROOT is imported once into OUTDIR/base (read only).
if [ -n "${ASSET_LAYER:-}" ] && [ "$ASSET_LAYER" != 0 ]; then
  if [ "$ASSET_LAYER" = 1 ]; then
    ( cd "$G/src-b" && CARGO_TARGET_DIR="$PW/import-target" cargo build --release --locked -q -p ob-asset-format --bin overbright-import ) > "$G/import.log" 2>&1 \
      && "$PW/import-target/release/overbright-import" import --game "$NFSU2_ROOT" --base "$G/base" >> "$G/import.log" 2>&1 \
      || { echo "gate: FAIL: the asset layer's import failed (see $G/import.log)"; exit 1; }
    export NFSU2_BASE=$G/base/$(sed -n 's/^base=//p' "$G/import.log" | tail -1)
  else
    export NFSU2_BASE=$ASSET_LAYER
  fi
  echo "gate: asset layer on: the new binary reads through base set $NFSU2_BASE"
fi
TMPDIR="$GT" OB_PRIVATE="$PRIV" PERF_WORK=$PW GATES=$GATES_RUN scripts/perf/perf.sh parity "$G/parity" "$G/a/game" "$G/b/game" > "$G/parity.log" 2>&1; PRC=$?
grep -E '^(FAIL: |images|window|enhanced|shots|  shot |audio|sim|rate|RATE|PARITY)' "$G/parity.log" | cut -c1-240
if [ -n "${NFSU2_BASE:-}" ]; then
  # Every new-side run read through the layer (the exit line), none fell back because the set was refused.
  NL=$(find "$G/parity/new" -maxdepth 1 -name '*.log' | wc -l); LL=$(grep -l '^asset layer: .* from base set' "$G/parity/new"/*.log 2> /dev/null | wc -l)
  if [ "$NL" -gt 0 ] && [ "$NL" = "$LL" ]; then echo "asset layer: all $NL new runs read through the base set"
  else echo "FAIL: asset layer: $LL of $NL new runs read through the base set"; PRC=1; fi
  # And none of them read a game file from the folder: every name is the set's or known absent from the install.
  FL=$(grep -L '^asset layer: .*, 0 game files from the folder$' "$G/parity/new"/*.log 2> /dev/null | xargs -r grep -l '^asset layer: .* from base set' | wc -l)
  if [ "$FL" = 0 ]; then echo "asset layer: no new run read a game file from the game folder"
  else
    echo "FAIL: asset layer: $FL new runs read game files from the game folder:"
    grep -h '^asset layer: not in base set: ' "$G/parity/new"/*.log | sort | uniq -c | sort -rn | head -20
    PRC=1
  fi
fi
grep -q '^PARITY: ' "$G/parity.log" || { echo "gate: perf.sh parity ended without a verdict (rc $PRC): $(tail -3 "$G/parity.log" | tr '\n' ' ')"; [ $PRC != 0 ] || PRC=1; }
fi
}
if [ "${GATE_PARALLEL:-1}" != 0 ]; then
  rm -f "$G/parity-state.sh"
  ( parity_part; declare -p PRC SAME SRC_SAME OOC BINTXT > "$G/parity-state.sh" 2> /dev/null ) > "$G/parity-part.out" 2>&1 &
  PPART=$!
  checks_part
  wait $PPART; PPRC=$?
  cat "$G/parity-part.out"
  [ -s "$G/parity-state.sh" ] || exit $([ $PPRC != 0 ] && echo $PPRC || echo 2)
  . "$G/parity-state.sh"
else
  checks_part
  parity_part
fi
rm -rf "$G/src-a" "$G/src-b" "$G/private-set" "$PW" "$GT" "$G/base"
BRC=0; [ $SAME = 1 ] && [ $SRC_SAME = 0 ] && BRC=1
[ "${OOC:-0}" = 0 ] || BRC=1
if [ -n "$PLAYER_DIRS" ]; then
  ck_player_snapshot > "$G/player-after.txt"
  if D=$(ck_player_compare "$G/player-before.txt" "$G/player-after.txt"); then echo "gate: player folders unchanged"
  elif [ -s "$G/player-games.txt" ]; then
    echo "gate: the player's folders changed during the gate; not judged, a game of the player's own used them: $(tr '\n' ' ' < "$G/player-games.txt")"; echo "$D"
  else echo "gate: FAIL: the player's folders changed during the gate:"; echo "$D"; BRC=1; fi
  ck_player_watch_stop
fi
# What did not run here (each named on its own line above: the CHECKS line's "skipped:", the parity's "SKIP" lines)
# is counted on the verdict line too: a gate with skips is never a plain PASS.
SKC=$(python3 -I -c 'import json, sys; print(len(json.load(open(sys.argv[1]))["skipped"]))' "$G/chk/summary.json" 2> /dev/null || echo "?")
SKP=$(grep -cE '^[a-z][a-z ]*: SKIP' "$G/parity.log" 2> /dev/null); SKP=${SKP:-0}
SKN=""; [ "$SKC" = 0 ] && [ "$SKP" = 0 ] || SKN="; skipped: checks $SKC, parity $SKP (named above)"
echo "GATE: $([ $CRC = 0 ] && [ $PRC = 0 ] && [ $BRC = 0 ] && echo PASS || echo FAIL): checks rc=$CRC parity rc=$PRC online-off rc=${OOC:-0} binaries ${BINTXT:-$([ $SAME = 1 ] && { [ $SRC_SAME = 1 ] && echo "identical (sources identical)" || echo "IDENTICAL WITH DIFFERENT SOURCES"; } || echo differ)}$SKN; $SCOPE_LINE"
[ $CRC = 0 ] && [ $PRC = 0 ] && [ $BRC = 0 ]
