#!/bin/bash
# snapshot.sh OUTDIR [repo]: the snapshot gate (docs/developing/state-file.md "The snapshot gate", issue #697). For every
# flow of the rate gate that runs a world (firstrace, firstdrag, postrace, racing, explore, and the drift race) at 30,
# 60, 120, 200 fps and a jittered schedule: one process runs the world by drawn frames, writes the state file
# (ob.state) and runs on; a second, fresh process builds a world of the same setup, restores the file and runs on with
# the same frames. Every tick's hash after the write and the whole state at the end must be equal, bit for bit. The
# rate gate's flows without a world state (menus, garage, scenes, replay, outrun) are named as n/a.
# The gate is the ob-world test restore_tests::a_state_file_restores_in_a_new_process_bit_for_bit (ignored by
# cargo test), run with --ignored; it starts its own test binary for each run. Files (state files, per-tick tables,
# each run's log) in OUTDIR. Last line: "SNAPSHOT: PASS (...)" or "SNAPSHOT: FAIL (...)".
# Environment: NFSU2_ROOT (required), CHECKS_PROFILE (default gate), CARGO_TARGET_DIR, OB_SNAPSHOT_GATE_JOBS (runs
# side by side, default 4), OB_SNAPSHOT_GATE_FLOWS (a subset, space-separated).
# Exit status: 0 only when every run is equal.
set -u -o pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
O=${1:-}; REPO=${2:-$(cd "$HERE/../.." && pwd)}
[ -n "$O" ] || { sed -n '2,13p' "$0"; exit 2; }
. "$HERE/../lib/common.sh"
ck_local_env
ck_need_root
mkdir -p "$O"; O=$(cd "$O" && pwd)
cd "$REPO" || exit 2
LOG=$O/snapshot-test.log
OB_SNAPSHOT_GATE_DIR="$O" cargo test --profile "$CK_PROFILE" -p ob-world --lib \
  restore_tests::a_state_file_restores_in_a_new_process_bit_for_bit -- --exact --ignored --nocapture > "$LOG" 2>&1
RC=$?
grep -E '^(snapshot |FAIL: snapshot )' "$LOG"
V=$(grep -E '^SNAPSHOT: ' "$LOG" | tail -1)
if [ -z "$V" ]; then
  echo "SNAPSHOT: FAIL (the gate did not run, rc $RC: $(grep -m1 -E '^error|panicked' "$LOG" | cut -c1-160); $LOG)"; exit 1
fi
echo "$V"
[ $RC = 0 ] && case $V in "SNAPSHOT: PASS"*) exit 0 ;; esac
exit 1
