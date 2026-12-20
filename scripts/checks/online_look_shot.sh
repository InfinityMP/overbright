#!/bin/bash
# A tuned car as another player's game draws it (#791): the free-roam shot `online_look` with the player's tuned car
# and a second car beside it, made three ways, then compared as images.
#
#   online_look_shot.sh GAME OUTDIR      (GAME: a dev-harness build; NFSU2_ROOT: the player's game files)
#
#   wire    the look as the sender encodes it, through the protocol's encoder and decoder, checked against this
#           game's part table, built and drawn by the remote-car path (what the other player's game does)
#   direct  the same fit built locally by `Car::load_tuned` and put in place of that model (the local build)
#   stock   no look: the stock car (the control: the comparison must be able to tell)
#
# Expected: wire and direct are the same picture (0 differing pixels), wire and stock differ clearly. Needs
# ImageMagick's `compare`. Last line: "ONLINE_LOOK_SHOT: PASS|FAIL (…)".
set -u -o pipefail
GAME=${1:?usage: online_look_shot.sh GAME OUTDIR}
O=${2:?usage: online_look_shot.sh GAME OUTDIR}
: "${NFSU2_ROOT:?set NFSU2_ROOT to the game folder}"
: "${NFSU2_CACHE_DIR:?NFSU2_CACHE_DIR: a cache folder of your own}"
command -v compare > /dev/null || { echo "ONLINE_LOOK_SHOT: FAIL (no ImageMagick compare)"; exit 2; }
mkdir -p "$O"; O=$(cd "$O" && pwd)
for how in wire direct stock; do
  rm -rf "$O/data-$how"; mkdir -p "$O/data-$how"
  env -u DISPLAY -u WAYLAND_DISPLAY -u XDG_SESSION_TYPE NFSU2_SHOT_DATA="$O/data-$how" NFSU2_HEADLESS_ONLY=1 \
    NFSU2_SHOT_CLOCK=0 NFSU2_LOOK_AS=$how timeout 900 "$GAME" --shot online_look "$O/look-$how.png" > "$O/look-$how.log" 2>&1
  echo "shot $how rc=$?"
done
diff_px() { compare -metric AE "$1" "$2" null: 2>&1 | grep -oE '^[0-9]+' | head -1; }
[ -s "$O/look-wire.png" ] && [ -s "$O/look-direct.png" ] && [ -s "$O/look-stock.png" ] \
  || { echo "ONLINE_LOOK_SHOT: FAIL (a shot did not write its picture; see $O/look-*.log)"; exit 1; }
WD=$(diff_px "$O/look-wire.png" "$O/look-direct.png"); WS=$(diff_px "$O/look-wire.png" "$O/look-stock.png")
echo "wire vs direct: ${WD:-?} differing pixels; wire vs stock: ${WS:-?} differing pixels"
if [ "${WD:-1}" = 0 ] && [ "${WS:-0}" -gt 300 ]; then
  echo "ONLINE_LOOK_SHOT: PASS (wire = direct, stock differs by $WS pixels)"
else
  echo "ONLINE_LOOK_SHOT: FAIL (wire vs direct $WD, wire vs stock $WS)"; exit 1
fi
