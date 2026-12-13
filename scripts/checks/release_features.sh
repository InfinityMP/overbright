#!/bin/bash
# The game and the launcher still compile with the release feature sets (docs/developing/checks.md).
#
#   release_features.sh
#
# The release builds use features (`vr`, `dev-harness`; scripts/release/features.sh, shared with
# scripts/release/container/inside.sh) that the checks' own build does not all enable, so a change that breaks
# only the VR code would pass every gate and fail the release. This step type-checks each release combination
# (`cargo check --locked`: no codegen, no linking). Part of `checks.sh fast` and `full`.
# Environment: REPO (default this script's repo), CARGO_TARGET_DIR (default REPO/target), CARGO_BUILD_JOBS,
# CHECKS_PROFILE (default dev).
# Exit status: cargo's (0 = every combination compiles). Last line: "release_features: N builds checked, ok|FAILED".
set -u -o pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=${REPO:-$(cd "$HERE/../.." && pwd)}
. "$HERE/../lib/common.sh"
. "$HERE/../release/features.sh"
ck_local_env
ck_need_tools cargo
cd "$REPO" || exit 2
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-6} CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$REPO/target}
P=${CHECKS_PROFILE:-dev}
N=0 RC=0
chk() {
  N=$((N + 1)); echo "== cargo check $*"
  cargo check --locked --profile "$P" "$@" || RC=1
}
chk --bins --features "$SHIP_FEATURES"
chk --bin game --features "$DEV_GAME_FEATURES"
chk -p ob-launcher --bin overbright --features "$DEV_LAUNCHER_FEATURES"
echo "release_features: $N builds checked, $([ $RC = 0 ] && echo ok || echo FAILED)"
exit $RC
