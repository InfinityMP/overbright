#!/bin/bash
# pack_media_e2e.sh: the real game plays a replacement movie and the player's own song, and plays the original ones
# when neither is set up (#96). Needs a dev-harness game build, the game files (NFSU2_ROOT) and python3.
#
#   pack_media_e2e.sh OUTDIR [GAME_BIN]     GAME_BIN defaults to $CARGO_TARGET_DIR/release/game
#
# Everything runs through home_mask.sh with the mod folder, the music folder and the options in OUTDIR/data (given to the
# game as XDG_DATA_HOME inside the mask), the audio on the offline mixer (NFSU2_AUDIO_WAV: nothing reaches a speaker).
# Movie: `--shot boot_intro` (the boot's FMVOpening through the game's movie screen) with no pack, and with a pack whose
# movies/FMVOpening.vp6 is the game's IndustEast.vp6 (the frame must differ from the original intro's: look at
# intro-pack.png), and one whose file is the original FMVOpening copy (the frame must equal the no-pack one). Music: `--shot music_main` 12 s with `enh.own_music 1` and a 440 Hz test
# song in the music folder against the same shot with the option off (and with it off and the folder empty): the song
# is in the first capture only (440 Hz holds half the power there, none without); the two native captures are
# byte-identical. Prints PASS/FAIL lines, exits 1 on a failure.
set -u
OUT=${1:?usage: pack_media_e2e.sh OUTDIR [GAME_BIN]}
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
GAME=${2:-${CARGO_TARGET_DIR:-$ROOT/target}/release/game}
: "${NFSU2_ROOT:?NFSU2_ROOT: the game folder}"
[ -x "$GAME" ] || { echo "no game binary $GAME" >&2; exit 2; }
mkdir -p "$OUT"; OUT=$(cd "$OUT" && pwd)
fail=0
ok() { echo "PASS $*"; }
bad() { echo "FAIL $*"; fail=1; }

DATA=$OUT/data/overbright
rm -rf "$OUT/data" "$OUT/mask-"* 2>/dev/null
mkdir -p "$DATA/mods/movie-test/movies" "$OUT/music-off"

# The pack: FMVOpening replaced by another of the game's movies, so the frame is recognisable.
MD=$(ls -d "$NFSU2_ROOT"/MOVIES "$NFSU2_ROOT"/movies 2>/dev/null | head -1)
[ -f "$MD/IndustEast.vp6" ] && [ -f "$MD/FMVOpening.vp6" ] || { echo "IndustEast.vp6 / FMVOpening.vp6 not in the game's MOVIES folder" >&2; exit 2; }
# movie-test: FMVOpening replaced by the neighbourhood flyby; movie-same: by a copy of the original intro itself.
pack() {  # id source
  mkdir -p "$DATA/mods/$1/movies"; cp "$2" "$DATA/mods/$1/movies/FMVOpening.vp6"
  cat > "$DATA/mods/$1/pack.toml" <<T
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
pack movie-test "$MD/IndustEast.vp6"
pack movie-same "$MD/FMVOpening.vp6"

# A 440 Hz stereo test song, 20 s at 44.1 kHz (so the decoder resamples to the mixer's rate), amplitude 0.5.
python3 -I - "$OUT/song.wav" <<'P'
import math, struct, sys, wave
w = wave.open(sys.argv[1], "wb"); w.setnchannels(2); w.setsampwidth(2); w.setframerate(44100)
w.writeframes(b"".join(struct.pack("<hh", s, s) for s in (int(16384 * math.sin(2 * math.pi * 440 * i / 44100)) for i in range(44100 * 20))))
w.close()
P

# run NAME LOGFILE ENV... -- ARGS...: the game under the mask, the data home inside it.
export NFSU2_SHOT_DATA="$OUT/data"
run() {
  local name=$1 log=$2; shift 2
  local envs=()
  while [ "$1" != -- ]; do envs+=("$1"); shift; done; shift
  "$ROOT/scripts/checks/home_mask.sh" run "$OUT/mask-$name" env XDG_DATA_HOME="$OUT/data" XDG_CACHE_HOME="$OUT/cache" \
    RUST_LOG=info "${envs[@]}" nice -n 10 timeout 300 "$GAME" "$@" > "$log" 2>&1
  local rc=$?
  "$ROOT/scripts/checks/home_mask.sh" verify "$OUT/mask-$name" | grep -q WRITTEN && { bad "$name wrote into the player's folders"; }
  return $rc
}

# --- movie ---
run intro-native "$OUT/intro-native.log" BOOT_AT=3 -- --shot boot_intro "$OUT/intro-native.png"
run intro-same "$OUT/intro-same.log" BOOT_AT=3 NFSU2_TRY_PACK=movie-same -- --shot boot_intro "$OUT/intro-same.png"
run intro-pack "$OUT/intro-pack.log" BOOT_AT=3 NFSU2_TRY_PACK=movie-test -- --shot boot_intro "$OUT/intro-pack.png"
h() { sha256sum "$1" | cut -d' ' -f1; }
[ -s "$OUT/intro-native.png" ] && [ -s "$OUT/intro-pack.png" ] || bad "movie shots missing"
grep -q "movie FMVOpening: replaced by .* from mod pack movie-test" "$OUT/intro-pack.log" && ok "log names the pack's movie" || bad "no 'replaced by' line"
! grep -q "replaced by" "$OUT/intro-native.log" && ok "no pack: the log has no replacement" || bad "replacement without a pack"
[ "$(h "$OUT/intro-same.png")" = "$(h "$OUT/intro-native.png")" ] && ok "a pack movie that is the original's own file draws the same frame as no pack" || bad "pack path changes the frame"
grep -q "replaced by .* from mod pack movie-same" "$OUT/intro-same.log" && ok "...and was played from the pack" || bad "movie-same not played from the pack"
[ "$(h "$OUT/intro-pack.png")" != "$(h "$OUT/intro-native.png")" ] && ok "pack frame != original intro frame" || bad "pack frame equals the original's"

# --- music ---
# The folders: a song folder for the run with the option on; the run with it off sees the same folder.
mkdir -p "$DATA/music"; cp "$OUT/song.wav" "$DATA/music/song.wav"
run music-on "$OUT/music-on.log" NFSU2_AUDIO_WAV="$OUT/music-on.wav" NFSU2_SHOT_ENH="enh.own_music 1" NFSU2_SHOT_MS=12000 -- --shot music_main "$OUT/music-on.png"
run music-off "$OUT/music-off.log" NFSU2_AUDIO_WAV="$OUT/music-off.wav" NFSU2_SHOT_MS=12000 -- --shot music_main "$OUT/music-off.png"
rm -rf "$DATA/music"
run music-none "$OUT/music-none.log" NFSU2_AUDIO_WAV="$OUT/music-none.wav" NFSU2_SHOT_MS=12000 -- --shot music_main "$OUT/music-none.png"
[ "$(h "$OUT/music-off.wav")" = "$(h "$OUT/music-none.wav")" ] && ok "native audio identical with and without a music folder (option off)" || bad "option off: the music folder changed the audio"
python3 -I - "$OUT/music-on.wav" "$OUT/music-off.wav" <<'P' && ok "own song decoded and mixed" || bad "own song not in the capture"
import math, struct, sys, wave
def read(p):
    w = wave.open(p); n = w.getnframes(); ch = w.getnchannels(); rate = w.getframerate()
    d = struct.unpack("<%dh" % (n * ch), w.readframes(n)); return d[0::ch], rate
def goertzel(x, rate, f):
    c = 2 * math.cos(2 * math.pi * f / rate); a = b = 0.0
    for s in x: a, b = s + c * a - b, a
    return (a * a + b * b - c * a * b) / len(x) ** 2
def rms(x): return math.sqrt(sum(s * s for s in x) / max(1, len(x)))
on, r1 = read(sys.argv[1]); off, r2 = read(sys.argv[2])
print("capture rate", r1, "samples", len(on), len(off))
seg = lambda x, r: x[int(4 * r):int(10 * r)]
a, b = seg(on, r1), seg(off, r2)
tone = lambda x, r: goertzel(x, r, 440) / max(1e-9, rms(x) ** 2)
print("440 Hz share of power: on %.4f  off %.6f; rms on %.0f off %.0f" % (tone(a, r1), tone(b, r2), rms(a), rms(b)))
print("tone amplitude in capture %.0f (source peak 16384)" % math.sqrt(4 * goertzel(a, r1, 440)))
sys.exit(0 if tone(a, r1) > 0.3 and tone(b, r2) < 0.01 else 1)
P
grep -i "own song\|own music\|music:" "$OUT/music-on.log" | head -5
[ $fail = 0 ] && echo "pack_media_e2e: all passed" || echo "pack_media_e2e: FAILED"
exit $fail
