#!/bin/bash
# studio_media_shots.sh OUTDIR [STUDIO_BIN]: the Browser's Mod media chip (#96) as pictures at 960x600, 1280x720 and 2560x1080:
# the chip with a mod that has a sound that plays, a movie that plays and a sound the game would not use; the Add a file dialog
# with a good file; and the dialog with a bad file. Headless (`--shot`), through home_mask.sh, with the game folder in NFSU2_ROOT
# (the places are looked up in the game's own files). Each cell must exit 0, write a PNG of the asked size and say
# "studio layout: fits". The pictures are for looking at. Synthetic files only (make_fixtures.py's bars.ivf, a made tone).
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
O=${1:?usage: studio_media_shots.sh OUTDIR [STUDIO_BIN]}
SBIN=${2:-${CARGO_TARGET_DIR:-$ROOT/target}/release/overbright-studio}
: "${NFSU2_ROOT:?NFSU2_ROOT: the game folder}"
[ -x "$SBIN" ] || { echo "no Studio binary $SBIN" >&2; exit 2; }
mkdir -p "$O"; O=$(cd "$O" && pwd)
M=$O/maps/shots
mkdir -p "$M/audio/sounds/FE/FE_MB" "$M/movies"
printf 'overbright-map 1\nname = Studio shots\n' > "$M/map.obmap"
python3 -I - "$M" "$O" "$ROOT" <<'P'
import math, struct, sys, shutil
m, o, root = sys.argv[1:4]
n = 22050
with open(m + "/audio/sounds/FE/FE_MB/3.wav", "wb") as f:
    d = b"".join(struct.pack("<h", int(8000 * math.sin(i * 0.12))) for i in range(n))
    f.write(b"RIFF" + struct.pack("<I", 36 + len(d)) + b"WAVEfmt " + struct.pack("<IHHIIHH", 16, 1, 1, 22050, 44100, 2, 16) + b"data" + struct.pack("<I", len(d)) + d)
open(m + "/audio/sounds/FE/FE_MB/4.ogg", "wb").write(b"OggS this is not a sound")
shutil.copy(root + "/crates/ob-assets/tests/media/bars.ivf", m + "/movies/ealogo.ivf")
shutil.copy(o + "/maps/shots/audio/sounds/FE/FE_MB/3.wav", o + "/good.wav")
open(o + "/bad.wav", "wb").write(b"RIFF....WAVEjunk")
P
fail=0
cell() {  # name size args...
  local name=$1 size=$2; shift 2
  local d=$O/cells/$name; mkdir -p "$d"
  "$ROOT/scripts/checks/home_mask.sh" run "$O/mask-$name" env -u DISPLAY -u WAYLAND_DISPLAY XDG_DATA_HOME="$d/data" XDG_CACHE_HOME="$d/xcache" \
    timeout 600 "$SBIN" --shot "$d/shot.png" --size "$size" --maps "$O/maps" --mod shots --workspace browser "$@" > "$d/shot.log" 2>&1
  local rc=$?
  "$ROOT/scripts/checks/home_mask.sh" verify "$O/mask-$name" | grep -q WRITTEN && { echo "FAIL $name wrote into the player's folders"; fail=1; }
  if [ $rc = 0 ] && grep -q "studio layout: fits" "$d/shot.log" && [ -s "$d/shot.png" ]; then echo "PASS $name $size"; else echo "FAIL $name $size (see $d/shot.log)"; fail=1; fi
}
for size in 960x600 1280x720 2560x1080; do
  cell "chip-$size" "$size" --kind media
  cell "dialog-good-$size" "$size" --kind media --media-add "$O/good.wav" --media-kind sound --media-place FE/FE_MB,3
  cell "dialog-bad-$size" "$size" --kind media --media-add "$O/bad.wav" --media-kind sound --media-place FE/FE_MB,3
done
[ $fail = 0 ] && echo "studio_media_shots: all passed" || echo "studio_media_shots: FAILED"
exit $fail
