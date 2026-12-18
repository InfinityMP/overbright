#!/bin/bash
# public_check.sh [--linux-only] [OUTDIR]: the public determinism check (issue #705, docs/developing/checks.md "The public
# determinism check"). It needs no game files: the `detmath` bit-pattern vectors (crates/ob-core/tests/detmath.rs), a
# synthetic car on a generated flat world with handling values written for the test (crates/ob-world/src/public_check.rs,
# tests/public_check.rs), one state hash per tick, and the generated test city (issue #92: crate ob-testcity, its `gen`
# example writes the folder; tests/public_check_city.rs has the AI drive one lap of it to the finish, a state hash and a
# root hash per tick). The three tests pin their digests, so they pass or fail on their own on any system; this script
# also writes every hash to a file so that two systems can be compared line by line.
#
#   1. Linux: the test programs and the generator are built (NFSU2_ROOT unset), then run with no game files in reach: an
#      empty HOME, a bare environment, and when bubblewrap is here the real HOME hidden behind an empty folder and no
#      network. Writes OUTDIR/linux-detmath.txt (the digests), OUTDIR/linux-ticks.txt (a hash per tick and the digest),
#      OUTDIR/city (the generated city) and OUTDIR/linux-city.txt (the lap on the city: hashes per tick and the digest).
#      PUBLIC_CHECK_CITY_EXPECT=<hex> compares the city's digest with that instead of the pinned one (a failing case).
#   2. Windows under Wine (unless --linux-only; needs podman, wine and the release build image, else skipped): the same
#      tests and the generator built for x86_64-pc-windows-gnu in the release image and run with wine in a private prefix,
#      writing windows-detmath.txt, windows-ticks.txt, windows-city.txt (and its own generated city); the files must be
#      equal, and so must the two generated cities, byte for byte. The crates come from OUTDIR/cargo-home (the
#      first run needs the network for `cargo fetch`: FETCH_NETWORK=default; or copy a release build's cargo-home there).
# Prints "PUBLIC_CHECK: ok (linux; windows under wine: equal)" or one FAIL line; exit 1 on a failure, 0 when ok (a skipped
# Windows part is said in the line). The hosted Windows runner is the real Windows proof (.github/workflows/public-check.yml).
set -u -o pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
LINUX_ONLY=0
[ "${1:-}" = --linux-only ] && { LINUX_ONLY=1; shift; }
OUT=${1:-$(mktemp -d)}
OUT=$(mkdir -p "$OUT" && cd "$OUT" && pwd)
cd "$REPO" || exit 2
fail() { echo "PUBLIC_CHECK: FAIL ($1)"; exit 1; }

# ---- Linux ----
unset NFSU2_ROOT OB_PRIVATE OB_REQUIRE
build_json=$OUT/build.json
{ cargo test --release --locked -p ob-core --test detmath --no-run --message-format=json
  cargo test --release --locked -p ob-world --test public_check --test public_check_city --no-run --message-format=json
  cargo build --release --locked -p ob-testcity --example gen --message-format=json; } > "$build_json" 2> "$OUT/build.log" \
    || { tail -20 "$OUT/build.log"; fail "build"; }
exe() { python3 -c '
import json, sys
for line in open(sys.argv[1]):
    try: m = json.loads(line)
    except ValueError: continue
    if m.get("reason") == "compiler-artifact" and m.get("executable") and m["target"]["name"] == sys.argv[2] and sys.argv[3] in m["target"]["kind"]:
        print(m["executable"])' "$build_json" "$1" "${2:-test}" | tail -1; }
DETMATH=$(exe detmath); TICKS=$(exe public_check); CITY=$(exe public_check_city); GEN=$(exe gen example)
[ -x "$DETMATH" ] && [ -x "$TICKS" ] && [ -x "$CITY" ] && [ -x "$GEN" ] || fail "no test program"
mkdir -p "$OUT/home"
isolate=()
if command -v bwrap >/dev/null; then
    # The home is hidden; only the test programs' folder and the output folder show through it.
    isolate=(bwrap --ro-bind / / --tmpfs "$HOME" --ro-bind "$(dirname "$DETMATH")" "$(dirname "$DETMATH")" --ro-bind "$(dirname "$TICKS")" "$(dirname "$TICKS")" --ro-bind "$(dirname "$GEN")" "$(dirname "$GEN")" --bind "$OUT" "$OUT" --dev /dev --proc /proc --unshare-all --die-with-parent)
    ISO="bubblewrap: the real home hidden, no network"
else
    ISO="environment only (no bubblewrap)"
fi
run_linux() { # run_linux <program> [VAR=value...]: the test program gets the usual arguments
    local p=$1; shift
    "${isolate[@]}" env -i PATH=/usr/bin:/bin HOME="$OUT/home" DETMATH_PRINT=1 PUBLIC_CHECK_OUT="$OUT/linux-ticks.txt" PUBLIC_CHECK_PRINT=1 "$@" \
        "$p" --test-threads 1 --nocapture
}
run_linux "$DETMATH" > "$OUT/linux-detmath.log" 2>&1 || { tail -20 "$OUT/linux-detmath.log"; fail "detmath vectors on Linux"; }
run_linux "$TICKS" > "$OUT/linux-ticks.log" 2>&1 || { tail -20 "$OUT/linux-ticks.log"; fail "car scenario on Linux"; }
# The generated city (by the generator a contributor runs), then the lap on it: nothing of the game is read.
[ ! -e "$OUT/city" ] || fail "$OUT/city exists already (give a new OUTDIR)"
"${isolate[@]}" env -i PATH=/usr/bin:/bin HOME="$OUT/home" "$GEN" "$OUT/city" > "$OUT/linux-gen.log" 2>&1 || { tail -5 "$OUT/linux-gen.log"; fail "the city generator on Linux"; }
[ -f "$OUT/city/OVERBRIGHT_TESTSET.txt" ] || fail "no marker in the generated city"
CITY_EXPECT=(); [ -z "${PUBLIC_CHECK_CITY_EXPECT:-}" ] || CITY_EXPECT=(PUBLIC_CHECK_CITY_EXPECT="$PUBLIC_CHECK_CITY_EXPECT")
run_linux "$CITY" PUBLIC_CHECK_CITY_DIR="$OUT/city" PUBLIC_CHECK_CITY_OUT="$OUT/linux-city.txt" "${CITY_EXPECT[@]}" > "$OUT/linux-city.log" 2>&1 || { tail -20 "$OUT/linux-city.log"; fail "the lap on the generated city on Linux"; }
[ "$(wc -l < "$OUT/linux-city.txt")" -gt 1000 ] && tail -1 "$OUT/linux-city.txt" | grep -qP '^digest\t[0-9a-f]{16}$' || fail "the city's tick file is not a hash per tick and a digest"
grep -E '^ +\("' "$OUT/linux-detmath.log" > "$OUT/linux-detmath.txt"
[ "$(wc -l < "$OUT/linux-detmath.txt")" -gt 10 ] || fail "no detmath digests printed"
[ "$(wc -l < "$OUT/linux-ticks.txt")" -eq 1201 ] || fail "the tick file is not 1200 hashes and a digest"
echo "linux: $ISO; detmath $(wc -l < "$OUT/linux-detmath.txt") digests, $(tail -1 "$OUT/linux-ticks.txt"), city lap $(($(wc -l < "$OUT/linux-city.txt") - 1)) ticks $(tail -1 "$OUT/linux-city.txt")"
if [ $LINUX_ONLY = 1 ]; then echo "PUBLIC_CHECK: ok (linux only)"; exit 0; fi

# ---- Windows under Wine ----
PODMAN=${PODMAN:-podman}
if ! { command -v "$PODMAN" >/dev/null && command -v wine >/dev/null; }; then
    echo "PUBLIC_CHECK: ok (linux; windows skipped: needs podman and wine)"; exit 0
fi
IMAGE=${IMAGE:-overbright-build:$(sha256sum "$REPO/scripts/release/container/Containerfile" | cut -c1-12)}
if ! "$PODMAN" image exists "$IMAGE"; then
    echo "PUBLIC_CHECK: ok (linux; windows skipped: image $IMAGE missing, scripts/release/container/build.sh builds it)"; exit 0
fi
mkdir -p "$OUT/cargo-home" "$OUT/target-windows"
inside() { # inside <network> <command>
    "$PODMAN" run --rm --network="$1" -v "$REPO:/src:ro" -v "$OUT/cargo-home:/cargo-home" -v "$OUT/target-windows:/target" \
        -e CARGO_HOME=/cargo-home -e CARGO_TARGET_DIR=/target -e CARGO_BUILD_JOBS="${JOBS:-8}" \
        -e CFLAGS_x86_64_pc_windows_gnu="-D_WIN32_WINNT=0x0A00 -DERROR_COMMITMENT_MINIMUM=635" "$IMAGE" bash -c "cd /src && $2"
}
inside "${FETCH_NETWORK:-none}" 'cargo fetch --locked' > "$OUT/fetch.log" 2>&1 || { tail -5 "$OUT/fetch.log"; fail "fetch (FETCH_NETWORK=default fills $OUT/cargo-home)"; }
inside none 'T="--release --locked --offline --target x86_64-pc-windows-gnu"; cargo test $T -p ob-core --test detmath --no-run && cargo test $T -p ob-world --test public_check --test public_check_city --no-run && cargo build $T -p ob-testcity --example gen' \
    > "$OUT/build-windows.log" 2>&1 || { tail -20 "$OUT/build-windows.log"; fail "Windows build"; }
D=$OUT/target-windows/x86_64-pc-windows-gnu/release/deps
WDET=$(ls -t "$D"/detmath-*.exe | head -1); WTICKS=$(ls -t "$D"/public_check-*.exe | head -1); WCITY=$(ls -t "$D"/public_check_city-*.exe | head -1)
WGEN=$OUT/target-windows/x86_64-pc-windows-gnu/release/examples/gen.exe
export WINEPREFIX=$OUT/prefix WINEDEBUG=-all WINEDLLOVERRIDES="winex11.drv=;mscoree,mshtml=" DISPLAY=
wpath() { echo "Z:${1//\//\\}"; }
DETMATH_PRINT=1 timeout 900 wine "$WDET" --test-threads 1 --nocapture > "$OUT/windows-detmath.log" 2>&1 || { tail -20 "$OUT/windows-detmath.log"; fail "detmath vectors under Wine"; }
PUBLIC_CHECK_OUT=$(wpath "$OUT/windows-ticks.txt") timeout 900 wine "$WTICKS" --test-threads 1 --nocapture > "$OUT/windows-ticks.log" 2>&1 || { tail -20 "$OUT/windows-ticks.log"; fail "car scenario under Wine"; }
rm -rf "$OUT/city-windows"
timeout 300 wine "$WGEN" "$(wpath "$OUT/city-windows")" > "$OUT/windows-gen.log" 2>&1 || { tail -5 "$OUT/windows-gen.log"; fail "the city generator under Wine"; }
diff -r "$OUT/city" "$OUT/city-windows" > /dev/null || fail "the generated cities differ (diff -r $OUT/city $OUT/city-windows)"
PUBLIC_CHECK_CITY_DIR=$(wpath "$OUT/city-windows") PUBLIC_CHECK_CITY_OUT=$(wpath "$OUT/windows-city.txt") timeout 900 wine "$WCITY" --test-threads 1 --nocapture > "$OUT/windows-city.log" 2>&1 || { tail -20 "$OUT/windows-city.log"; fail "the lap on the generated city under Wine"; }
tr -d '\r' < "$OUT/windows-city.txt" > "$OUT/windows-city.lf" && mv "$OUT/windows-city.lf" "$OUT/windows-city.txt"
tr -d '\r' < "$OUT/windows-detmath.log" | grep -E '^ +\("' > "$OUT/windows-detmath.txt"
tr -d '\r' < "$OUT/windows-ticks.txt" > "$OUT/windows-ticks.lf" && mv "$OUT/windows-ticks.lf" "$OUT/windows-ticks.txt"
cmp -s "$OUT/linux-detmath.txt" "$OUT/windows-detmath.txt" || fail "the detmath digests differ (diff $OUT/linux-detmath.txt $OUT/windows-detmath.txt)"
cmp -s "$OUT/linux-ticks.txt" "$OUT/windows-ticks.txt" || fail "the tick hashes differ (diff $OUT/linux-ticks.txt $OUT/windows-ticks.txt)"
cmp -s "$OUT/linux-city.txt" "$OUT/windows-city.txt" || fail "the city's tick hashes differ (diff $OUT/linux-city.txt $OUT/windows-city.txt)"
echo "windows (Wine): detmath digests equal, generated cities equal, $(($(wc -l < "$OUT/windows-city.txt") - 1)) city tick hashes equal, $(($(wc -l < "$OUT/windows-ticks.txt") - 1)) tick hashes equal, $(tail -1 "$OUT/windows-ticks.txt")"
echo "PUBLIC_CHECK: ok (linux; windows under wine: equal)"
