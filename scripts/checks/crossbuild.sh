#!/bin/bash
# crossbuild.sh OUTDIR [repo]: the cross-build determinism gate (docs/developing/checks.md "Cross-build determinism
# gate", issue #704). The world crate's runner (the ob-world test crossbuild_tests::crossbuild_run, one world per
# process) built three ways:
#   glibc    Linux, linked against the system's glibc (built here, with line tables for the symbol check)
#   musl     Linux, static against musl (another C library and math library; built in the gate's image)
#   windows  x86_64-pc-windows-gnu (mingw-w64, built in the gate's image), run under Wine. Wine is not Windows: its
#            C runtime and its math are Wine's own, so agreement on real Windows stays open (#691).
# Every build runs every world flow of the rate gate at 30, 60, 120, 200 fps and a jittered schedule (the snapshot
# gate's flows: firstrace firstdrag postrace racing explore drift; menus garage scenes replay outrun have no world of
# their own and are n/a) and the recorded runs in scripts/checks/crossbuild/runs/; every tick's world hash and root
# hash (`ob_world::state_hash`, the run file's), the snapshot checksum (every field of the world's snapshot) and the
# end state must be equal in all three. The symbol check: no
# simulation code (detmath.py's scope) refers to a C library math function in the glibc runner.
# Last line: "CROSSBUILD: PASS (...)", "CROSSBUILD: FAIL (...)" or "CROSSBUILD: SKIP (...)" (exit 77: no podman,
# wine, objdump or addr2line, or a build image missing that cannot be built offline).
# Environment: NFSU2_ROOT (required), OB_CROSSBUILD_JOBS (runs side by side, default 4), JOBS (cargo jobs and the
# container's CPUs, default 8), PODMAN (default podman), IMAGE (the release build image, default
# overbright-build:<hash of scripts/release/container/Containerfile>), CROSSBUILD_IMAGE (default
# overbright-crossbuild:<hash of crossbuild/Containerfile and IMAGE>; built from IMAGE when missing, which downloads
# the pinned musl standard library once), OB_CROSSBUILD_TARGET (the builds' target folders, default OUTDIR; kept
# between runs there).
# Exit status: 0 only when the three builds agree on every run and the symbol check passes.
set -u -o pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
O=${1:-}; REPO=${2:-$(cd "$HERE/../.." && pwd)}
[ -n "$O" ] || { sed -n '2,24p' "$0"; exit 2; }
. "$HERE/../lib/common.sh"
ck_local_env
ck_need_root
mkdir -p "$O"; O=$(cd "$O" && pwd); REPO=$(cd "$REPO" && pwd)
T0=$(date +%s)
PODMAN=${PODMAN:-podman}; JOBS=${JOBS:-8}
TGT=${OB_CROSSBUILD_TARGET:-$O}; mkdir -p "$TGT"; TGT=$(cd "$TGT" && pwd)
# Outside a gate a missing tool or image skips the step (exit 77); inside one (OB_IN_GATE=1, set by gate.sh) it fails.
skip() {
  if [ "${OB_IN_GATE:-}" = 1 ]; then echo "CROSSBUILD: FAIL (in a gate a skip fails: $1)"; exit 1; fi
  echo "CROSSBUILD: SKIP ($1)"; exit 77
}
die() { echo "CROSSBUILD: FAIL ($1; $(( $(date +%s) - T0 )) s)"; exit 1; }
for t in "$PODMAN" wine wineboot wineserver objdump addr2line cargo rustc python3; do
  command -v "$t" > /dev/null || skip "needs $t"
done
# Rootless podman needs the real account: in a user namespace that maps it to root (home_mask.sh's `unshare -r`) it takes
# itself for root and looks for /var/lib/containers. The step runs unmasked; the runs themselves go through the home
# mask below.
if [ "$(id -u)" = 0 ] && ! grep -qE '^ +0 +0 +4294967295$' /proc/self/uid_map; then
  skip "run in a user namespace that maps the account to root (a home mask?): rootless podman cannot reach its image store; run crossbuild.sh unmasked, it masks its runs itself"
fi
"$PODMAN" image ls > /dev/null 2> "$O/podman-check.log" || skip "podman cannot open the image store: $(head -1 "$O/podman-check.log")"

# ---- the gate's own test: planted calls fail the symbol check, a planted hash difference the comparison ----------
python3 -I "$HERE/crossbuild.py" selfcheck "$O/selfcheck" > "$O/selfcheck.log" 2>&1 \
  || { grep -E '^FAIL' "$O/selfcheck.log"; die "the gate's self-check failed: $O/selfcheck.log"; }
tail -1 "$O/selfcheck.log"

# ---- the images ----------------------------------------------------------------------------------------------
IMAGE=${IMAGE:-overbright-build:$(sha256sum "$REPO/scripts/release/container/Containerfile" | cut -c1-12)}
XIMAGE=${CROSSBUILD_IMAGE:-overbright-crossbuild:$( (sha256sum < "$HERE/crossbuild/Containerfile"; echo "$IMAGE") | sha256sum | cut -c1-12)}
if ! "$PODMAN" image exists "$XIMAGE"; then
  if ! "$PODMAN" image exists "$IMAGE"; then
    echo "crossbuild: building the release image $IMAGE"
    timeout 3600 "$PODMAN" build -t "$IMAGE" -f "$REPO/scripts/release/container/Containerfile" "$REPO/scripts/release/container" > "$O/image.log" 2>&1 \
      || "$PODMAN" image exists "$IMAGE" || skip "the release image $IMAGE is missing and could not be built (network?); $O/image.log"
  fi
  echo "crossbuild: building the gate's image $XIMAGE"
  # (On a machine with much unwritten data, podman build can hang unmounting its context after the image is tagged:
  # the limit ends it, and the image counts when it exists.)
  timeout 900 "$PODMAN" build --build-arg BASE="$IMAGE" -t "$XIMAGE" -f "$HERE/crossbuild/Containerfile" "$HERE/crossbuild" >> "$O/image.log" 2>&1 \
    || "$PODMAN" image exists "$XIMAGE" || skip "the image $XIMAGE is missing and could not be built (network?); $O/image.log"
fi

# ---- the builds ----------------------------------------------------------------------------------------------
# The runner is the ob-world unit test binary (it holds the world set-ups of the snapshot gate's flows). NFSU2_ROOT
# set at build time turns the data tests on (cfg(ob_game)); the runs get the game's folder at run time.
exe_of() { sed -n 's/^ *Executable unittests src\/lib.rs (\(.*\))$/\1/p' "$1" | grep -- "$2" | tail -1; }
TB=$(date +%s)
( cd "$REPO" && CARGO_TARGET_DIR="$TGT/target-glibc" CARGO_PROFILE_GATE_DEBUG=line-tables-only \
    cargo test --profile gate -p ob-world --lib --no-run --locked -j "$JOBS" ) > "$O/build-glibc.log" 2>&1 \
  || { tail -20 "$O/build-glibc.log"; die "the glibc build failed: $O/build-glibc.log"; }
GLIBC=$(exe_of "$O/build-glibc.log" /gate/deps/)
CH=${CARGO_HOME:-$HOME/.cargo}
mkdir -p "$TGT/target-cross" "$O/cargo-home"
"$PODMAN" run --rm --network=none --cpus="$JOBS" -v "$REPO:/src:ro" -v "$O/cargo-home:/cargo-home" \
    -v "$CH/registry:/cargo-home/registry:ro" -v "$TGT/target-cross:/target" -e CARGO_TARGET_DIR=/target \
    -e NFSU2_ROOT=set -e CARGO_BUILD_JOBS="$JOBS" "$XIMAGE" bash -c 'cd /src && cargo test --profile gate -p ob-world --lib --no-run --offline --locked --target x86_64-unknown-linux-musl --target x86_64-pc-windows-gnu' \
    > "$O/build-cross.log" 2>&1 || { tail -20 "$O/build-cross.log"; die "the musl / Windows build failed: $O/build-cross.log"; }
MUSL=$(exe_of "$O/build-cross.log" x86_64-unknown-linux-musl); MUSL=${MUSL:+$TGT/target-cross${MUSL#/target}}
WIN=$(exe_of "$O/build-cross.log" x86_64-pc-windows-gnu); WIN=${WIN:+$TGT/target-cross${WIN#/target}}
[ -x "$GLIBC" ] && [ -x "$MUSL" ] && [ -f "$WIN" ] || die "a runner is missing (glibc '$GLIBC', musl '$MUSL', windows '$WIN')"
file "$MUSL" | grep -q 'static' || die "the musl runner is not linked statically: $(file -b "$MUSL" | cut -c1-80)"
echo "crossbuild: builds $(( $(date +%s) - TB )) s: glibc $GLIBC, musl $MUSL, windows $WIN"

# ---- the symbol check ----------------------------------------------------------------------------------------
python3 -I "$HERE/crossbuild.py" symbols "$GLIBC" "$REPO" > "$O/symbols.txt" 2>&1; SRC=$?
cat "$O/symbols.txt"
SYM=$(grep -E '^SYMBOLS: ' "$O/symbols.txt" | tail -1)

# ---- the runs ------------------------------------------------------------------------------------------------
# One Wine prefix of the gate's own (beside the target folders), made before the runs start side by side; its wineserver is stopped at the end.
export WINEPREFIX=$TGT/wineprefix WINEDEBUG=-all WINEDLLOVERRIDES="winex11.drv=;mscoree,mshtml=" DISPLAY=
trap 'wineserver -k > /dev/null 2>&1' EXIT
if [ ! -f "$WINEPREFIX/system.reg" ]; then
  timeout 900 wineboot -i > "$O/wineboot.log" 2>&1; wineserver -w
fi
TR=$(date +%s)
# The runs under the home mask (the player's own folders hidden; nothing may be written there).
"$HERE/home_mask.sh" run "$O/home-mask" python3 -I "$HERE/crossbuild.py" run "$O" "$REPO" glibc="$GLIBC" musl="$MUSL" windows="$WIN@wine" > "$O/runs.txt" 2>&1; RRC=$?
"$HERE/home_mask.sh" verify "$O/home-mask" > "$O/home-mask.txt" 2>&1 || { cat "$O/home-mask.txt"; echo "FAIL: crossbuild: the runs wrote to the player's folders"; RRC=1; }
grep -E '^(FAIL|crossbuild runs)' "$O/runs.txt"
OB_CROSSBUILD_REPO=$REPO python3 -I "$HERE/crossbuild.py" compare "$O" glibc musl windows > "$O/compare.txt" 2>&1; CRC=$?
grep -E '^FAIL' "$O/compare.txt" | head -20
LAST=$(tail -1 "$O/compare.txt")
NRUN=$(python3 -I "$HERE/crossbuild.py" runs "$REPO" | wc -l)
NREC=$(python3 -I "$HERE/crossbuild.py" runs "$REPO" | grep -c '^run:')
TICKS=$(sed -n 's/.* runs equal, \([0-9]*\) ticks$/\1/p' <<< "$LAST")
S=$(( $(date +%s) - T0 ))
W="glibc, musl, Windows under Wine (Wine is not Windows; real Windows open: #691)"
if [ $RRC = 0 ] && [ $CRC = 0 ] && [ $SRC = 0 ]; then
  echo "CROSSBUILD: PASS ($NRUN runs ($((NRUN - NREC)) flow runs, $NREC recorded) x 3 builds: $W; ${TICKS:-?} ticks of each build equal, and every end; symbols ok; n/a: menus garage scenes replay outrun; runs $(( $(date +%s) - TR )) s, $S s)"
  exit 0
fi
WHY=()
[ $SRC = 0 ] || WHY+=("symbols: ${SYM#SYMBOLS: }")
[ $RRC = 0 ] || WHY+=("$(grep -c '^FAIL' "$O/runs.txt") runs failed")
[ $CRC = 0 ] || WHY+=("${LAST#crossbuild compare: }: $(grep '^FAIL' "$O/compare.txt" | sed 's/^FAIL: crossbuild \([^:]*\):.*/\1/' | head -8 | tr '\n' ' ')")
echo "CROSSBUILD: FAIL ($(IFS=';'; echo "${WHY[*]}"); $W; $S s; $O)"
exit 1
