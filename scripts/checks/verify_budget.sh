#!/bin/bash
# verify_budget.sh [OUTDIR]: the re-simulation timing of issue #727 ("a three-minute run verifies in 20 seconds or less on the
# reference CPU", docs/developing/verify.md "Limits"). Two numbers, printed separately, each a release build, each the median
# of VERIFY_BUDGET_REPS (default 3) verifications of a three-minute run (10,800 ticks):
#   synthetic  the check's car on the flat world, with ob-verify in process (crates/ob-verify/src/tests.rs,
#              a_three_minute_run_verifies_within_the_budget); needs no game files;
#   real       a time trial of the game's own track on the operator's copy of the game (VERIFY_BUDGET_GAME, else NFSU2_ROOT),
#              through the real ob-verify-worker program with its lockdown and data load (crates/ob-verify-worker/tests/
#              worker.rs, a_three_minute_real_trial_verifies_within_the_budget). Without a copy: "VERIFY_BUDGET_REAL: SKIPPED
#              (...)", plainly, and the synthetic number alone is what was measured.
# Output goes to OUTDIR/verify_budget_synthetic.txt and verify_budget_real.txt; the last line is "VERIFY_BUDGET: PASS|FAIL|REFUSED".
# Exit 0 when every number that was measured is within the budget (VERIFY_BUDGET_SECONDS, default 20), 1 when one is over, 3
# when it refused to measure.
# A timing: it measures only on a quiet machine. After its own builds it waits (up to VERIFY_BUDGET_WAIT seconds, default 900)
# for the CPU to be idle (under 10 % busy over 5 s) and for no cargo, rustc, game, launcher, Studio, podman or wine process to
# run; past the limit it refuses. VERIFY_BUDGET_FORCE=1 measures anyway (the numbers then say nothing about the budget).
# CARGO_TARGET_DIR is required (one release build per number).
set -u -o pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
O=${1:-$(mktemp -d)}; mkdir -p "$O"; O=$(cd "$O" && pwd)
[ -n "${CARGO_TARGET_DIR:-}" ] || { echo "VERIFY_BUDGET: FAIL (CARGO_TARGET_DIR is not set)"; exit 2; }
GAME=${VERIFY_BUDGET_GAME:-${NFSU2_ROOT:-}}
[ -n "$GAME" ] && [ -d "$GAME" ] || GAME=""
export CARGO_INCREMENTAL=0
cd "$REPO" || exit 2

# CPU busy share (percent) over 5 s, from /proc/stat.
cpu_busy() {
  local a b; a=($(head -1 /proc/stat)); sleep 5; b=($(head -1 /proc/stat))
  local ia=$((a[4] + a[5])) ib=$((b[4] + b[5])) ta=0 tb=0 i
  for i in 1 2 3 4 5 6 7 8; do ta=$((ta + a[i])); tb=$((tb + b[i])); done
  echo $(( 100 * ( (tb - ta) - (ib - ia) ) / ( (tb - ta) > 0 ? (tb - ta) : 1 ) ))
}
procs_busy() { ps -eo comm= | grep -E '^(cargo|rustc|rustdoc|game|overbright|overbright-studi|podman|conmon|wine|wineserver|ob-server|cc1|cc1plus|ld|lld|rust-lld|gated.sh)$' | sort | uniq -c | tr '\n' ' '; }
wait_quiet() { # prints why when it never got quiet
  local t0=$SECONDS why="" busy
  while :; do
    why=$(procs_busy)
    if [ -z "$why" ]; then busy=$(cpu_busy); [ "$busy" -lt 10 ] && return 0; why="the CPU is ${busy} % busy"; fi
    [ $((SECONDS - t0)) -ge "${VERIFY_BUDGET_WAIT:-900}" ] && { echo "$why"; return 1; }
    sleep 10
  done
}

echo "building (release; ob-verify and the worker)"
{ cargo test --release --locked -p ob-verify --lib --no-run
  [ -z "$GAME" ] || cargo test --release --locked -p ob-verify-worker --test worker --no-run; } > "$O/build.log" 2>&1 \
  || { tail -15 "$O/build.log"; echo "VERIFY_BUDGET: FAIL (build)"; exit 2; }
if [ "${VERIFY_BUDGET_FORCE:-}" != 1 ]; then
  why=$(wait_quiet) || { echo "VERIFY_BUDGET: REFUSED (the machine did not get quiet within ${VERIFY_BUDGET_WAIT:-900} s: $why). Run it alone, or VERIFY_BUDGET_FORCE=1."; exit 3; }
fi
rc=0
cargo test --release --locked -p ob-verify --lib -- --ignored --nocapture --test-threads 1 a_three_minute_run_verifies_within_the_budget > "$O/verify_budget_synthetic.txt" 2>&1 || rc=1
echo "-- synthetic: the check's car on the flat world, in process"; grep '^VERIFY_BUDGET' "$O/verify_budget_synthetic.txt"
if [ -n "$GAME" ]; then
  VERIFY_BUDGET_REAL=1 VERIFY_BUDGET_GAME=$GAME cargo test --release --locked -p ob-verify-worker --test worker -- --nocapture a_three_minute_real_trial > "$O/verify_budget_real.txt" 2>&1 || rc=1
  echo "-- real: a time trial of the game's own track through the worker"; grep '^VERIFY_BUDGET_REAL' "$O/verify_budget_real.txt"
else
  echo "VERIFY_BUDGET_REAL: SKIPPED (no operator copy of the game: set VERIFY_BUDGET_GAME or NFSU2_ROOT); only the synthetic number was measured"
fi
[ $rc = 0 ] && echo "VERIFY_BUDGET: PASS (logs in $O)" || echo "VERIFY_BUDGET: FAIL (a number is over the budget or a run did not verify; logs in $O)"
exit $rc
