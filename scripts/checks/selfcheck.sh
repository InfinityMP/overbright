#!/bin/bash
# The gates' own self-test (docs/developing/checks.md "Self-test of the gates"): every gate is fed a deliberately
# broken input and must FAIL, and a known-good input and must PASS. The game is replaced by
# selfcheck_stub.py (PNGs, dump sets, bench JSON, WAVs, state hashes, the adapter line; faults from a
# `faults` file next to it), so the whole run takes about a minute and needs no GPU or game data. The
# real pixdiff is used (PIXDIFF, default $CARGO_TARGET_DIR/<checks profile>/examples/pixdiff, docs/developing/build-times.md).
#
#   selfcheck.sh OUTDIR [CASE_SUBSTRING]
#
# Prints one line per case ("ok   <case>: expected fail, got rc 1" / "BAD  ..."), the last line
# "SELFCHECK: PASS (N cases)" or "SELFCHECK: FAIL (k of N cases: ...)". Exit status 0 only on PASS.
set -u -o pipefail
# The cases set their own scope; a CHECKS_SCOPE from the caller (the nightly forces "all") must not leak into them.
unset CHECKS_SCOPE
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
O=${1:?usage: selfcheck.sh OUTDIR [CASE_SUBSTRING]}; ONLY=${2:-}
rm -rf "$O"; mkdir -p "$O"; O=$(cd "$O" && pwd)
. "$REPO/scripts/lib/common.sh"
PIXDIFF=${PIXDIFF:-${CARGO_TARGET_DIR:-$REPO/target}/$CK_PDIR/examples/pixdiff}
[ -x "$PIXDIFF" ] || { echo "selfcheck: no pixdiff at $PIXDIFF (cargo build --profile $CK_PROFILE --example pixdiff)"; exit 2; }
command -v python3 > /dev/null || { echo "selfcheck: no python3"; exit 2; }
PERF="$REPO/scripts/perf/perf.sh"

# The stubs' environment: nothing machine-local, nothing from the caller's game setup.
export NFSU2_LOCAL_ENV="$O/local.env"
mkdir -p "$O/root" "$O/tmp"
cat > "$NFSU2_LOCAL_ENV" << EOF
export NFSU2_ROOT="$O/root"
export PRESET_user="enh.stub 1"
export PERF_BASELINES="$O/baselines"
EOF
export TMPDIR="$O/tmp" NFSU2_HEADLESS_ONLY=1
unset CK_LOCAL_ENV IMAGE_EVIDENCE_DIR RATE_EVIDENCE_DIR SHOTS GATES FLOWS ENH_PRESETS RATE RATES RATE_FLOWS CONFIGS SET REPS FRAMES IGPU 2> /dev/null
# The caller's switches for its own run (a full check started with FRESH=1 WINE_SMOKE=1 RELEASE=1 PREV=...)
# must not reach the cases: each case names the switches it needs.
unset FRESH WINE_SMOKE WINE_SMOKE_SH WINE_UNBUILT RELEASE PREV NPREV LAVAPIPE SOAK FUZZ DEVPROBES SELFCHECK DET TESTS \
  SKIP_BUILD SKIP_TESTS FAST_SHOTS_FILE GATE_EXCLUDE GATE_ENH_PRESETS KNOWN NEWNONDET RES_SET CHECKS \
  STUDIO_SHOTS STUDIO_SET STUDIO_SIZES STUDIO_SCREENS STUDIO_SCALES STUDIO_MIN_STD 2> /dev/null

# stub DIR [FAULT…]: a fake game binary in DIR (game, faults, pixdiff next to it).
stub() {
  local d=$1; shift
  mkdir -p "$d"; cp "$HERE/selfcheck_stub.py" "$d/game"; chmod +x "$d/game"; ln -sf "$PIXDIFF" "$d/pixdiff"
  # Studio's stand-in: the same script under Studio's name (it answers as Studio's shots)
  cp "$d/game" "$d/overbright-studio"
  printf '%s\n' "$@" > "$d/faults"
}

exec 3>&1
N=0; BAD=()
# expect pass|fail CASE CMD…: run CMD (log in OUT/CASE.log), check its exit status.
expect() {
  local want=$1 name=$2; shift 2
  [ -z "$ONLY" ] || [[ $name == *"$ONLY"* ]] || return 0
  N=$((N + 1))
  # The case's name goes out before it runs: a step that hits its time limit ends on the line of the case it was in.
  echo "run  $name ..."
  local t0=$SECONDS
  "$@" > "$O/$name.log" 2>&1; local rc=$?
  local got=pass dt=$((SECONDS - t0)); [ $rc = 0 ] || got=fail
  echo "$dt $name" >> "$O/case-times.txt"
  if [ "$got" = "$want" ]; then echo "ok   $name: expected $want, got rc $rc ($dt s)"
  else BAD+=("$name"); echo "BAD  $name: expected $want, got rc $rc ($dt s, log $O/$name.log):"; tail -5 "$O/$name.log" | sed 's/^/       /'; fi
}

# ---- evidence.sh: a claim row without a tag fails ----------------------------------------------------------------
ev_tree() { # DIR: a copy of the docs and the allow list the check reads
  mkdir -p "$1/docs/original/coverage" "$1/docs/playing" "$1/scripts/checks"
  cp "$REPO"/docs/original/coverage/*.md "$1/docs/original/coverage/"
  cp "$REPO/docs/playing/native-deviations.md" "$1/docs/playing/"
  cp "$REPO/scripts/checks/evidence-allow.txt" "$1/scripts/checks/"
}
ev_tree "$O/ev-good"
expect pass evidence-good "$HERE/evidence.sh" "$O/ev-good"
ev_tree "$O/ev-cov"
printf '\n| Address | Name | What it does | Ours | Status | Evidence | Risk |\n|---|---|---|---|---|---|---|\n| 0x999999 | — | a planted claim | — | **PORTED** | looks right | low |\n' >> "$O/ev-cov/docs/original/coverage/racer-ai.md"
expect fail evidence-untagged-coverage-row "$HERE/evidence.sh" "$O/ev-cov"
ev_tree "$O/ev-dev"
sed -i '0,/| choice |$/s//| |/' "$O/ev-dev/docs/playing/native-deviations.md"
expect fail evidence-untagged-deviation-row "$HERE/evidence.sh" "$O/ev-dev"
ev_tree "$O/ev-prose"
printf '\nThe planted rule works exactly like the original does.\n' >> "$O/ev-prose/docs/playing/native-deviations.md"
expect fail evidence-untagged-prose-claim "$HERE/evidence.sh" "$O/ev-prose"

# ---- perf.sh parity ------------------------------------------------------------
# parity CASE BASE_FAULTS NEW_FAULTS [ENV…]: the parity gates on two stubs.
parity() {
  local c=$1 bf=$2 nf=$3; shift 3
  stub "$O/$c/a" $bf; stub "$O/$c/b" $nf
  env GATES="images window shots audio sim" IMG_SIZES=64x64 IMG_SCENES="explore race" SHOTS="explore race" \
    FLOWS="firstrace playthrough" PARITY_FRAMES=3 DUMP_EVERY=1 "$@" "$PERF" parity "$O/$c/out" "$O/$c/a/game" "$O/$c/b/game"
}
expect pass parity-good parity parity-good "" ""
expect fail parity-missing-set parity parity-missing-set "" "nodump:img-race-64x64"
expect fail parity-zero-sets parity parity-zero-sets "nodump:all" "nodump:all"
expect fail parity-extra-set parity parity-extra-set "" "extradump"
expect fail parity-image-differs parity parity-image-differs "" "imgdiff:img-explore-64x64"
expect fail parity-window-differs parity parity-window-differs "" "imgdiff:win-racing"
# A differing dump set keeps its evidence outside the gate folder (IMAGE_EVIDENCE_DIR): where the pixels differ
# (pixdiff's box and first pixels with both sides' values), the load average and both sides' frames.
img_evidence_case() {
  local e="$O/img-evidence"; rm -rf "$e"
  parity parity-image-evidence "" "imgdiff:img-race-64x64" IMAGE_EVIDENCE_DIR="$e" GATES=images && { echo "the gate passed"; return 1; }
  local f; f=$(ls -d "$e"/*-img-race-64x64/ 2> /dev/null | head -1); [ -n "$f" ] || { echo "no evidence folder"; return 1; }
  [ "$(ls -d "$e"/*/ | wc -l)" = 1 ] || { echo "evidence for a set that did not differ"; return 1; }
  grep -q '^set img-race-64x64: .*loadavg ' "$f/pixdiff.txt" || { echo "no set line"; return 1; }
  grep -q '^frame0001.png: 16 of 16 pixels differ .*, bbox x 0..3 y 0..3, at 0,0 40,50,60,255/40,50,61,255; ' "$f/pixdiff.txt" \
    || { echo "no place in the pixdiff line"; cat "$f/pixdiff.txt"; return 1; }
  for n in base-frame0000.png new-frame0000.png base-frame0002.png new-frame0002.png base-img-race-64x64.log new-img-race-64x64.log; do
    [ -s "$f$n" ] || { echo "missing $n"; return 1; }
  done
  grep -q "img-race-64x64: evidence in ${f%/}" "$O/parity-image-evidence/out/gates.txt" || { echo "gates.txt does not name the folder"; return 1; }
}
expect pass parity-image-evidence img_evidence_case
# A set that differs once by a flake's size is run again on both sides (fresh processes): reruns that agree make it
# FLAKY (reported, not counted, all four sides' frames kept); reruns that differ too keep it a failure
# (parity-image-differs). IMG_RERUN=0 turns the rerun off: the flake fails.
img_flaky_case() {
  local e="$O/img-flaky-evidence"; rm -rf "$e"
  parity parity-image-flaky "" "imgflake:img-race-64x64" IMAGE_EVIDENCE_DIR="$e" GATES=images || { echo "the gate failed"; return 1; }
  local g="$O/parity-image-flaky/out/gates.txt"
  grep -q '^images (Original, AE 0): 2 dump sets, 0 failed .*, 1 flaky ' "$g" || { echo "no flaky count"; cat "$g"; return 1; }
  grep -q '^  img-race-64x64: FLAKY (the reruns agree: base vs its rerun same, new vs its rerun differs): ' "$g" || { echo "no FLAKY line"; cat "$g"; return 1; }
  local f; f=$(ls -d "$e"/*-img-race-64x64/ 2> /dev/null | head -1); [ -n "$f" ] || { echo "no evidence folder"; return 1; }
  for n in base-frame0000.png new-frame0000.png base-rerun-frame0000.png new-rerun-frame0000.png new-rerun-img-race-64x64.log; do
    [ -s "$f$n" ] || { echo "missing $n"; return 1; }
  done
  grep -q '^rerun: new vs new-rerun' "$f/pixdiff.txt" || { echo "no rerun lines"; return 1; }
}
expect pass parity-image-flaky img_flaky_case
expect fail parity-image-flaky-norerun parity parity-image-flaky-norerun "" "imgflake:img-race-64x64" IMG_RERUN=0
expect fail parity-side-run-fails parity parity-side-run-fails "" "rc:img-explore-64x64"
expect fail parity-base-run-fails parity parity-base-run-fails "rc:win-explore" ""
expect fail parity-shot-panic parity parity-shot-panic "" "panic:race"
expect fail parity-shot-missing parity parity-shot-missing "" "noshot:race"
expect fail parity-shot-differs parity parity-shot-differs "" "shotdiff:race"
expect fail parity-shot-rc parity parity-shot-rc "" "rc:explore"
# A shot the base draws differently run to run is reported (counts first, so a cut line still says it), not
# counted, and keeps its evidence: the three base images and where their pixels differ.
shot_nd_case() {
  local e="$O/shot-nd-evidence"; rm -rf "$e"
  parity parity-shot-nondet "nondet:race" "shotdiff:race" IMAGE_EVIDENCE_DIR="$e" GATES=shots || { echo "the gate failed"; return 1; }
  local g="$O/parity-shot-nondet/out/gates.txt"
  grep -q '^shots (AE 0; 2 targets; 0 real differences; 1 not deterministic base vs base): .*not deterministic (not counted): race$' "$g" \
    || { echo "no counted verdict line"; cat "$g"; return 1; }
  grep -qE '^  shot race: NOT DETERMINISTIC \(base vs base\): 16 of 16 pixels differ .*bbox x 0..3 y 0..3' "$g" || { echo "no place line"; return 1; }
  local f; f=$(ls -d "$e"/*-shot-race/ 2> /dev/null | head -1); [ -n "$f" ] || { echo "no evidence folder"; return 1; }
  grep -q '^shot race base vs base: .*loadavg ' "$f/pixdiff.txt" || { echo "no head line"; return 1; }
  for n in base-race.png rerun1-race.png rerun2-race.png base-race.log; do [ -s "$f$n" ] || { echo "missing $n"; return 1; }; done
}
expect pass parity-shot-nondet shot_nd_case
expect fail parity-shots-empty parity parity-shots-empty "" "" GATES=shots SHOTS=
# A target renamed since the base (scripts/checks/shot-renames.txt): the base draws it under its old name only.
expect pass parity-shot-renamed parity parity-shot-renamed "unknown:new_name" "unknown:old_name" GATES=shots \
  SHOTS="explore new_name" SHOT_BASE_MAP="new_name=old_name"
expect fail parity-shot-renamed-no-map parity parity-shot-renamed-no-map "unknown:new_name" "unknown:old_name" GATES=shots \
  SHOTS="explore new_name"
expect fail parity-shot-renamed-differs parity parity-shot-renamed-differs "unknown:new_name" "unknown:old_name shotdiff:new_name" \
  GATES=shots SHOTS="explore new_name" SHOT_BASE_MAP="new_name=old_name"
# gate.sh's choice of parity shots: a base target, a renamed one (exact pair and prefix rule), one the base lacks.
renames_pick() {
  printf 'old_name new_name\nold_* fresh_*\n' > "$O/renames.txt"
  local got; got=$(printf 'explore\nold_name\nold_x\n' | SHOT_RENAMES="$O/renames.txt" python3 "$HERE/shot_renames.py" pick - \
    explore new_name fresh_x brand_new | tr '\n' ';')
  echo "$got"; [ "$got" = "explore explore;new_name old_name;fresh_x old_x;" ]
}
expect pass shot-renames-pick renames_pick
# gate.sh's private set for a base that knows a fixture under its old name (scripts/checks/fixture-renames.txt).
fixture_alias() {
  local s="$O/fixture-set"; rm -rf "$s"; mkdir -p "$s/saves"; printf 'abc' > "$s/saves/new.sav"
  printf 'saves/old.sav saves/new.sav\nsaves/gone.sav saves/missing.sav\n' > "$O/fixture-renames.txt"
  local a b; a=$(FIXTURE_RENAMES="$O/fixture-renames.txt" python3 "$HERE/fixture_renames.py" alias "$s")
  b=$(FIXTURE_RENAMES="$O/fixture-renames.txt" python3 "$HERE/fixture_renames.py" alias "$s")
  echo "$a / $b"; [ "$a" = "aliased 1" ] && [ "$b" = "aliased 0" ] && [ "$(cat "$s/saves/old.sav")" = abc ] && [ ! -e "$s/saves/gone.sav" ]
}
expect pass fixture-renames-alias fixture_alias
expect fail parity-audio-differs parity parity-audio-differs "" "wavdiff"
expect fail parity-sim-differs parity parity-sim-differs "" "hashdiff:firstrace"
expect fail parity-sim-no-hash parity parity-sim-no-hash "" "nohash:playthrough"
expect fail parity-sim-flow-fails parity parity-sim-flow-fails "" "rc:firstrace"
expect fail parity-flow-panic parity parity-flow-panic "" "panic:playthrough"
expect fail parity-unknown-gate parity parity-unknown-gate "" "" GATES=imagez

# ---- base_cache.sh: the gate's base-binary cache (a fake build; docs/developing/checks.md "Base binary cache") ------
# bc_build DEST: the stand-in for perf.sh build: counts its runs, writes game and pixdiff.
bc_build() { echo run >> "$O/bc-builds"; sleep "${BC_SLEEP:-0}"; mkdir -p "$1"; echo "game $BC_V" > "$1/game"; echo pix > "$1/pixdiff"; }
export -f bc_build
bc_get() { O=$O BC_V=${BC_V:-1} "$HERE/base_cache.sh" get "$O/bc-cache" "$1" "$2" game pixdiff -- bash -c 'bc_build "$1"' _ "$2"; }
BCK=$(printf 'k%.0s' 1 | sha256sum | cut -c1-64)
base_cache_cases() {
  rm -rf "$O/bc-cache" "$O/bc-builds" "$O"/bc-d*
  local r
  r=$(bc_get "$BCK" "$O/bc-d1") && [[ $r == "miss $BCK" ]] || { echo "first: $r"; return 1; }
  r=$(bc_get "$BCK" "$O/bc-d2") && [[ $r == "hit $BCK" ]] || { echo "second: $r"; return 1; }
  [ "$(cat "$O/bc-d2/game")" = "game 1" ] && [ "$(wc -l < "$O/bc-builds")" = 1 ] || { echo "the hit built or gave other bytes"; return 1; }
  [ ! -w "$O/bc-cache/$BCK/game" ] || { echo "the entry is writable"; return 1; }
  # A corrupt entry (a changed byte) is rebuilt, never used.
  chmod u+w "$O/bc-cache/$BCK/game"; echo "game X" > "$O/bc-cache/$BCK/game"
  r=$(bc_get "$BCK" "$O/bc-d3") && [[ $r == "miss $BCK (bad entry: sha256 mismatch"* ]] || { echo "corrupt: $r"; return 1; }
  [ "$(cat "$O/bc-d3/game")" = "game 1" ] && [ "$(wc -l < "$O/bc-builds")" = 2 ] || { echo "the corrupt entry was used"; return 1; }
  # A missing file and a missing manifest: rebuilt too.
  chmod u+w "$O/bc-cache/$BCK"; rm -f "$O/bc-cache/$BCK/pixdiff"
  r=$(bc_get "$BCK" "$O/bc-d4") && [[ $r == "miss $BCK (bad entry: pixdiff missing)" ]] || { echo "missing file: $r"; return 1; }
  chmod u+w "$O/bc-cache/$BCK"; rm -f "$O/bc-cache/$BCK/MANIFEST"
  r=$(bc_get "$BCK" "$O/bc-d5") && [[ $r == "miss $BCK (bad entry: no MANIFEST)" ]] || { echo "no manifest: $r"; return 1; }
  r=$(bc_get "$BCK" "$O/bc-d6") && [[ $r == "hit $BCK" ]] || { echo "after the rebuild: $r"; return 1; }
  # A failed build stores nothing and fails.
  local K2; K2=$(echo k2 | sha256sum | cut -c1-64)
  O=$O "$HERE/base_cache.sh" get "$O/bc-cache" "$K2" "$O/bc-d7" game pixdiff -- false && { echo "a failed build passed"; return 1; }
  [ ! -e "$O/bc-cache/$K2" ] || { echo "a failed build was stored"; return 1; }
  # Two gates missing one key at once: one builds, the other waits and hits.
  local K3; K3=$(echo k3 | sha256sum | cut -c1-64); : > "$O/bc-builds"
  BC_SLEEP=2 bc_get "$K3" "$O/bc-d8" > "$O/bc-r8" & local p=$!
  sleep 0.5; BC_SLEEP=2 bc_get "$K3" "$O/bc-d9" > "$O/bc-r9"; wait $p
  [ "$(wc -l < "$O/bc-builds")" = 1 ] && [ "$(cat "$O/bc-r8" "$O/bc-r9" | sort | cut -d' ' -f1 | tr '\n' ' ')" = "hit miss " ] && grep -q "^hit $K3 (waited [0-9]* s for another gate's build of it)$" "$O/bc-r9" \
    || { echo "concurrent: $(cat "$O/bc-r8" "$O/bc-r9" | tr '\n' ' ') builds $(wc -l < "$O/bc-builds")"; return 1; }
  # Bounded: with GATE_BASE_CACHE_KEEP=2 only the two newest entries stay.
  local i
  for i in 1 2 3; do GATE_BASE_CACHE_KEEP=2 bc_get "$(echo p$i | sha256sum | cut -c1-64)" "$O/bc-p$i" > /dev/null || return 1; sleep 1.1; done
  [ "$(find "$O/bc-cache" -mindepth 1 -maxdepth 1 -regextype egrep -regex '.*/[0-9a-f]{64}' | wc -l)" = 2 ] \
    && [ -d "$O/bc-cache/$(echo p3 | sha256sum | cut -c1-64)" ] || { echo "not bounded: $(ls "$O/bc-cache")"; return 1; }
  # The key: a commit has one (stable); a folder or unknown name has none.
  local k1 k2; k1=$("$HERE/base_cache.sh" key "$REPO" HEAD "$REPO/scripts/perf/perf.sh") && k2=$("$HERE/base_cache.sh" key "$REPO" HEAD "$REPO/scripts/perf/perf.sh") \
    && [[ $k1 =~ ^[0-9a-f]{64}$ ]] && [ "$k1" = "$k2" ] || { echo "key unstable: $k1 $k2"; return 1; }
  k2=$(RUSTFLAGS="-C target-cpu=native" "$HERE/base_cache.sh" key "$REPO" HEAD "$REPO/scripts/perf/perf.sh") && [ "$k1" != "$k2" ] || { echo "RUSTFLAGS not in the key"; return 1; }
  k2=$(CARGO_BUILD_JOBS=3 "$HERE/base_cache.sh" key "$REPO" HEAD "$REPO/scripts/perf/perf.sh") && [ "$k1" = "$k2" ] || { echo "the job count changed the key"; return 1; }
  "$HERE/base_cache.sh" key "$REPO" "$O/no-such-folder" "$REPO/scripts/perf/perf.sh" 2> /dev/null && { echo "a folder got a key"; return 1; }
  return 0
}
expect pass base-cache-hit-miss-corrupt-lock-bound base_cache_cases

# ---- rate gate -----------------------------------------------------------------
rate() { local c=$1; shift; stub "$O/$c/b" "$@"; RATE_FLOWS="firstrace racing" RATE_SECS=1 RATE_SELFTEST=20 "$PERF" rate "$O/$c/out" "$O/$c/b/game"; }
# rate_rc CASE WANT FAULT…: perf.sh rate's exit status must be WANT (0 identical, 1 hard, 3 report-only differences).
rate_rc() { local c=$1 want=$2; shift 2; rate "$c" "$@"; local rc=$?; [ $rc = "$want" ] || { echo "rc $rc, wanted $want"; return 1; }; }
expect pass rate-good rate rate-good
expect fail rate-differs rate rate-differs ratedep
# Report-only: the policy with every "fail" of the rate field turned to "report" (columns and image classes); with the
# real one (every column and image class counts) the same dependence is counted (exit 1).
awk '/^#/ || NF < 3 { print; next } { $2 = ($2 == "fail" ? "report" : $2); print }' "$HERE/rate-columns.txt" > "$O/rate-columns-report.txt"
rate_rc_report() { RATE_POLICY="$O/rate-columns-report.txt" rate_rc "$@"; }
expect pass rate-differs-report-only rate_rc_report rate-differs-report-only 3 ratedep
expect pass rate-differs-counted rate_rc rate-differs-counted 1 ratedep
# The image classes count ("images@CLASS fail"); with them reported a difference is exit 3.
expect pass rate-images-counted rate_rc rate-images-counted 1 rateimg
expect pass rate-images-report-only rate_rc_report rate-images-report-only 3 rateimg
# The image check's evidence: a planted 1-pixel difference is printed (class, rate, tick, count, max diff, box, pixel
# values) and the reference, the frame and a diff PNG are kept in the folder RATE_EVIDENCE_DIR names (not the real one).
rate_evidence() {
  local d="$O/rate-evidence-case"; rm -rf "$d"; mkdir -p "$d/ref" "$d/120" "$d/evid"
  python3 -I - "$HERE/../perf" "$d" << 'PY' || return 1
import sys
sys.path.insert(0, sys.argv[1])
import rateimg
d = sys.argv[2]
rows = [bytes([10, 20, 30] * 8) for _ in range(8)]
rateimg.write_png(d + '/ref/tick-000006.png', 8, 8, rows)
rows[3] = bytes([10, 20, 30] * 5 + [11, 20, 30] + [10, 20, 30] * 2)
rateimg.write_png(d + '/120/tick-000006.png', 8, 8, rows)
PY
  RATE_EVIDENCE_DIR="$d/evid" python3 -I "$HERE/../perf/rateimg.py" "$PIXDIFF" step "$d/ref" "120=$d/120" > "$d/out" 2> "$d/err"
  [ $? = 1 ] || { echo "rc is not 1"; return 1; }
  local f; f=$(ls -d "$d"/evid/*/ 2> /dev/null | head -1); [ -n "$f" ] || { echo "no evidence folder"; return 1; }
  grep -q "evidence ${f%/}" "$d/out" || { echo "the line does not name the folder"; return 1; }
  grep -q "class step, 120 Hz, tick-000006: 1 px differ, max channel diff 1, bbox x 5..5 y 3..3" "$d/err" || { echo "detail line missing"; cat "$d/err"; return 1; }
  grep -q '(5,3) ref (10, 20, 30) got (11, 20, 30)' "$d/err" || { echo "pixel values missing"; return 1; }
  for n in step-120hz-tick-000006-ref.png step-120hz-tick-000006.png step-120hz-tick-000006-diff.png; do
    [ -s "$f$n" ] || { echo "missing $n"; return 1; }
  done
}
expect pass rate-image-evidence rate_evidence
# A pixdiff that reports a difference it did not see (a decode fault of that run): byte-identical frames never reach it
# (identical, exit 0); frames whose bytes differ but whose pixels are the same still count (exit 1), the line says
# "decoders disagree" and the evidence line says whether the files changed during the check.
rate_decoders() {
  local d="$O/rate-decoders-case" want=$1; rm -rf "$d"; mkdir -p "$d/ref" "$d/120" "$d/evid"
  printf '#!/bin/sh\nfor f in "$2"/*.png; do echo "$(basename "$f"): 1 of 64 pixels differ (1.5625 %%), max channel diff 1, mean abs diff 0.00130"; done\n' > "$d/lying-pixdiff"
  chmod +x "$d/lying-pixdiff"
  python3 -I - "$HERE/../perf" "$d" "$want" << 'PY' || return 1
import struct, sys, zlib
sys.path.insert(0, sys.argv[1])
import rateimg
d, want = sys.argv[2], sys.argv[3]
rows = [bytes([10, 20, 30] * 8) for _ in range(8)]
rateimg.write_png(d + '/ref/tick-000006.png', 8, 8, rows)
if want == 'same':
    rateimg.write_png(d + '/120/tick-000006.png', 8, 8, rows)
else:  # the same pixels at another compression level: the bytes differ
    def chunk(t, b):
        return struct.pack('>I', len(b)) + t + b + struct.pack('>I', zlib.crc32(t + b) & 0xffffffff)
    with open(d + '/120/tick-000006.png', 'wb') as f:
        f.write(b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', 8, 8, 8, 2, 0, 0, 0))
                + chunk(b'IDAT', zlib.compress(b''.join(b'\0' + r for r in rows), 1)) + chunk(b'IEND', b''))
PY
  RATE_EVIDENCE_DIR="$d/evid" python3 -I "$HERE/../perf/rateimg.py" "$d/lying-pixdiff" trail0 "$d/ref" "120=$d/120" > "$d/out" 2> "$d/err"
  local rc=$?
  if [ "$want" = same ]; then
    [ $rc = 0 ] || { echo "byte-identical frames: rc $rc"; cat "$d/out" "$d/err"; return 1; }
    grep -q '120 Hz: 1 frames, 1 identical, 0 over' "$d/out" || { echo "not identical"; cat "$d/out"; return 1; }
  else
    [ $rc = 1 ] || { echo "differing bytes: rc $rc (a decoder disagreement must still count)"; return 1; }
    grep -q 'decoders disagree at 120 Hz tick-000006' "$d/out" || { echo "the line does not say the decoders disagree"; cat "$d/out"; return 1; }
    grep -q 'tick-000006: decoders disagree: pixdiff saw 1 of 64 pixels differ.*files unchanged since pixdiff' "$d/err" || { echo "evidence line missing"; cat "$d/err"; return 1; }
  fi
}
expect pass rate-image-bytes-identical rate_decoders same
expect pass rate-image-decoders-disagree rate_decoders recomp
# A jittered run that ends short of the others counts (the runs end on a tick count at every schedule).
expect pass rate-jitter-short-counted rate_rc rate-jitter-short-counted 1 jittershort
expect fail rate-run-fails rate rate-run-fails rc:firstrace
# A flow that needs the private set (exit 3, a SKIP line): without the set (OB_PRIVATE names a folder without its saves)
# a named skip on the RATE line; with the set there the same run fails the gate.
mkdir -p "$O/no-private-set" "$O/full-private-set/tests/fixtures/native_saves"
rate_privskip() {
  local c=$1 set=$2; stub "$O/$c/b" privskip:menus
  OB_PRIVATE="$O/$set" RATE_FLOWS="firstrace menus" RATE_SECS=1 RATE_SELFTEST=20 "$PERF" rate "$O/$c/out" "$O/$c/b/game" || return 1
  grep -q "^RATE: PASS; .*skipped (needs the maintainer's private set (OB_PRIVATE)): menus;" "$O/$c/out/rate.txt" || { echo "the skip is not named on the RATE line"; return 1; }
}
expect pass rate-private-flow-skipped rate_privskip rate-private-flow-skipped no-private-set
expect fail rate-private-flow-with-set rate_privskip rate-private-flow-with-set full-private-set
expect fail rate-selftest-missed rate rate-selftest-missed noselftest

# ---- checks.sh ---------------------------------------------------------------
# checks CASE FAULTS SET [ARGS…] [-- ENV…]: checks.sh on a stub (no build, no cargo test).
# The test-set generator the stub cases use (checks.sh CK_GEN): checks.sh would build it in every case's own target folder
# (a cold build of the workspace's dependencies, 10 minutes of wall at load). Taken from the target folder the gate has built it in
# (next to pixdiff); built here once, in that folder, when it is not there.
GEN=${GEN:-${CARGO_TARGET_DIR:-$REPO/target}/$CK_PDIR/examples/gen}
gen_ready() {
  [ -x "$GEN" ] && return 0
  echo "selfcheck: building the test-set generator once ($GEN)"
  (cd "$REPO" && "$HERE/guard.sh" cpu:3600 cargo build --profile "$CK_PROFILE" -p ob-testcity --example gen) && [ -x "$GEN" ]
}
checks() {
  local c=$1 f=$2 set=$3; shift 3
  # no generator: the whole run stops (a case that expects a failure would pass on the missing step); fd 3 is the run's own output
  gen_ready >&3 2>&3 || { echo "selfcheck: no test-set generator at $GEN" >&3; exit 2; }
  local args=() envs=()
  while [ $# -gt 0 ] && [ "$1" != -- ]; do args+=("$1"); shift; done
  [ $# -gt 0 ] && { shift; envs=("$@"); }
  stub "$O/$c/t/$CK_PDIR" $f; mkdir -p "$O/$c/t/$CK_PDIR/examples"; ln -sf "$PIXDIFF" "$O/$c/t/$CK_PDIR/examples/pixdiff"
  env CARGO_TARGET_DIR="$O/$c/t" SKIP_BUILD=1 SKIP_TESTS=1 HISTORY="$O/$c/history.jsonl" JOBS=2 CK_NO_QUALITY="${CK_NO_QUALITY:-1}" CK_NO_FEATURES=1 CK_NO_ONLINE_OFF="${CK_NO_ONLINE_OFF:-1}" CK_GEN="$GEN" CROSSBUILD=off "${envs[@]}" \
    "$HERE/checks.sh" "$set" "$O/$c/out" "${args[@]}"
}
: > "$O/empty-shots.txt"; printf 'explore\nrace\n' > "$O/two-shots.txt"
expect pass checks-shots-good checks checks-shots-good "" shots explore race -- DET=1
expect fail checks-shots-none checks checks-shots-none "" shots
expect fail checks-no-harness checks checks-no-harness "noharness" shots explore race
expect fail checks-shots-panic checks checks-shots-panic "panic:race" shots explore race
expect fail checks-shots-rc checks checks-shots-rc "rc:race" shots explore race
# Never heard: a stub that would open a sound output finds none (checks.sh sets NFSU2_AUDIO_HOST=none: pass); one
# that opens one anyway (its own host) leaves a line in the sink record and fails the set.
expect pass checks-shots-sink-host-none checks checks-shots-sink-host-none "sink:race" shots explore race
expect fail checks-shots-sink-opened checks checks-shots-sink-opened "sinkalways:race" shots explore race
expect fail checks-shots-nondet checks checks-shots-nondet "nondet:race" shots explore race -- DET=1
expect fail checks-shots-nopng-det checks checks-shots-nopng-det "noshot:race" shots explore race -- DET=1
expect pass checks-fast-good checks checks-fast-good "" fast -- FAST_SHOTS_FILE="$O/two-shots.txt"
# The online-off step is skipped on stubs (CK_NO_ONLINE_OFF); with it switched on the tracer cannot follow the stub and the set must fail on online_off.
expect fail checks-fast-online-off-on-stub checks checks-fast-online-off-on-stub "" fast -- FAST_SHOTS_FILE="$O/two-shots.txt" CK_NO_ONLINE_OFF=
expect fail checks-fast-testset-rates-differ checks checks-fast-testset-rates-differ "lapdiff" fast -- FAST_SHOTS_FILE="$O/two-shots.txt"
expect fail checks-fast-empty-list checks checks-fast-empty-list "" fast -- FAST_SHOTS_FILE="$O/empty-shots.txt"
expect fail checks-fast-no-list checks checks-fast-no-list "" fast -- FAST_SHOTS_FILE="$O/nonexistent.txt"
expect fail checks-fast-flow-panic checks checks-fast-flow-panic "panic:firstdrag" fast -- FAST_SHOTS_FILE="$O/two-shots.txt"
expect fail checks-fast-flow-rc checks checks-fast-flow-rc "rc:postrace" fast -- FAST_SHOTS_FILE="$O/two-shots.txt"
# The Wine smoke is report-only, but a Windows build that does not compile fails the set.
fakewine() { printf '#!/bin/bash\nmkdir -p "$1"; echo "WINE_SMOKE: FAIL (%s) (1 s)" > "$1/wine_smoke.txt"; exit 1\n' "$2" > "$1"; chmod +x "$1"; }
fakewine "$O/fake-smoke-build.sh" build; fakewine "$O/fake-smoke-run.sh" vk_main
expect fail checks-fast-windows-build-fails checks checks-fast-windows-build-fails "" fast -- FAST_SHOTS_FILE="$O/two-shots.txt" WINE_SMOKE=1 WINE_SMOKE_SH="$O/fake-smoke-build.sh"
expect pass checks-fast-smoke-run-fails-report-only checks checks-fast-smoke-run-fails-report-only "" fast -- FAST_SHOTS_FILE="$O/two-shots.txt" WINE_SMOKE=1 WINE_SMOKE_SH="$O/fake-smoke-run.sh"
expect fail checks-fast-prepare-fails checks checks-fast-prepare-fails "prepfail" fast -- FAST_SHOTS_FILE="$O/two-shots.txt"
expect fail checks-fast-prepare-no-stamp checks checks-fast-prepare-no-stamp "nostamp" fast -- FAST_SHOTS_FILE="$O/two-shots.txt"
expect fail checks-fast-prepare-not-idempotent checks checks-fast-prepare-not-idempotent "prepgrow" fast -- FAST_SHOTS_FILE="$O/two-shots.txt"
expect fail checks-fast-prepare-load-adds checks checks-fast-prepare-load-adds "loadgrow" fast -- FAST_SHOTS_FILE="$O/two-shots.txt"
expect fail checks-fast-prepare-level-stale checks checks-fast-prepare-level-stale "levelstale" fast -- FAST_SHOTS_FILE="$O/two-shots.txt"
: > "$O/empty.env"
expect fail checks-no-root env NFSU2_LOCAL_ENV="$O/empty.env" NFSU2_ROOT= "$HERE/checks.sh" shots "$O/no-root" explore

# Studio's shot matrix in the fast set (STUDIO_SHOTS=1; full runs it always): a broken Studio shot fails the set.
expect pass checks-fast-studio-good checks checks-fast-studio-good "" fast -- FAST_SHOTS_FILE="$O/two-shots.txt" \
  STUDIO_SHOTS=1 STUDIO_SIZES=1280x720
expect fail checks-fast-studio-broken checks checks-fast-studio-broken "edrc:props_3d" fast -- FAST_SHOTS_FILE="$O/two-shots.txt" \
  STUDIO_SHOTS=1 STUDIO_SIZES=1280x720

# ---- studio_shots.sh: Studio's World and Races shot matrix on the stand-in ---------------------------------------------
# edshots CASE FAULTS [ENV…]: two sizes (one at display scale 1.5) x the three screens.
edshots() {
  local c=$1 f=$2; shift 2
  stub "$O/$c/b" $f
  env STUDIO_SIZES=1280x720,1920x1080@1.5 JOBS=2 "$@" "$HERE/studio_shots.sh" "$O/$c/out" "$O/$c/b/overbright-studio"
}
expect pass studio-shots-good edshots studio-shots-good ""
expect fail studio-shots-rc edshots studio-shots-rc "edrc:races_map"
expect fail studio-shots-panic edshots studio-shots-panic "edpanic:start"
expect fail studio-shots-no-png edshots studio-shots-no-png "ednoshot:props_3d"
expect fail studio-shots-wrong-size edshots studio-shots-wrong-size "edsize:start"
expect fail studio-shots-flat edshots studio-shots-flat "edflat:start"
expect fail studio-shots-empty-view edshots studio-shots-empty-view "edworld:props_3d"
expect fail studio-shots-toolbar-clipped edshots studio-shots-toolbar-clipped "edclip:races_map"
expect fail studio-shots-layout-clipped edshots studio-shots-layout-clipped "edstudioclip:start"
expect fail studio-shots-not-repeatable edshots studio-shots-not-repeatable "ednondet:props_3d"
expect fail studio-shots-unknown-screen edshots studio-shots-unknown-screen "" STUDIO_SCREENS=start,nonesuch
expect fail studio-shots-no-binary env "$HERE/studio_shots.sh" "$O/studio-shots-no-binary/out" "$O/nonexistent/overbright-studio"
# Headless: the runs start with no display variable (the stand-in refuses one). A copy of the script that keeps
# DISPLAY must fail with the desktop's display set (each copy must differ from the script).
edshots_display() {
  local c=$1 d="$O/$1/s"
  mkdir -p "$d/checks"; ln -sfn "$REPO/scripts/lib" "$d/lib"; cp "$HERE/resolutions.py" "$d/checks/"
  sed 's/env -u DISPLAY -u WAYLAND_DISPLAY/env -u WAYLAND_DISPLAY/' "$HERE/studio_shots.sh" > "$d/checks/studio_shots.sh"
  cmp -s "$HERE/studio_shots.sh" "$d/checks/studio_shots.sh" && { echo "the edit changed nothing"; return 0; }
  stub "$O/$c/b"
  DISPLAY=:0 STUDIO_SIZES=1280x720 bash "$d/checks/studio_shots.sh" "$O/$c/out" "$O/$c/b/overbright-studio"
}
expect fail studio-shots-display-kept edshots_display studio-shots-display-kept
expect pass studio-shots-display-unset edshots studio-shots-display-unset "" DISPLAY=:0 WAYLAND_DISPLAY=wayland-0

# ---- the data-test rule (ck_data_tests): a skip fails only when the run could have avoided it ----------------------
# datatests CASE GAME PRIV BOTH [ENV…]: a cargo test log with that many tests ignored for the game files, the private
# set and both, judged in a tree without the private set (OB_PRIVATE unset) unless ENV says otherwise.
datatests() {
  local c=$1 g=$2 p=$3 b=$4 i; shift 4
  local log="$O/$c.tests.log" tree="$O/$c.tree"; mkdir -p "$tree"
  { echo "test ok_one ... ok"
    for ((i = 0; i < g; i++)); do echo "test game_$i ... ignored, needs NFSU2_ROOT (the player's own game files)"; done
    for ((i = 0; i < p; i++)); do echo "test priv_$i ... ignored, needs OB_PRIVATE (private captures and saves)"; done
    for ((i = 0; i < b; i++)); do echo "test both_$i ... ignored, needs NFSU2_ROOT (the player's own game files) and OB_PRIVATE (private captures and saves)"; done
  } > "$log"
  ( unset OB_PRIVATE OB_REQUIRE; export NFSU2_ROOT="$O/root"; [ $# = 0 ] || export "$@"; . "$HERE/../lib/common.sh"; ck_data_tests "$log" "$tree" )
}
# A public tree with the game files: the private set's tests (alone and with the game files) are a correct skip.
expect pass datatests-public-tree datatests datatests-public-tree 0 42 63
expect fail datatests-game-skip-with-root datatests datatests-game-skip-with-root 1 42 63
expect pass datatests-game-skip-without-root datatests datatests-game-skip-without-root 5 0 0 NFSU2_ROOT=
mkdir -p "$O/private-set"
expect fail datatests-private-here-both datatests datatests-private-here-both 0 0 1 OB_PRIVATE="$O/private-set"
expect fail datatests-private-here-alone datatests datatests-private-here-alone 0 1 0 OB_PRIVATE="$O/private-set"
expect pass datatests-private-here-all-ran datatests datatests-private-here-all-ran 0 0 0 OB_PRIVATE="$O/private-set"
expect fail datatests-require-private datatests datatests-require-private 0 0 2 OB_REQUIRE=private

# ---- the tests step's mask of the player's folders (home_mask.sh) --------------------------------------------------
# homemask CASE SCRIPT: SCRIPT runs masked under a stand-in home (only ~/.local/share/overbright and ~/.cache/overbright
# exist there); the case passes only when the verify passes and the stand-in folders are as before.
homemask() {
  local c=$1 script=$2 h="$O/$1.home"
  mkdir -p "$h/.local/share/overbright" "$h/.cache/overbright"
  ( unset XDG_DATA_HOME XDG_CACHE_HOME; export HOME="$h"
    "$HERE/home_mask.sh" run "$O/$c.mask" bash -c "$script" || exit 3
    "$HERE/home_mask.sh" verify "$O/$c.mask" ) || return 1
  # The stand-in folders themselves stay as they were: the writes went into the mask.
  [ -z "$(find "$h/.local/share/overbright" "$h/.cache/overbright" -mindepth 1)" ] && [ ! -e "$h/.local/share/NFS Underground 2" ]
}
expect pass homemask-untouched homemask homemask-untouched 'ls ~/.local/share/overbright > /dev/null'
expect fail homemask-written homemask homemask-written 'echo x > ~/.local/share/overbright/options.txt'
expect fail homemask-made-and-removed homemask homemask-made-and-removed 'f=~/.local/share/overbright/start-marker.txt; echo 1 > $f; rm $f'
expect fail homemask-cache-written homemask homemask-cache-written 'mkdir ~/.cache/overbright/driver'
expect fail homemask-absent-made homemask homemask-absent-made 'mkdir ~/".local/share/NFS Underground 2"'
# HOME_MASK_NET=private: a fixed UDP port held outside is free inside (another run's tests never meet these), and a
# broadcast to 255.255.255.255 comes back like on a LAN (the LAN discovery tests ask by broadcast).
netmask() {
  local holder
  python3 -c 'import socket,sys,time; s=socket.socket(socket.AF_INET,socket.SOCK_DGRAM); s.bind(("0.0.0.0",0)); print(s.getsockname()[1], flush=True); time.sleep(30)' > "$O/netmask.port" &
  holder=$!
  for _ in $(seq 50); do [ -s "$O/netmask.port" ] && break; sleep 0.1; done
  HOME_MASK_NET=private "$HERE/home_mask.sh" run "$O/netmask.mask" python3 -c 'import socket,sys
p=int(sys.argv[1]); r=socket.socket(socket.AF_INET,socket.SOCK_DGRAM); r.bind(("0.0.0.0",p)); r.settimeout(2)
s=socket.socket(socket.AF_INET,socket.SOCK_DGRAM); s.setsockopt(socket.SOL_SOCKET,socket.SO_BROADCAST,1)
s.sendto(b"ask",("255.255.255.255",p)); d,a=r.recvfrom(16); assert d==b"ask", d; print("broadcast came back from", a)' "$(cat "$O/netmask.port")"
  local rc=$?; kill "$holder" 2> /dev/null; wait "$holder" 2> /dev/null; return $rc
}
expect pass homemask-private-net netmask

# ---- bench, perfstat, perfgate ---------------------------------------------------
bench() { local c=$1; shift; stub "$O/$c/b" "$@"; CONFIGS="racing-orig-64x64 explore-orig-64x64" REPS=2 FRAMES=3 "$PERF" bench "$O/$c/out" new="$O/$c/b/game"; }
expect pass bench-good bench bench-good
expect fail bench-run-fails bench bench-run-fails benchfail:explore
# The A/B gate statistics on a complete and on an incomplete run set.
abgate() {
  local c=$1 drop=$2
  stub "$O/$c/b"
  CONFIGS="racing-orig-64x64 explore-orig-64x64" REPS=2 FRAMES=3 "$PERF" bench "$O/$c/out" base="$O/$c/b/game" new="$O/$c/b/game" || return 2
  [ -z "$drop" ] || rm -f "$O/$c/out/runs/"$drop
  python3 "$REPO/scripts/perf/perfstat.py" gate "$O/$c/out" --base base --new new
}
expect pass perfstat-gate-good abgate perfstat-gate-good ""
expect fail perfstat-gate-missing-config abgate perfstat-gate-missing-config "new__explore-orig-64x64__r*"
expect fail perfstat-gate-missing-rep abgate perfstat-gate-missing-rep "base__racing-orig-64x64__r2.json"
# A truncated run JSON must fail the gate, not be skipped silently.
badjson() { abgate perfstat-gate-bad-json2 "" > /dev/null 2>&1; echo '{"frames": 3,' > "$O/perfstat-gate-bad-json2/out/runs/new__racing-orig-64x64__r1.json"; python3 "$REPO/scripts/perf/perfstat.py" gate "$O/perfstat-gate-bad-json2/out" --base base --new new; }
expect fail perfstat-gate-truncated-json badjson
perfgate() {
  local c=$1; shift
  stub "$O/$c/base"; stub "$O/$c/b" "$@"
  mkdir -p "$O/baselines/sc-$c"; cp "$O/$c/base/game" "$O/baselines/sc-$c/game"; echo "selfcheck baseline" > "$O/baselines/sc-$c/meta.txt"
  REPS=2 FRAMES=3 "$HERE/perfgate.sh" run "$O/$c/out" "$O/$c/b/game" "$O/baselines/sc-$c"
}
expect pass perfgate-good perfgate perfgate-good
expect fail perfgate-bench-fails perfgate perfgate-bench-fails benchfail:race
# The gate set's two "max" configs need PRESET_user (machine-local; a public checkout has none). With it they run: a
# bench failing only in them fails the gate. Without it they are skipped, and the verdict and the log name them.
perfgate_nopreset() {
  grep -v PRESET_user "$NFSU2_LOCAL_ENV" > "$O/local-nopreset.env"
  NFSU2_LOCAL_ENV="$O/local-nopreset.env" PRESET_user= perfgate "$@" || return 1
  grep -q '^PERFGATE: pass .*(skipped 2: rain-max-3840x2160: needs PRESET_user' "$O/$1/out/perfgate.md" \
    && grep -q '^perfgate: SKIP race-max-1920x1080: needs PRESET_user' "$O/$1.log" 2>/dev/null || { echo "the skip is not named"; return 1; }
}
expect fail perfgate-max-runs-with-preset perfgate perfgate-max-runs-with-preset benchfailenh:enh.stub
expect pass perfgate-max-skipped-without-preset perfgate_nopreset perfgate-max-skipped-without-preset benchfailenh:enh.stub

# ---- loadgate.sh: the asset layer's arms --------------------------------------------------------
# One binary, both sources: the base arm must have read the set (the layer's exit line), the original arm must not.
loadg() {
  local c=$1; shift
  stub "$O/$c/b" "$@"; mkdir -p "$O/$c/set" "$O/$c/out/bin"
  # loadgate runs private copies of the binaries (OUT/bin/LABEL): the stub's faults beside them.
  cp "$O/$c/b/faults" "$O/$c/out/bin/faults"
  NFSU2_BASE_SET="$O/$c/set" REPS=8 MODES=warm SCENES="explore race" FRAMES=3 "$HERE/loadgate.sh" bench "$O/$c/out" \
    orig="$O/$c/b/game@original" base="$O/$c/b/game@base" || return 1
  python3 -I "$REPO/scripts/perf/loadstat.py" gate "$O/$c/out" --base orig --new base
}
expect pass loadgate-layer-good loadg loadgate-layer-good
expect fail loadgate-layer-not-read loadg loadgate-layer-not-read nolayer
expect fail loadgate-layer-in-original loadg loadgate-layer-in-original layeralways

# The unit scene: one kind's load from the original's encoding against its load from open files, each arm on its own
# set (`@set=DIR`). The sets' own files say what the stand-in's load took and which model it made.
unitg() {
  local c=$1 slow=$2 model=$3; shift 3
  stub "$O/$c/b" "$@"; mkdir -p "$O/$c/kept" "$O/$c/open" "$O/$c/out/bin"
  cp "$O/$c/b/faults" "$O/$c/out/bin/faults"; cp "$O/$c/b/game" "$O/$c/b/overbright-import"
  echo 10 > "$O/$c/kept/load_ms"; echo "$slow" > "$O/$c/open/load_ms"; echo "$model" > "$O/$c/open/model"; echo m0 > "$O/$c/kept/model"
  UNIT=cars-PEUGOT REPS=8 MODES=warm SCENES=unit "$HERE/loadgate.sh" bench "$O/$c/out" \
    kept="$O/$c/b/game@set=$O/$c/kept" open="$O/$c/b/game@set=$O/$c/open" || return 1
  python3 -I "$REPO/scripts/perf/loadstat.py" gate "$O/$c/out" --base kept --new open
}
expect pass unit-gate-faster unitg unit-gate-faster 6 m0
expect pass unit-gate-same unitg unit-gate-same 10 m0
expect fail unit-gate-slower unitg unit-gate-slower 40 m0
expect fail unit-gate-other-model unitg unit-gate-other-model 8 m1
expect fail unit-gate-no-layer-line unitg unit-gate-no-layer-line 8 m0 nolayer
expect fail unit-gate-run-fails unitg unit-gate-run-fails 8 m0 unitrc

# ---- lavapipe.sh ---------------------------------------------------------------------
: > "$O/fake_icd.json"
lvp() { local c=$1; shift; stub "$O/$c/b" "$@"; LVP_ICD="$O/fake_icd.json" LVP_SHOTS="main" "$HERE/lavapipe.sh" "$O/$c/out" "$O/$c/b/game"; }
expect pass lavapipe-good lvp lavapipe-good "adapter:llvmpipe (LLVM 20.1.8, 256 bits)"
expect fail lavapipe-hardware-gpu lvp lavapipe-hardware-gpu
expect fail lavapipe-no-adapter-line lvp lavapipe-no-adapter-line noadapter
expect fail lavapipe-panic lvp lavapipe-panic "adapter:llvmpipe" "panic:main"
skipcase() { local r; LVP_ICD="$O/nonexistent_icd.json" "$HERE/lavapipe.sh" "$O/lavapipe-skip/out" "$O/lavapipe-good/b/game"; r=$?; [ $r = 3 ]; }
expect pass lavapipe-skip-is-rc3 skipcase

# ---- matrix.sh -----------------------------------------------------------------------
mat() { local c=$1; shift; stub "$O/$c/b" "$@"; SCENES=explore PAIR_SCENES= "$HERE/matrix.sh" "$O/$c/b/game" "$O/$c/out"; }
expect pass matrix-good mat matrix-good
expect fail matrix-panic mat matrix-panic matrixpanic

# ---- memsoak.sh -----------------------------------------------------------------------
msoak() { local c=$1; shift; stub "$O/$c/b" "$@"; CYCLES=8 "$HERE/memsoak.sh" "$O/$c/b/game" "$O/$c/out"; }
expect pass memsoak-good msoak memsoak-good
expect fail memsoak-grows msoak memsoak-grows soakgrow
expect fail memsoak-no-line msoak memsoak-no-line nosoak
expect fail memsoak-panic msoak memsoak-panic panic:soak

# ---- wine_smoke.sh: the runs' environment (--env-check, a stand-in for wine) ----------------------------------
# Good: the windowed steps drop the inherited NFSU2_HEADLESS_ONLY (exported above, as checks.sh does), every run
# stays on the script's own display, the headless runs set the guard themselves, the windowed runs name no sound
# host themselves (not inherited from checks.sh) and every run has Wine's sound drivers off (a check is never
# heard). Broken: copies of the script with
# one of those taken out (each copy must differ from the script, or the case proves nothing).
wsenv() {
  local c=$1 sedexpr=$2 d="$O/$1/s"
  mkdir -p "$d/checks"; ln -sfn "$REPO/scripts/lib" "$d/lib"
  cp "$HERE/wine_exit_note.c" "$d/checks/"
  if [ -z "$sedexpr" ]; then cp "$HERE/wine_smoke.sh" "$d/checks/"
  else sed "$sedexpr" "$HERE/wine_smoke.sh" > "$d/checks/wine_smoke.sh"
    cmp -s "$HERE/wine_smoke.sh" "$d/checks/wine_smoke.sh" && { echo "the edit '$sedexpr' changed nothing"; return 0; }
  fi
  bash "$d/checks/wine_smoke.sh" --env-check "$O/$c/out"
}
expect pass wineenv-good wsenv wineenv-good ""
expect fail wineenv-window-inherits-guard wsenv wineenv-window-inherits-guard '/^  env -u WAYLAND_DISPLAY/s/ -u NFSU2_HEADLESS_ONLY//'
expect fail wineenv-window-desktop-display wsenv wineenv-window-desktop-display '/^  env -u WAYLAND_DISPLAY/s/ DISPLAY=":$DNUM"//'
expect fail wineenv-window-wayland wsenv wineenv-window-wayland '/^  env -u WAYLAND_DISPLAY/s/-u WAYLAND_DISPLAY //'
expect fail wineenv-headless-unguarded wsenv wineenv-headless-unguarded '/^  W "\${WENV\[@\]}"/s/ NFSU2_HEADLESS_ONLY=1//'
expect fail wineenv-window-heard wsenv wineenv-window-heard '/^  env -u WAYLAND_DISPLAY/s/ NFSU2_AUDIO_HOST=none//'
expect fail wineenv-wine-sound-driver wsenv wineenv-wine-sound-driver '/WINEDLLOVERRIDES=/s/winepulse\.drv=;//'
# rc 137 from Wine after the program's own exit counts as its status (the note), a kill before it does not.
expect fail wineenv-exit-note-ignored wsenv wineenv-exit-note-ignored '/REAPED+=/s/ RC=\$st;//'
expect fail wineenv-exit-note-any wsenv wineenv-exit-note-any '/^  if \[ \$RC = 137 \]; then/a\    RC=0'

# A failed step keeps its evidence outside the gate folder (WINE_EVIDENCE_DIR: a temp folder here): log, work
# folder, timing; only the 20 newest folders stay.
wsevid() {
  local c=$1 e="$O/$1/evid"; rm -rf "$e"; mkdir -p "$e"
  for i in $(seq 22); do mkdir -p "$e/20200101-0000$(printf %02d $i)-old-x"; done
  WINE_EVIDENCE_DIR="$e" WINE_EVIDENCE_FAKE=1 wsenv "$c" "" > "$O/$c.out" 2>&1
  local d; d=$(ls -1d "$e"/*-fake_step 2> /dev/null | head -1)
  [ -n "$d" ] && grep -q '^step=fake_step' "$d/timing.txt" && grep -q 'fake log' "$d/fake_step.log" \
    && grep -q 'fake screen' "$d/fake_step_dir/screen.txt" && [ -f "$d/fake_step_dir/a.png" ] \
    && [ "$(ls -1d "$e"/*/ | wc -l)" = 20 ] && [ ! -d "$e/20200101-000001-old-x" ] && [ -d "$e/20200101-000022-old-x" ]
}
expect pass wineenv-evidence-kept wsevid wineenv-evidence-kept

# A step whose program the scoped build did not make (WINE_UNBUILT) is SKIP, not FAIL; the same miss in a full run
# (WINE_UNBUILT empty) is FAIL, and a scope that left out another program does not excuse it. The env-check
# runs one such step (fake_missing) with Studio missing.
wsskip() { # wsskip CASE UNBUILT WANT: the env-check's line for fake_missing; 0 when it reads WANT (SKIP or FAIL)
  local c=$1 u=$2 want=$3
  WINE_SKIP_FAKE=1 WINE_UNBUILT="$u" wsenv "$c" "" > "$O/$c.out" 2>&1
  local f="$O/$c/out/wine_smoke.txt"
  if [ "$want" = SKIP ]; then grep -qx 'fake_missing: SKIP (not built in this scope: overbright-studio)' "$f" 2> /dev/null
  else grep -qx 'fake_missing: FAIL faked missing Studio' "$f" 2> /dev/null; fi
}
wsskip_scoped() { wsskip wineskip-scoped "overbright-studio overbright" SKIP; }
wsskip_full() { wsskip wineskip-full "" FAIL; }
wsskip_other() { wsskip wineskip-other "overbright" FAIL; }
expect pass wineskip-scoped-skips wsskip_scoped
expect pass wineskip-full-fails wsskip_full
expect pass wineskip-other-scope-fails wsskip_other

# ---- a check whose default input is a private fixture (halo.sh: the finished-career save) ----------------------
# In a tree without the private set (a copy of the script, lib/ linked) and no OB_PRIVATE: exit 3 with the SKIP line
# naming the set. With the save in $OB_PRIVATE the check runs: a bench that fails then fails it (exit 2).
halo_tree() {
  local d="$O/$1/tree"; mkdir -p "$d/scripts/checks"; ln -sfn "$REPO/scripts/lib" "$d/scripts/lib"
  cp "$HERE/halo.sh" "$HERE/halo.py" "$d/scripts/checks/"; stub "$O/$1/b" "${@:2}"
}
halo_public() {
  halo_tree "$1"; ( unset OB_PRIVATE HALO_SAVE; bash "$O/$1/tree/scripts/checks/halo.sh" "$O/$1/out" "$O/$1/b/game" ); local rc=$?
  [ $rc = 3 ] || { echo "rc $rc, wanted 3 (skipped)"; return 1; }
  grep -q "^halo: SKIP (.*needs the maintainer's private set (OB_PRIVATE)" "$O/$1.log" || { echo "no SKIP line naming the private set"; return 1; }
}
halo_private() {
  halo_tree "$1" benchfail:explore; mkdir -p "$O/$1/set/tests/fixtures/native_saves"; : > "$O/$1/set/tests/fixtures/native_saves/career_complete.sav"
  ( unset HALO_SAVE; OB_PRIVATE="$O/$1/set" bash "$O/$1/tree/scripts/checks/halo.sh" "$O/$1/out" "$O/$1/b/game" )
}
expect pass halo-skipped-without-private-set halo_public halo-skipped-without-private-set
expect fail halo-runs-with-private-set halo_private halo-runs-with-private-set

# ---- layering.sh (the render and harness layering lint) -------------------------------------------------------
# A small tree with the lint and its two lists: one listed hit per rule passes, test code passes; a new hit of
# each rule (the harness outside its feature, an ungated test module, a settings read, the enhancement layer, a
# QoL read, global state) fails.
layering() {
  local c=$1 what=${2:-} t="$O/$1"
  mkdir -p "$t/scripts/checks" "$t/crates/ob-render/src/render/native" "$t/crates/ob-game/src/hud"
  cp "$HERE/layering.sh" "$t/scripts/checks/"
  printf '# list\ncrates/ob-render/src/render/native/a.rs\tlet x = crate::qol::hdr_active();\ncrates/ob-render/src/render/native/a.rs\tfn t() { crate::qol::Enhancements::default().apply(); }\n' > "$t/scripts/checks/layering-settings-allow.txt"
  printf '# list\nqol\tcrates/ob-render/src/render/native/a.rs\tlet x = crate::qol::hdr_active();\twhy\nstate\tcrates/ob-render/src/render/native/a.rs\tstatic N: AtomicU8 = AtomicU8::new(0);\twhy\n' > "$t/scripts/checks/layering-allow.txt"
  printf 'fn f() {\n    let x = crate::qol::hdr_active();\n}\nstatic N: AtomicU8 = AtomicU8::new(0);\n#[cfg(test)]\nmod tests {\n    fn t() { crate::qol::Enhancements::default().apply(); }\n}\n' > "$t/crates/ob-render/src/render/native/a.rs"
  printf '#[cfg(all(test, feature = "dev-harness"))]\nmod tests;\n#[cfg(feature = "dev-harness")]\nuse crate::dev::x;\n' > "$t/crates/ob-game/src/hud/mod.rs"
  printf 'fn t() { crate::dev::state_hash::v(); }\n' > "$t/crates/ob-game-dev/src/tests/hud_tick.rs"
  case $what in
    harness) printf 'fn g() { dev::shot::list(); }\n' >> "$t/crates/ob-game/src/hud/mod.rs" ;;
    test-mod) printf 'mod tests;\n' > "$t/crates/ob-game/src/hud/mod.rs" ;;
    settings) printf 'fn h() { crate::render::RenderOptions::in_force(); }\n' >> "$t/crates/ob-render/src/render/native/a.rs" ;;
    enh) printf 'use crate::render::enh::x;\n' >> "$t/crates/ob-render/src/render/native/a.rs" ;;
    qol) printf 'fn h() { let y = crate::qol::hdr_active(); }\n' >> "$t/crates/ob-render/src/render/native/a.rs" ;;
    state) printf 'static M: Mutex<u8> = Mutex::new(0);\n' >> "$t/crates/ob-render/src/render/native/a.rs" ;;
  esac
  bash "$t/scripts/checks/layering.sh" "$t"
}
expect pass layering-good layering layering-good
for w in harness test-mod settings enh qol state; do expect fail "layering-new-$w" layering "layering-new-$w" "$w"; done

# ---- determinism.sh (#702: clock, dirs, pin, maps) ------------------------------------------------------------------
# A small tree with the checks' scripts, a scope and an empty allow list: clean code passes; a wall-clock read in the
# simulation, a direct directory listing in loading code, a missing or floating toolchain pin and a hash-map
# iteration in the simulation each fail; test code is not looked at; a stale allow-list line fails.
det_tree() { # CASE [WHAT]
  local c=$1 what=${2:-} t="$O/$1"
  mkdir -p "$t/scripts/checks" "$t/crates/ob-sim/src" "$t/crates/ob-assets/src" "$t/scripts/release/container"
  cp "$HERE/determinism.sh" "$HERE/determinism.py" "$t/scripts/checks/"
  printf 'sim\tcrates/ob-sim/src\tx\nload\tcrates/ob-assets/src\tx\nload\tcrates/ob-sim/src\tx\n' > "$t/scripts/checks/determinism-scope.txt"
  : > "$t/scripts/checks/determinism-allow.txt"
  printf 'pub fn tick(t: u32) -> u32 { t + 1 }\n#[cfg(test)]\nmod tests {\n    fn t() { let _ = std::time::Instant::now(); let _ = std::fs::read_dir("."); }\n}\n' > "$t/crates/ob-sim/src/lib.rs"
  printf 'pub fn load() { let _ = ob_core::dir_order::read_dir("."); }\n' > "$t/crates/ob-assets/src/lib.rs"
  printf 'ARG RUST_VERSION=1.98.0\nARG SHA_RUSTC=%064d\nARG SHA_CARGO=%064d\nARG SHA_STD_LINUX=%064d\n# no rustup here\nRUN for pair in "rustc-$RUST_VERSION $SHA_RUSTC" "cargo-$RUST_VERSION $SHA_CARGO" "rust-std-$RUST_VERSION $SHA_STD_LINUX"; do echo $pair; done\n' 1 2 3 > "$t/scripts/release/container/Containerfile"
  case $what in
    clock) printf 'pub fn tick() -> f32 { std::time::Instant::now().elapsed().as_secs_f32() }\n' > "$t/crates/ob-sim/src/extra.rs" ;;
    dirs) printf 'pub fn load2() { let _ = std::fs::read_dir("."); }\n' >> "$t/crates/ob-assets/src/lib.rs" ;;
    dirs-sim) printf 'pub fn load2() { let _ = std::fs::read_dir("."); }\n' > "$t/crates/ob-sim/src/extra.rs" ;;
    stale) printf 'clock\tcrates/ob-sim/src/lib.rs\tlet _ = gone();\twhy\n' >> "$t/scripts/checks/determinism-allow.txt" ;;
    listed) printf 'pub fn tick2() { let _ = std::time::SystemTime::now(); }\n' > "$t/crates/ob-sim/src/extra.rs"
            printf 'clock\tcrates/ob-sim/src/extra.rs\tpub fn tick2() { let _ = std::time::SystemTime::now(); }\twhy\n' >> "$t/scripts/checks/determinism-allow.txt" ;;
    pin-none) rm -f "$t/scripts/release/container/Containerfile" ;;
    pin-float) sed -i 's/^ARG RUST_VERSION=.*/ARG RUST_VERSION=stable/' "$t/scripts/release/container/Containerfile" ;;
    pin-sha) sed -i '/^ARG SHA_CARGO=/d' "$t/scripts/release/container/Containerfile" ;;
    pin-badsha) sed -i 's/^ARG SHA_CARGO=.*/ARG SHA_CARGO=abc/' "$t/scripts/release/container/Containerfile" ;;
    pin-rustup) printf 'RUN curl https://sh.rustup.rs | sh\n' >> "$t/scripts/release/container/Containerfile" ;;
    pin-differ) sed 's/1\.98\.0/1.97.0/' "$t/scripts/release/container/Containerfile" > "$t/scripts/release/container/Containerfile.linux" ;;
  esac
}
det_run() { # CASE RULE [WHAT]
  det_tree "$1" "${3:-}"; bash "$O/$1/scripts/checks/determinism.sh" "$2" "$O/$1"
}
expect pass det-clock-good det_run det-clock-good clock
expect fail det-clock-new-read det_run det-clock-new-read clock clock
expect pass det-clock-listed det_run det-clock-listed clock listed
expect fail det-clock-stale-allow det_run det-clock-stale-allow clock stale
expect pass det-dirs-good det_run det-dirs-good dirs
expect fail det-dirs-direct det_run det-dirs-direct dirs dirs
expect fail det-dirs-direct-in-sim det_run det-dirs-direct-in-sim dirs dirs-sim
expect pass det-pin-good det_run det-pin-good pin
for w in none float sha badsha rustup differ; do expect fail "det-pin-$w" det_run "det-pin-$w" pin "pin-$w"; done
# maps: a package of its own with the lint's list; the planted iteration must be found, the audited one not.
det_maps() { # CASE WHAT
  local c=$1 what=$2 t="$O/$1"
  det_tree "$c" ""
  cp "$REPO/clippy.toml" "$t/clippy.toml"
  printf '[workspace]\nmembers = ["crates/ob-sim"]\nresolver = "3"\n' > "$t/Cargo.toml"
  printf '[package]\nname = "ob-sim"\nversion = "0.0.0"\nedition = "2024"\n' > "$t/crates/ob-sim/Cargo.toml"
  printf '#![deny(clippy::disallowed_methods)]\nuse std::collections::HashMap;\npub fn total(m: &HashMap<u32, u32>) -> u32 { m.values().sum() }\n' > "$t/crates/ob-sim/src/lib.rs"
  case $what in
    audited) printf '#![deny(clippy::disallowed_methods)]\nuse std::collections::HashMap;\n#[allow(clippy::disallowed_methods, reason = "a sum")]\npub fn total(m: &HashMap<u32, u32>) -> u32 { m.values().sum() }\n' > "$t/crates/ob-sim/src/lib.rs" ;;
    sorted) printf '#![deny(clippy::disallowed_methods)]\nuse std::collections::{BTreeMap, HashMap};\npub fn total(m: &HashMap<u32, u32>) -> u32 { m.get(&1).copied().unwrap_or(0) }\npub fn ordered(m: &BTreeMap<u32, u32>) -> u32 { m.values().sum() }\n' > "$t/crates/ob-sim/src/lib.rs" ;;
    noattr) printf 'use std::collections::HashMap;\npub fn total(m: &HashMap<u32, u32>) -> u32 { m.get(&1).copied().unwrap_or(0) }\n' > "$t/crates/ob-sim/src/lib.rs" ;;
  esac
  MAPS_ROOTS="crates/ob-sim/src/lib.rs" MAPS_PACKAGES="-p ob-sim --lib" CARGO_TARGET_DIR="$O/$c-target" bash "$t/scripts/checks/determinism.sh" maps "$t"
}
expect pass det-maps-sorted det_maps det-maps-sorted sorted
expect pass det-maps-audited det_maps det-maps-audited audited
expect fail det-maps-planted-iteration det_maps det-maps-planted-iteration planted
expect fail det-maps-attribute-removed det_maps det-maps-attribute-removed noattr

# ---- detmath.sh (the same-everywhere math lint) ----------------------------------------------------------------
# The lint plants a standard call in a copy of the tree and must fail on it (and pass on the clean copy).
detmath() { bash "$HERE/detmath.sh" --selfcheck "$(cd "$HERE/../.." && pwd)"; }
expect pass detmath-planted-call-fails detmath

# ---- crossbuild.py (the cross-build gate's symbol check and comparison) -------------------------------------------
# Planted C math calls (out of line and inlined) fail the symbol check, a test's call and exact functions pass; a
# planted hash difference, a short table, a changed end and a missing run fail the comparison.
expect pass crossbuild-planted-call-and-hash-fail python3 -I "$HERE/crossbuild.py" selfcheck "$O/crossbuild-self"

# ---- stray_opens.sh (the stray-open lint) ----------------------------------------------------------------------
# A small tree: a listed count passes; a new file with a direct open, one more open in a listed file, a list line
# above the file's count, and test code (not counted) behave as the lint says.
stray_opens() {
  local c=$1 what=${2:-} t="$O/$1"
  mkdir -p "$t/scripts/checks" "$t/src"
  cp "$HERE/stray_opens.sh" "$HERE/stray_opens.py" "$t/scripts/checks/"
  printf 'fn f() { let _ = std::fs::read("a"); }\n// std::fs::read("c")\n#[cfg(test)]\nmod t { fn g() { std::fs::read("b"); } }\n' > "$t/src/a.rs"
  printf '# list\nsrc/a.rs\t1\town data\n' > "$t/scripts/checks/stray-opens.txt"
  case $what in
    new-file) printf 'fn f() { let _ = std::fs::File::open("a"); }\n' > "$t/src/b.rs" ;;
    more) printf 'fn h() { let _ = std::fs::read_dir("a"); }\n' | cat - "$t/src/a.rs" > "$t/src/a2.rs" && mv "$t/src/a2.rs" "$t/src/a.rs" ;;
    stale) printf '# list\nsrc/a.rs\t2\town data\n' > "$t/scripts/checks/stray-opens.txt" ;;
    noreason) printf '# list\nsrc/a.rs\t1\t\n' > "$t/scripts/checks/stray-opens.txt" ;;
  esac
  bash "$t/scripts/checks/stray_opens.sh" "$t"
}
expect pass stray-opens-good stray_opens stray-opens-good
for w in new-file more stale noreason; do expect fail "stray-opens-$w" stray_opens "stray-opens-$w" "$w"; done

# ---- original_readers.sh (the original-encoding ratchet) --------------------------------------------------------------
# A small tree: a listed crate using a listed parser module passes; a new crate reading one, a listed crate reading
# another module, a new crate depending on ob-formats, a module the crate stopped using and a dependency it dropped
# fail; test code is not counted.
original_readers() {
  local c=$1 what=${2:-} t="$O/$1"
  mkdir -p "$t/scripts/checks" "$t/crates/ob-a/src" "$t/crates/ob-formats/src/formats" "$t/src"
  cp "$HERE/original_readers.sh" "$HERE/original_readers.py" "$t/scripts/checks/"
  printf 'reader solid bundle\ndepends ob-a\nuses ob-a solid\n' > "$t/scripts/checks/original-readers.txt"
  printf '[package]\nname = "ob-a"\n[dependencies]\nob-formats = { path = "../ob-formats" }\n' > "$t/crates/ob-a/Cargo.toml"
  printf 'use ob_formats::formats::solid::Solid;\n#[cfg(test)]\nmod t { use ob_formats::formats::bundle; }\n' > "$t/crates/ob-a/src/lib.rs"
  printf 'pub fn x() {}\n' > "$t/crates/ob-formats/src/formats/solid.rs"
  case $what in
    new-crate) mkdir -p "$t/crates/ob-b/src"; printf 'use ob_formats::formats::solid;\n' > "$t/crates/ob-b/src/lib.rs" ;;
    new-module) printf 'use ob_formats::formats::{bundle, self};\n' | cat - "$t/crates/ob-a/src/lib.rs" > "$t/l.rs" && mv "$t/l.rs" "$t/crates/ob-a/src/lib.rs" ;;
    new-dependency) mkdir -p "$t/crates/ob-c/src"; printf '[dependencies]\nob-formats = { path = "../ob-formats" }\n' > "$t/crates/ob-c/Cargo.toml"; : > "$t/crates/ob-c/src/lib.rs" ;;
    stale-module) printf 'reader solid bundle\ndepends ob-a\nuses ob-a solid bundle\n' > "$t/scripts/checks/original-readers.txt" ;;
    stale-dependency) printf 'reader solid bundle\ndepends ob-a\ndepends ob-z\nuses ob-a solid\n' > "$t/scripts/checks/original-readers.txt" ;;
  esac
  bash "$t/scripts/checks/original_readers.sh" "$t"
}
expect pass original-readers-good original_readers original-readers-good
for w in new-crate new-module new-dependency stale-module stale-dependency; do expect fail "original-readers-$w" original_readers "original-readers-$w" "$w"; done

# ---- docs_later.sh (every deferral in the public docs names an issue) ------------------------------------------
# A small tree: a deferral with an issue reference passes, one without fails, an allowed one passes, a skipped
# folder and fenced code are not scanned, a reference in the same list item counts but one in the next item does not.
docs_later() {
  local c=$1 what=${2:-} t="$O/$1"
  mkdir -p "$t/scripts/checks" "$t/docs/notes"
  cp "$HERE/docs_later.sh" "$HERE/docs_later.py" "$HERE/docs-later-phrases.txt" "$t/scripts/checks/"
  printf 'docs/notes/\n' > "$t/scripts/checks/docs-later-skip.txt"
  : > "$t/scripts/checks/docs-later-allow.txt"
  printf 'Rain comes later (#12).\n\n- Sound: not yet there, see https://github.com/x/y/issues/7.\n- Plain item.\n' > "$t/README.md"
  printf 'Studio is a preview.\n' > "$t/docs/notes/lab.md"
  printf '```\ncomes later\n```\n' > "$t/docs/code.md"
  case $what in
    bare) printf 'The pad page comes later.\n' > "$t/docs/a.md" ;;
    next-item) printf -- '- Planned feature.\n- Other item, see #5.\n' > "$t/docs/a.md" ;;
    allowed) printf 'The preview of 0.5 changed it.\n' > "$t/docs/a.md"; printf 'docs/a\\.md\tpreview of 0\\.5\n' > "$t/scripts/checks/docs-later-allow.txt" ;;
    wrong-file) printf 'The preview of 0.5 changed it.\n' > "$t/docs/a.md"; printf 'docs/b\\.md\tpreview of 0\\.5\n' > "$t/scripts/checks/docs-later-allow.txt" ;;
  esac
  bash "$t/scripts/checks/docs_later.sh" "$t"
}
expect pass docs-later-good docs_later docs-later-good
expect pass docs-later-allowed docs_later docs-later-allowed allowed
for w in bare next-item wrong-file; do expect fail "docs-later-$w" docs_later "docs-later-$w" "$w"; done

# ---- studio_checks.sh (the Studio preview's budget, lint and registry-coverage checks) ---------------------------
# A small tree with the files the checks read: a registry of two commands, the docs naming both, a test naming both, a
# crate with one dependency (budget 2), clean production code. Each case breaks one thing.
studio_tree() {
  local t=$1 s=$t/crates/ob-studio
  rm -rf "$t"; mkdir -p "$t/scripts/checks" "$s/src" "$s/tests" "$t/docs/modding" "$t/crates/dep/src"
  cp "$HERE/studio_checks.sh" "$HERE/studio_checks.py" "$t/scripts/checks/"
  printf '# s\nbudget ob-studio 2\n' > "$t/scripts/checks/studio-checks.txt"
  printf 'pub const COMMANDS: &[Command] = &[\n  Command { name: "props.move", kind: K, args: &[] },\n  Command { name: "pack.create", kind: K, args: &[] },\n];\n' > "$s/src/registry.rs"
  printf 'pub fn f() { let _ = 1; }\n' > "$s/src/lib.rs"
  printf '`props move` and `pack create`\n' > "$t/docs/modding/studio-cli.md"
  printf '#[test] fn t() { run(&["props", "move"]); run(&["pack", "create"]); }\n' > "$s/tests/cli.rs"
  printf '[workspace]\nmembers = ["crates/ob-studio", "crates/dep"]\nresolver = "2"\n' > "$t/Cargo.toml"
  printf '[package]\nname = "ob-studio"\nversion = "0.1.0"\nedition = "2021"\n[dependencies]\ndep = { path = "../dep" }\n' > "$s/Cargo.toml"
  printf '[package]\nname = "dep"\nversion = "0.1.0"\nedition = "2021"\n' > "$t/crates/dep/Cargo.toml"
  : > "$t/crates/dep/src/lib.rs"
  (cd "$t" && CARGO_TARGET_DIR="$t/target" cargo generate-lockfile --offline > /dev/null 2>&1)
}
studio_checks() {
  local c=$1 what=${2:-} t="$O/$1" s="$O/$1/crates/ob-studio"
  studio_tree "$t"
  case $what in
    todo) printf 'pub fn g() { todo!() }\n' >> "$s/src/lib.rs" ;;
    print) printf 'pub fn g() { println!("x"); }\n' >> "$s/src/lib.rs" ;;
    stale-print-ok) printf 'print-ok crates/ob-studio/src/lib.rs says why\n' >> "$t/scripts/checks/studio-checks.txt" ;;
    budget) printf '[package]\nname = "dep2"\nversion = "0.1.0"\nedition = "2021"\n' > /dev/null
            mkdir -p "$t/crates/dep2/src"; : > "$t/crates/dep2/src/lib.rs"
            printf '[package]\nname = "dep2"\nversion = "0.1.0"\nedition = "2021"\n' > "$t/crates/dep2/Cargo.toml"
            printf '\ndep2 = { path = "../dep2" }\n' >> "$s/Cargo.toml"
            sed -i 's|"crates/dep"\]|"crates/dep", "crates/dep2"]|' "$t/Cargo.toml"
            (cd "$t" && cargo generate-lockfile --offline > /dev/null 2>&1) ;;
    loose-budget) printf '# s\nbudget ob-studio 9\n' > "$t/scripts/checks/studio-checks.txt" ;;
    undocumented) printf '`props move`\n' > "$t/docs/modding/studio-cli.md" ;;
    untested) printf '#[test] fn t() { run(&["props", "move"]); }\n' > "$s/tests/cli.rs" ;;
    new-command) sed -i 's|^\];|  Command { name: "props.spin", kind: K, args: \&[] },\n];|' "$s/src/registry.rs"
                 printf '`props spin`\n' >> "$t/docs/modding/studio-cli.md" ;;
  esac
  CARGO_TARGET_DIR="$t/target" bash "$t/scripts/checks/studio_checks.sh" "$t"
}
expect pass studio-checks-good studio_checks studio-checks-good
for w in todo print stale-print-ok budget loose-budget undocumented untested new-command; do
  expect fail "studio-checks-$w" studio_checks "studio-checks-$w" "$w"; done

# ---- wasm32.sh (the packages on the `wasm` line build for the web) -------------------------------------------------
wasm32() {
  local t="$O/$1"; rm -rf "$t"; mkdir -p "$t/src"
  printf '[package]\nname = "w"\nversion = "0.1.0"\nedition = "2021"\n' > "$t/Cargo.toml"
  printf 'wasm w\n' > "$t/crate-layers.txt"
  if [ "${2:-}" = bad ]; then printf '#[cfg(target_arch = "wasm32")] compile_error!("not for the web");\n' > "$t/src/lib.rs"; else : > "$t/src/lib.rs"; fi
  (cd "$t" && CARGO_TARGET_DIR="$t/target" cargo generate-lockfile --offline > /dev/null 2>&1)
  CARGO_TARGET_DIR="$t/target" bash "$HERE/wasm32.sh" "$t" "$t/crate-layers.txt"
}
if rustup target list --installed 2> /dev/null | grep -qx wasm32-unknown-unknown; then
  expect pass wasm32-good wasm32 wasm32-good
  expect fail wasm32-breaks wasm32 wasm32-breaks bad
else echo "wasm32 cases: skipped (target not installed)"; fi

# A build folder another cargo holds (a test build: cargo takes its lock for the whole build) must not make the web build
# wait: wasm32.sh builds in a folder of its own. The lock is held here by flock on the very file cargo locks.
wasm32_busy() {
  local t="$O/$1"; rm -rf "$t"; mkdir -p "$t/src" "$t/target/debug"
  printf '[package]\nname = "w"\nversion = "0.1.0"\nedition = "2021"\n' > "$t/Cargo.toml"
  printf 'wasm w\n' > "$t/crate-layers.txt"; : > "$t/src/lib.rs"
  (cd "$t" && CARGO_TARGET_DIR="$t/target" cargo generate-lockfile --offline > /dev/null 2>&1)
  flock -x "$t/target/debug/.cargo-lock" sleep 300 & local holder=$!
  sleep 1
  CARGO_TARGET_DIR="$t/target" timeout 120 bash "$HERE/wasm32.sh" "$t" "$t/crate-layers.txt"; local rc=$?
  kill "$holder" 2> /dev/null; return $rc
}
if rustup target list --installed 2> /dev/null | grep -qx wasm32-unknown-unknown; then
  expect pass wasm32-busy-target wasm32_busy wasm32-busy-target
fi

# ---- guard.sh (a step's limit: wall seconds, or `cpu:N`: CPU seconds of its tree plus a no-progress stall) ----------
GUARD="$HERE/guard.sh"
expect pass guard-plain-ok "$GUARD" 30 true
expect fail guard-plain-timeout "$GUARD" 2 sleep 30
expect pass guard-cpu-ok "$GUARD" cpu:30 bash -c 'echo fine'
expect fail guard-cpu-exit-passes-through "$GUARD" cpu:30 bash -c 'exit 7'
expect fail guard-cpu-runaway env GUARD_POLL=1 "$GUARD" cpu:2 bash -c 'while :; do :; done'
expect fail guard-cpu-runaway-child env GUARD_POLL=1 "$GUARD" cpu:2 bash -c '(while :; do :; done) & wait'
expect fail guard-cpu-hang env GUARD_POLL=1 GUARD_STALL=4 "$GUARD" cpu:100 sleep 60
# stopped from outside (SIGSTOP) for longer than the stall: paused, not hung
expect pass guard-cpu-paused-not-hung env GUARD_POLL=1 GUARD_STALL=4 "$GUARD" cpu:100 bash -c 'sleep 1 & kill -STOP $!; sleep 9; kill -CONT $!; wait'
# slow but alive (a starved compile: little CPU, steady progress) is not a failure, however long its wall time
expect pass guard-cpu-slow-but-alive env GUARD_POLL=1 GUARD_STALL=4 "$GUARD" cpu:100 bash -c 'for i in 1 2 3 4 5 6 7 8; do sleep 1; for ((k=0; k<200000; k++)); do :; done; done'
# A check that compiles at load (det_maps, checks.sh): 1 CPU second of work on a core four busy loops share takes ~5 s of
# wall. A wall limit of 3 s ends it (the old form); guard.sh's CPU limit of 3 s lets it pass. Both run on that one core.
starved_cmd() {   # starved_cmd wall|guard LIMIT CMD…: CMD under four busy loops on CPU 0; the loops are stopped by their own PIDs
  local mode=$1 lim=$2 rc h1 h2 h3 h4; shift 2
  taskset -c 0 bash -c 'while :; do :; done' & h1=$!
  taskset -c 0 bash -c 'while :; do :; done' & h2=$!
  taskset -c 0 bash -c 'while :; do :; done' & h3=$!
  taskset -c 0 bash -c 'while :; do :; done' & h4=$!
  sleep 1
  if [ "$mode" = wall ]; then taskset -c 0 timeout "$lim" "$@"; rc=$?
  else taskset -c 0 env GUARD_POLL=1 "$GUARD" "$lim" "$@"; rc=$?; fi
  kill "$h1" "$h2" "$h3" "$h4" 2> /dev/null; wait "$h1" "$h2" "$h3" "$h4" 2> /dev/null
  return $rc
}
starved() {   # starved wall|guard: 1 CPU second of Python work under the four loops
  local w='import time; t = time.process_time()
while time.process_time() - t < 1: pass'
  starved_cmd "$1" "$([ "$1" = wall ] && echo 3 || echo cpu:3)" python3 -c "$w"
}
expect fail guard-starved-wall-limit-trips starved wall
expect pass guard-starved-cpu-limit-passes starved guard
# provenance (checks.sh, PROV_LIMIT): a Python scan of the source's tags that needs 0.2 CPU s. Under the four loops it gets a
# fifth of the core: ~1 s of wall. A wall limit of 0.5 s ends it (the old form of the step's 120 s limit, starved); the
# CPU limit of the step lets it pass, and the scan's own result is then checked by its exit status.
PROV_CASE_PY="$HERE/provenance.py"; PROV_CASE_REPO="$HERE/../.."
expect fail provenance-starved-wall-limit-trips starved_cmd wall 0.5 python3 "$PROV_CASE_PY" "$PROV_CASE_REPO"
expect pass provenance-starved-cpu-limit-passes starved_cmd guard cpu:60 python3 "$PROV_CASE_PY" "$PROV_CASE_REPO"

# The step selfcheck itself (checks.sh: SC_LIMIT): a nested checks.sh run inside selfcheck.sh on the same starved core. Its CPU
# work is a few seconds; a wall limit (the old form of the step: 1800 s) is the machine's load, not the work. The wall case
# runs a fixed CPU workload of known size (2 CPU s; the nested run's own speed varies with its generator reuse) under the four
# loops: it needs >= 10 s of wall there, a 4 s wall limit always trips. The CPU-limit twin runs the real nested selfcheck
# (the cheapest nested checks.sh run: no cargo, no game) and must pass.
SUB_SELF="$HERE/selfcheck.sh"
SUB_WORK='import time; t = time.process_time()
while time.process_time() - t < 2: pass'
expect fail selfcheck-starved-wall-limit-trips starved_cmd wall 4 python3 -c "$SUB_WORK"
expect pass selfcheck-starved-cpu-limit-passes starved_cmd guard cpu:300 "$SUB_SELF" "$O/starved-sub-cpu" checks-shots-n
# the guard counts the work of a nested guard.sh (its own session) too: a runaway inside the selfcheck's nested checks.sh
# step is a runaway of the selfcheck step (the old guard saw only its own session: the loop below ran ~70 s past a 2 s limit)
expect fail guard-cpu-nested-runaway env GUARD_POLL=1 "$GUARD" cpu:2 bash -c 'env GUARD_POLL=1 "$0" cpu:1000 bash -c "while :; do :; done"' "$GUARD"
# a nested step that works (CPU in its own session, no output) is alive for the outer guard
expect pass guard-cpu-nested-alive env GUARD_POLL=1 GUARD_STALL=4 "$GUARD" cpu:100 bash -c 'env GUARD_POLL=1 "$0" cpu:1000 bash -c "for i in 1 2 3 4 5 6 7 8; do sleep 1; for ((k=0; k<200000; k++)); do :; done; done"' "$GUARD"

# ---- cases of the maintainer's own release tools (selfcheck.d/*.sh, sourced here; not in public checkouts) -------
rel_cases=0
for f in "$HERE"/selfcheck.d/*.sh; do [ -f "$f" ] || continue; . "$f"; rel_cases=1; done
[ $rel_cases = 1 ] || echo "privacy scan: maintainer tool, not in this checkout"

# ---- the player's folders (ck_player_compare) -------------------------------------
# player CASE AFTER-LINE…: the compare of a two-entry listing against the same listing with the game log's line replaced.
player() {
  local c=$1; shift
  printf '/p/cache/a.nfc\tf\t10\t1.0\n/p/data/logs/game-20260101-100000.log\tf\t500\t2.0\n' > "$O/$c.before"
  { printf '/p/cache/a.nfc\tf\t10\t1.0\n'; printf '%b\n' "$@"; } > "$O/$c.after"
  ( . "$HERE/../lib/common.sh" && ck_player_compare "$O/$c.before" "$O/$c.after" )
}
expect pass player-own-log-grew player player-own-log-grew '/p/data/logs/game-20260101-100000.log\tf\t900\t3.0'
expect fail player-log-shrank player player-log-shrank '/p/data/logs/game-20260101-100000.log\tf\t100\t3.0'
expect fail player-new-log player player-new-log '/p/data/logs/game-20260101-100000.log\tf\t500\t2.0' '/p/data/logs/game-20260101-110000.log\tf\t5\t3.0'
expect fail player-log-gone player player-log-gone
expect fail player-other-file-grew player player-other-file-grew '/p/data/logs/game-20260101-100000.log\tf\t500\t2.0' '/p/data/options.txt\tf\t5\t3.0'

# A game or Studio that uses the player's folders is seen (ck_player_games, ck_player_watch); one with its own cache or
# data folder, or under a fake home (a test's portable-mode run), is not. The stand-in is a copy of sleep with the
# program's name; $2 is that name (default game).
player_game() {
  local n=${2:-game} d="$O/player-game-$1-${2:-game}" pid rc=0
  rm -rf "$d"; mkdir -p "$d"; cp "$(command -v sleep)" "$d/$n"
  case $1 in
    own-cache) NFSU2_CACHE_DIR="$d/cache" "$d/$n" 20 & pid=$! ;;
    own-data) env -u NFSU2_CACHE_DIR NFSU2_DATA_DIR="$d/data" "$d/$n" 20 & pid=$! ;;
    fake-home) env -u NFSU2_CACHE_DIR HOME="$d/home" "$d/$n" 20 & pid=$! ;;
    *) env -u NFSU2_CACHE_DIR "$d/$n" 20 & pid=$! ;;
  esac
  ( . "$HERE/../lib/common.sh"
    ck_player_watch "$d/seen.txt"; sleep 1
    for _ in 1 2 3 4 5 6 7 8; do grep -qxF "$d/$n" "$d/seen.txt" && break; sleep 0.5; done
    ck_player_watch_stop
    now=$(ck_player_games)
    grep -qxF "$d/$n" <<< "$now" && grep -qxF "$d/$n" "$d/seen.txt" ) || rc=1
  kill "$pid" 2>/dev/null; wait "$pid" 2>/dev/null
  return $rc
}
expect pass player-game-seen player_game players-folders
expect pass player-studio-seen player_game players-folders overbright-studio
expect fail player-game-with-own-cache-not-seen player_game own-cache
expect fail player-game-with-own-data-not-seen player_game own-data
expect fail player-game-under-a-fake-home-not-seen player_game fake-home
expect fail player-studio-with-own-data-not-seen player_game own-data overbright-studio

# ---- scope.py: the affected tests of a diff (docs/developing/checks.md "Affected tests") -----------------------------
# scope_case FILES… -- CHECK…: the scope of a diff that touches FILES (a line per file on stdin); passes when every CHECK
# (a grep -E pattern) matches the printed lines, a pattern starting with ! must match none.
scope_case() {
  local files=() pats=() out; while [ "${1:-}" != -- ]; do files+=("$1"); shift; done; shift
  out=$(printf '%s\n' "${files[@]}" | python3 -I "$HERE/scope.py" --repo "$REPO" --files -) || return 1
  for p in "$@"; do
    case $p in !*) grep -qE -- "${p#!}" <<< "$out" && { echo "unexpected: $p"; return 1; } ;;
      *) grep -qE -- "$p" <<< "$out" || { echo "missing: $p"; return 1; } ;; esac
  done
  return 0
}
# Studio only: its tests, the Studio checks; no game binary, no parity, and the line says so.
expect pass scope-studio-only scope_case crates/ob-studio/src/lib.rs crates/ob-studio-gui/src/editor/mod.rs -- \
  '^SCOPE_MODE=scoped' "^SCOPE_TEST='ob-studio ob-studio-gui'" '^SCOPE_SKIP=.*bin.*parity.images' '!^SCOPE_RUN=.*(bin|parity)' \
  "scope: ob-studio, ob-studio-gui \(affected\) - game binary checks .*skipped: no affected crate - parity skipped: no affected crate"
# The simulation: everything that reads it, up to the game and Studio; the parity runs.
expect pass scope-sim-reaches-game scope_case crates/ob-sim/src/drive.rs -- \
  '^SCOPE_MODE=scoped' '^SCOPE_TEST=.*nfsu2.*ob-sim' '^SCOPE_RUN=.*bin.*parity.sim' '!^SCOPE_TEST=.*ob-core'
# The bottom crate: everything.
# The cross-build gate (#704, #707): a change to the simulation or to the world crate selects the `crossbuild` part;
# a change that stays in Studio does not.
expect pass scope-sim-selects-crossbuild scope_case crates/ob-sim/src/drive.rs -- '^SCOPE_RUN=.*crossbuild' '!^SCOPE_SKIP=.*crossbuild'
expect pass scope-world-selects-crossbuild scope_case crates/ob-world/src/lib.rs -- '^SCOPE_RUN=.*crossbuild' '^SCOPE_TEST=.*ob-world'
expect pass scope-core-selects-crossbuild scope_case crates/ob-core/src/lib.rs -- '^SCOPE_RUN=.*crossbuild'
expect pass scope-studio-skips-crossbuild scope_case crates/ob-studio/src/lib.rs -- '^SCOPE_SKIP=.*crossbuild' '!^SCOPE_RUN=.*crossbuild'
expect pass scope-core-everything scope_case crates/ob-core/src/lib.rs -- '^SCOPE_TEST=.*nfsu2.*ob-core' '^SCOPE_RUN=.*bin.*parity.images.*parity.rate'
# The game library's own file: the game and what stands on it.
expect pass scope-game-src scope_case crates/ob-launcher/src/launcher/mod.rs -- '^SCOPE_TEST=.*nfsu2' '!^SCOPE_TEST=.*ob-sim' '^SCOPE_RUN=.*bin'
# Safety triggers: a lock file, a manifest, a build script, a shader, a fixture, a script, a doc, a file outside every crate.
expect pass scope-cargo-lock-all scope_case Cargo.lock crates/ob-studio/src/lib.rs -- '^SCOPE_MODE=all' 'scope: all \(Cargo.lock'
expect pass scope-manifest-all scope_case crates/ob-studio/Cargo.toml -- '^SCOPE_MODE=all'
expect pass scope-build-script-all scope_case crates/ob-sim/build.rs -- '^SCOPE_MODE=all'
expect pass scope-shader-all scope_case crates/ob-render/src/shaders/x.wgsl -- '^SCOPE_MODE=all'
expect pass scope-fixture-all scope_case tests/fixtures/a.bin -- '^SCOPE_MODE=all'
expect pass scope-checks-script-all scope_case scripts/checks/checks.sh crates/ob-studio/src/lib.rs -- '^SCOPE_MODE=all'
# Documentation no code reads (scope.py doc_kind): no affected crate, no build and no test (SCOPE_NONE); a page a test reads
# counts for the crates that name it; a data folder, a text file or a page named nowhere else stays "all".
expect pass scope-doc-unread-none scope_case docs/developing/checks.md ARCHITECTURE.md README.md -- '^SCOPE_MODE=scoped' '^SCOPE_NONE=1' "^SCOPE_TEST=''" "^SCOPE_RUN=''" 'scope: none \(only documentation'
expect pass scope-doc-read-by-test scope_case docs/modding/studio.md -- '^SCOPE_NONE=0' '^SCOPE_TEST=.*ob-studio-gui' '!^SCOPE_TEST=.*ob-sim'
expect pass scope-doc-image-none scope_case docs/screenshots/x.png docs/chase-240sx.png -- '^SCOPE_NONE=1'
expect pass scope-doc-with-code scope_case docs/developing/checks.md crates/ob-studio/src/lib.rs -- '^SCOPE_NONE=0' "^SCOPE_TEST='ob-studio ob-studio-gui'"
expect pass scope-doc-evidence-all scope_case docs/evidence/x/notes.md -- '^SCOPE_MODE=all'
expect pass scope-doc-text-file-all scope_case docs/playing/x.txt -- '^SCOPE_MODE=all'
expect pass scope-doc-with-script-all scope_case docs/developing/checks.md scripts/checks/gate.sh -- '^SCOPE_MODE=all'
expect pass scope-unknown-file-all scope_case somewhere/else.rs -- '^SCOPE_MODE=all'
expect pass scope-empty-diff-all scope_case -- '^SCOPE_MODE=all'
# CHECKS_SCOPE=all forces the full run, whatever the diff.
expect pass scope-env-forces-all env CHECKS_SCOPE=all bash -c "echo crates/ob-studio/src/lib.rs | python3 -I '$HERE/scope.py' --repo '$REPO' --files - | grep -q '^SCOPE_MODE=all'"
# A check that expects the wrong scope fails (the case itself is tested).
expect fail scope-wrong-expectation scope_case crates/ob-studio/src/lib.rs -- '^SCOPE_RUN=.*parity.images'

echo
if [ ${#BAD[@]} = 0 ]; then echo "SELFCHECK: PASS ($N cases)"; exit 0; fi
echo "SELFCHECK: FAIL (${#BAD[@]} of $N cases: ${BAD[*]})"; exit 1
