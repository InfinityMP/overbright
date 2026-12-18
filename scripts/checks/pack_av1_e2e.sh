#!/bin/bash
# pack_av1_e2e.sh: the real game plays a pack's AV1 movie (#96): frame-accurate shots at 1280x720, 2560x1080 and 5120x1440
# (and the other shapes), the movie's sound captured as a wav, the original's intro unchanged with the pack off, and a broken
# file falling back to the original. Needs a dev-harness game build, the game files (NFSU2_ROOT), ffmpeg with libsvtav1 and
# libopus, python3 with numpy.
#
#   pack_av1_e2e.sh OUTDIR [GAME_BIN]     GAME_BIN defaults to $CARGO_TARGET_DIR/release/game
#
# The movies are made here from synthetic pictures (crates/ob-assets/tests/media/make_big.py): each frame shows its own number
# as 16 black/white blocks, so av1_shot_check.py reads from the screenshot which frame the game drew. `--shot boot_intro` with
# BOOT_AT=<s> puts the boot's FMVOpening on the movie screen at that moment (the shot waits for the decoder, so the frame is
# the one due). Everything runs through home_mask.sh with the mod folder and options in OUTDIR/data (XDG_DATA_HOME inside the
# mask), the audio on the offline mixer (NFSU2_AUDIO_WAV: nothing reaches a speaker). Prints PASS/FAIL lines, exits 1 on a failure.
set -u
OUT=${1:?usage: pack_av1_e2e.sh OUTDIR [GAME_BIN]}
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
GAME=${2:-${CARGO_TARGET_DIR:-$ROOT/target}/release/game}
: "${NFSU2_ROOT:?NFSU2_ROOT: the game folder}"
[ -x "$GAME" ] || { echo "no game binary $GAME" >&2; exit 2; }
mkdir -p "$OUT"; OUT=$(cd "$OUT" && pwd)
fail=0
ok() { echo "PASS $*"; }
bad() { echo "FAIL $*"; fail=1; }

DATA=$OUT/data/overbright
mkdir -p "$DATA/mods" "$OUT/media"
[ -f "$OUT/media/coded_1280x720.webm" ] || python3 -I "$ROOT/crates/ob-assets/tests/media/make_big.py" "$OUT/media" > "$OUT/make_big.log" 2>&1 || { echo "make_big.py failed, see $OUT/make_big.log" >&2; exit 2; }

pack() {  # id movie-file ending
  local d=$DATA/mods/$1
  mkdir -p "$d/movies"
  cp "$2" "$d/movies/FMVOpening.$3"
  cat > "$d/pack.toml" <<T
format = 2
kind = "mod"
id = "$1"
name = "$1"
version = "1.0.0"
authors = ["Test"]
licence = "CC0-1.0"
overbright = ">=0.1"
origin = "own-work"
share = "local-only"
contents = ["movies"]
T
}

export NFSU2_SHOT_DATA="$OUT/data"
run() {  # name logfile ENV... -- ARGS...
  local name=$1 log=$2; shift 2
  local envs=()
  while [ "$1" != -- ]; do envs+=("$1"); shift; done; shift
  "$ROOT/scripts/checks/home_mask.sh" run "$OUT/mask-$name" env XDG_DATA_HOME="$OUT/data" XDG_CACHE_HOME="$OUT/cache" \
    RUST_LOG=info "${envs[@]}" nice -n 10 timeout 600 "$GAME" "$@" > "$log" 2>&1
  local rc=$?
  "$ROOT/scripts/checks/home_mask.sh" verify "$OUT/mask-$name" | grep -q WRITTEN && { bad "$name wrote into the player's folders"; }
  return $rc
}

# --- the original, no pack ---
run native "$OUT/native.log" BOOT_AT=3 -- --shot boot_intro "$OUT/native.png"
run native2 "$OUT/native2.log" BOOT_AT=3 -- --shot boot_intro "$OUT/native2.png"
h() { sha256sum "$1" | cut -d' ' -f1; }
[ -s "$OUT/native.png" ] && [ "$(h "$OUT/native.png")" = "$(h "$OUT/native2.png")" ] && ok "no pack: the original intro frame is the same on two runs ($(h "$OUT/native.png" | cut -c1-12))" || bad "no pack: intro frames differ"
! grep -q "replaced by" "$OUT/native.log" && ok "no pack: no replacement in the log" || bad "replacement without a pack"

# --- shots: movie size = window size, and other shapes in the same windows ---
shot() {  # movie-size window-size frame-time frame-index
  local m=$1 w=$2 at=$3 want=$4
  local id="av1-$m-in-$w"
  pack "$id" "$OUT/media/coded_$m.webm" webm
  run "$id" "$OUT/$id.log" BOOT_AT="$at" NFSU2_TRY_PACK="$id" NFSU2_SHOT_SIZE="$w" -- --shot boot_intro "$OUT/$id.png"
  grep -q "movie FMVOpening: replaced by .* from mod pack $id" "$OUT/$id.log" && ok "$id: log names the pack's movie" || bad "$id: no 'replaced by' line"
  python3 -I "$ROOT/scripts/checks/av1_shot_check.py" "$OUT/$id.png" "$m" "$want" && ok "$id" || bad "$id: wrong frame or shape"
}
# frame k shows from k/25 s: 0.85 s is frame 21, 1.21 s frame 30 (the movies have 50 frames).
shot 1280x720 1280x720 0.85 21
shot 2560x1080 2560x1080 0.85 21
shot 5120x1440 5120x1440 0.85 21
shot 1280x720 2560x1080 1.21 30
shot 1920x1080 1280x960 0.05 1
shot 1080x1080 1280x720 1.02 25
shot 640x480 1920x1080 1.98 49

# --- sound: the movie's 440 Hz soundtrack on the offline mixer, with the game ticking at 30, 60, 120 and 200 frames a second ---
pack av1-sound "$OUT/media/coded_1280x720.webm" webm
for fps in 30 60 120 200; do
  run "sound-$fps" "$OUT/sound-$fps.log" NFSU2_FLOW_DATA="$OUT/data" NFSU2_RATE="$fps" NFSU2_TRY_PACK=av1-sound NFSU2_AUDIO_WAV="$OUT/sound-$fps.wav" NFSU2_FLOW_MOVIE_TICKS=130 -- --flow movie
  grep -q "movie: 1280x720 AV1" "$OUT/sound-$fps.log" && ok "sound-$fps: the pack's AV1 movie opened" || bad "sound-$fps: movie not opened (see sound-$fps.log)"
done
python3 -I - "$OUT" <<'P' && ok "the soundtrack is the same at 30, 60, 120 and 200 fps" || bad "soundtrack differs between frame rates"
import math, struct, sys, wave
out = sys.argv[1]
def read(p):
    w = wave.open(p); n = w.getnframes(); ch = w.getnchannels(); rate = w.getframerate()
    d = struct.unpack("<%dh" % (n * ch), w.readframes(n)); return d[0::ch], rate
def goertzel(x, rate, f):
    c = 2 * math.cos(2 * math.pi * f / rate); a = b = 0.0
    for s in x: a, b = s + c * a - b, a
    return (a * a + b * b - c * a * b) / len(x) ** 2
def rms(x): return math.sqrt(sum(s * s for s in x) / max(1, len(x)))
rows = []
for fps in (30, 60, 120, 200):
    x, r = read("%s/sound-%d.wav" % (out, fps))
    on = next((i for i, s in enumerate(x) if abs(s) > 300), None)
    seg = x[int(0.3 * r):int(1.7 * r)]
    tone = goertzel(seg, r, 440) / max(1e-9, rms(seg) ** 2)
    # the sound's length: the last sample above the noise floor
    end = max((i for i, s in enumerate(x) if abs(s) > 300), default=0)
    rows.append((fps, r, on / r if on is not None else -1, end / r, tone, rms(seg)))
    print("fps %3d: rate %d, sound from %.3f s to %.3f s, 440 Hz share %.3f, rms %.0f" % ((fps,) + rows[-1][1:]))
ok = all(t > 0.4 and s >= 0 for _, _, s, _, t, _ in rows)
ref = rows[0]
for r in rows[1:]:
    ok &= abs(r[2] - ref[2]) < 0.02 and abs(r[3] - ref[3]) < 0.03 and abs(r[5] - ref[5]) < 0.03 * ref[5]
sys.exit(0 if ok else 1)
P

# --- a broken file falls back to the original, with a log line ---
head -c 20000 "$OUT/media/coded_1280x720.webm" > "$OUT/broken.webm"
pack av1-broken "$OUT/broken.webm" webm
run broken "$OUT/broken.log" BOOT_AT=3 NFSU2_TRY_PACK=av1-broken -- --shot boot_intro "$OUT/broken.png"
grep -q "cannot be played" "$OUT/broken.log" && ok "broken file: the log says it cannot be played" || bad "broken file: no log line"
[ "$(h "$OUT/broken.png")" = "$(h "$OUT/native.png")" ] && ok "broken file: the original intro plays (same frame as no pack)" || bad "broken file: not the original frame"

# --- a movie that stops in the middle: the decoder hangs or dies after 10 packets (a dev-harness aid), the original plays ---
pack av1-stops "$OUT/media/coded_1280x720.webm" webm
for how in hang die; do
  run "stops-$how" "$OUT/stops-$how.log" NFSU2_FLOW_DATA="$OUT/data" NFSU2_TRY_PACK=av1-stops NFSU2_DEV_MOVIE_FAULT="$how:10" NFSU2_DEV_MOVIE_STALL_MS=400 \
    NFSU2_FLOW_MOVIE_LOCKSTEP=0 NFSU2_FLOW_MOVIE_UNTIL_FALLBACK=1 NFSU2_FLOW_MOVIE_TICKS=20000 -- --flow movie
  grep -q "movie: 1280x720 AV1" "$OUT/stops-$how.log" && ok "stops-$how: the pack's AV1 movie opened" || bad "stops-$how: not opened"
  grep -q "the mod pack's movie cannot be played (.*); the original movie plays" "$OUT/stops-$how.log" && ok "stops-$how: the log says it cannot be played and the original plays" || bad "stops-$how: no fallback line"
  grep -q "movie-end: EA, fell back true, finished false" "$OUT/stops-$how.log" && ok "stops-$how: the original (EA) movie is playing at the end" || bad "stops-$how: the original is not playing"
done
grep -q "stopped answering" "$OUT/stops-hang.log" && ok "stops-hang: the reason is the decoder that stopped answering" || bad "stops-hang: wrong reason"
# a decoder that never gives a first picture: Enter skips the movie long before the stall limit (the default ten seconds)
t0=$(date +%s)
run skip "$OUT/skip.log" NFSU2_FLOW_DATA="$OUT/data" NFSU2_TRY_PACK=av1-stops NFSU2_DEV_MOVIE_FAULT=hang:0 NFSU2_FLOW_MOVIE_LOCKSTEP=0 NFSU2_FLOW_MOVIE_SKIP=1 -- --flow movie
t1=$(date +%s)
grep -q "movie-end: left the movie screen\|movie-end: .*finished true" "$OUT/skip.log" && ok "skip: Enter left the movie while its decoder never answered ($((t1 - t0)) s of wall time in all)" || bad "skip: still on the movie (see skip.log)"

[ $fail = 0 ] && echo "pack_av1_e2e: all passed" || echo "pack_av1_e2e: FAILED"
exit $fail
