#!/bin/bash
# test_set.sh GAME GEN OUTDIR: the game on a generated test set alone (issue #92, docs/developing/checks.md "The test city").
#
#   GAME    the game binary built with the developer harness
#   GEN     the generator (cargo build -p ob-testcity --example gen)
#   OUTDIR  where the set, the pictures and the log go (made if missing; nothing in it is deleted)
#
# 1. GEN writes a game folder into OUTDIR/set: the folder holds the generated files only (the script lists them, checks
#    the marker and that the whole folder is small: no original data can be in it).
# 2. Every run below has the player's folders masked (home_mask.sh) and, when NFSU2_ROOT names an original install, that
#    folder replaced by an empty one in the run's own mount namespace: the original cannot be read, and the run's
#    NFSU2_ROOT is the set. The game starts on the set, races the circuit with the autopilot at 30, 60, 120 and 200 drawn
#    frames a second to the player's finish (`--shot testset_lap`, two laps) and the result line, without its rate, must be
#    the same at all four. Three pictures (the grid, early in the race, the second lap) are taken (`--shot testset`) and
#    must not be empty.
# Exit status: 0 only when every step passed; the last line is "TEST SET: ok ..." or "TEST SET: FAILED ...".
set -u
GAME=${1:-}; GEN=${2:-}; O=${3:-}
[ -n "$O" ] && [ -x "$GAME" ] && [ -x "$GEN" ] || { sed -n '2,16p' "$0"; exit 2; }
HERE=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$O"; O=$(cd "$O" && pwd)
ORIG=${NFSU2_ROOT:-}
SET=$O/set; EMPTY=$O/empty
mkdir -p "$EMPTY"
[ ! -e "$SET" ] || { echo "TEST SET: FAILED $SET exists already (give a new OUTDIR)"; exit 1; }
fail() { echo "TEST SET: FAILED $*"; exit 1; }

"$GEN" "$SET" > "$O/gen.log" 2>&1 || fail "the generator: $(tail -1 "$O/gen.log")"
[ -f "$SET/OVERBRIGHT_TESTSET.txt" ] || fail "no marker in the set"
find "$SET" -type f | sed "s|^$SET/||" | sort > "$O/files.txt"
BYTES=$(find "$SET" -type f -printf '%s\n' | awk '{s+=$1} END {print s+0}')
[ "$BYTES" -lt 4000000 ] || fail "the set is $BYTES bytes: too big for generated data"
echo "set: $(wc -l < "$O/files.txt") files, $BYTES bytes"

# One game run on the set: the original (when there is one) masked by an empty folder, the player's folders masked.
# usage: run NAME ENV... -- ARGS...
run_game() {
  local name=$1; shift
  local envs=(); while [ "${1:-}" != -- ]; do envs+=("$1"); shift; done; shift
  mkdir -p "$O/mask-$name"
  env "${envs[@]}" NFSU2_ROOT="$SET" NFSU2_CACHE_DIR="$O/cache" NFSU2_AUDIO_HOST=none \
    timeout 600 "$HERE/home_mask.sh" run "$O/mask-$name" bash -c '
      orig=$1; empty=$2; shift 2
      if [ -n "$orig" ] && [ -d "$orig" ]; then
        mount --bind "$empty" "$orig" || { echo "could not mask $orig" >&2; exit 97; }
        [ -z "$(ls -A "$orig")" ] || { echo "$orig is not empty after the mask" >&2; exit 97; }
      fi
      exec "$@"' sh "$ORIG" "$EMPTY" "$GAME" "$@" > "$O/$name.log" 2>&1
  local rc=$?
  "$HERE/home_mask.sh" verify "$O/mask-$name" > "$O/$name.mask.txt" 2>&1 || fail "$name wrote to the player's folders ($O/$name.mask.txt)"
  return $rc
}
mkdir -p "$O/cache"

LINES=()
for hz in 30 60 120 200; do
  run_game "lap$hz" NFSU2_TESTSET_HZ=$hz -- --shot testset_lap "$O/lap$hz.png" || fail "the lap at $hz fps: $(tail -2 "$O/lap$hz.log" | tr '\n' ' ')"
  l=$(grep '^testset lap: ' "$O/lap$hz.log") || fail "no result line at $hz fps"
  LINES+=("${l% (at *}")
  echo "$l"
done
for l in "${LINES[@]}"; do [ "$l" = "${LINES[0]}" ] || fail "the result differs between rates: ${LINES[0]} / $l"; done
case ${LINES[0]} in
  "testset lap: laps 2 rivals 1/"*) ;;
  *) fail "not two laps with one rival: ${LINES[0]}" ;;
esac

for c in -2 10 45; do
  run_game "shot$c" NFSU2_TESTSET_CLOCK=$c -- --shot testset "$O/shot$c.png" || fail "the picture at $c s: $(tail -2 "$O/shot$c.log" | tr '\n' ' ')"
  [ "$(stat -c %s "$O/shot$c.png")" -gt 40000 ] || fail "the picture at $c s looks empty"
done
echo "TEST SET: ok (two laps at 30/60/120/200 fps with one result: ${LINES[0]#testset lap: }; pictures $O/shot*.png; the original folder ${ORIG:-none} masked)"
