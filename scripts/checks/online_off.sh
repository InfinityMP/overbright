#!/bin/bash
# The online-off check (#746, docs/developing/checks.md "Online off"): with online play off (the default) the game is
# exactly the original's on the network and on the two tabs that belong to it. Every later online slice runs this.
#
#   online_off.sh OUTDIR GAME [BASE_GAME]
#
# GAME is the tree under test (a dev-harness game), BASE_GAME master's (the gate builds both: gate.sh passes its a/ and
# b/ builds; checks.sh passes the one it built and no base). For the shots `explore`, `lan`, `lan_list` and `online`
# (the game's play, the LAN tab searching and finished, and the Online tab) each game runs under the socket tracer
# (socktrace.py: a seccomp user notification on socket and socketpair, no strace, no ptrace, no root needed):
#   - online off: zero socket calls, and the traced game ran to its end;
#   - the tracer is not blind: a planted socket and a planted socketpair are seen, and the game with online ON (a host
#     under the developer harness's online flow, on its default ports in a network namespace of its own) shows a
#     network socket (domain 2 or 10);
#   - with a BASE_GAME: the same on it, and each shot is byte for byte the base's picture (the clock pinned at 0, one
#     data folder and one asset cache per side, the player's folders masked and verified untouched).
# The Online tab's own run (`--flow server-world` with OB_SW_OFF=1, #775): the same tracer on the keyed walk into the Online tab: the
# original's EA login follows "Initializing network ...", no Servers screen or Online Main Menu opens, the world's entry has
# nothing to go to, and no socket opens.
# A failing line names its file under OUTDIR. Result lines: OUTDIR/online_off.txt; the last one is
# "online_off: PASS" or "online_off: FAIL". Exit 0 only on PASS. Nothing is skipped: a missing tracer is a FAIL.
#
# Environment: NFSU2_ROOT (required), ONLINE_OFF_KEEP_CACHE (keep the runs' asset caches), TRACE_TIMEOUT (seconds per traced run, default 300), ONLINE_OFF_SHOTS (the shots).
set -u -o pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
O=${1:?usage: online_off.sh OUTDIR GAME [BASE_GAME]}; GAME=${2:?usage: online_off.sh OUTDIR GAME [BASE_GAME]}; BASE=${3:-}
[ -n "${NFSU2_ROOT:-}" ] || { echo "online_off: NFSU2_ROOT is not set" >&2; exit 2; }
mkdir -p "$O"; O=$(cd "$O" && pwd)
OUT=$O/online_off.txt; : > "$OUT"
SHOTS=${ONLINE_OFF_SHOTS:-explore lan lan_list online}
WHY=()
say() { echo "$*" | tee -a "$OUT"; }
T0=$(date +%s)
python3 -c "import socket; socket.send_fds" > /dev/null 2>&1 || WHY+=("python3 (3.9 or newer) is not installed: the trace cannot run")
[ -x "$GAME" ] || WHY+=("no game to test: $GAME")
[ -z "$BASE" ] || [ -x "$BASE" ] || WHY+=("no base game: $BASE")
finish() {
  local s=$(( $(date +%s) - T0 ))
  # The runs' own asset caches (hundreds of MB each) are scratch of this check; the pictures and traces stay.
  [ -n "${ONLINE_OFF_KEEP_CACHE:-}" ] || rm -rf "$O/branch/cache" "$O/base/cache" "$O/cache-on" "$O/tab/cache"
  if [ ${#WHY[@]} = 0 ]; then say "online_off: PASS (${s} s)"; exit 0; fi
  say "online_off: FAIL (${s} s): $(IFS=';'; echo "${WHY[*]}")"; exit 1
}
[ ${#WHY[@]} = 0 ] || finish
cp "$HERE/socktrace.py" "$O/socktrace.py"
TMO=${TRACE_TIMEOUT:-300}
# trace OUTFILE CMD…: the command under the tracer; the count of its socket calls.
trace() { local out=$1; shift; timeout "$TMO" python3 "$O/socktrace.py" "$@" > "$out" 2>&1; grep -c '^SOCKETCALL' "$out"; }
GENV=(NFSU2_ROOT="$NFSU2_ROOT" NFSU2_HEADLESS_ONLY=1 NFSU2_AUDIO_HOST=none NFSU2_SHOT_CLOCK=0 RUST_LOG=info)
mkdir -p "$O/xdg"; chmod 700 "$O/xdg"

# The witnesses: the tracer sees a planted socket, a planted socketpair, and the game with online on.
p1=$(trace "$O/planted-socket.txt" python3 -c 'import socket; socket.socket(socket.AF_INET, socket.SOCK_DGRAM)')
[ "$p1" -ge 1 ] || WHY+=("the tracer did not see a planted socket ($O/planted-socket.txt)")
p2=$(trace "$O/planted-pair.txt" python3 -c 'import socket; socket.socketpair()')
[ "$p2" -ge 1 ] || WHY+=("the tracer did not see a planted socketpair ($O/planted-pair.txt)")
env -u DISPLAY -u WAYLAND_DISPLAY -u XDG_SESSION_TYPE XDG_RUNTIME_DIR="$O/xdg" "${GENV[@]}" NFSU2_CACHE_DIR="$O/cache-on" \
  OVERBRIGHT_ONLINE_NAME=Host OVERBRIGHT_ONLINE_HOST="$O/host.id" OVERBRIGHT_ONLINE_ADVERTISE=127.0.0.1 \
  OVERBRIGHT_ONLINE_PORT=27020 OB_ONLINE_TIMEOUT=6 HOME_MASK_NET=private \
  timeout "$TMO" "$HERE/home_mask.sh" run "$O/mask-on" python3 "$O/socktrace.py" "$GAME" --flow online > "$O/on.txt" 2>&1
won=$(grep -c '^SOCKETCALL socket domain=\(2\|10\)$' "$O/on.txt")
[ "$won" -ge 1 ] || WHY+=("the game with online on showed no network socket: the tracer cannot see the game ($O/on.txt)")

# side NAME GAME: the shots under the tracer; sets SIDE_CALLS.
side() {
  local n=$1 g=$2 s c total=0
  mkdir -p "$O/$n"
  for s in $SHOTS; do
    c=$(env -u DISPLAY -u WAYLAND_DISPLAY -u XDG_SESSION_TYPE XDG_RUNTIME_DIR="$O/xdg" "${GENV[@]}" NFSU2_CACHE_DIR="$O/$n/cache" \
      timeout "$TMO" "$HERE/home_mask.sh" run "$O/$n/mask-$s" \
      bash -c 'exec python3 "$1" "$2" --shot "$3" "$4" > "$5" 2>&1' _ "$O/socktrace.py" "$g" "$s" "$O/$n/$s.png" "$O/$n/$s.txt"; \
      grep -c '^SOCKETCALL' "$O/$n/$s.txt")
    total=$((total + c))
    grep -qx 'SOCKTRACE: exited normally' "$O/$n/$s.txt" || WHY+=("$n: the traced game did not run to its end for $s ($O/$n/$s.txt)")
    [ -s "$O/$n/$s.png" ] || WHY+=("$n: no picture for $s ($O/$n/$s.txt)")
    [ "$c" = 0 ] || WHY+=("$n: online off made $c socket call(s) for $s: $(grep -m3 '^SOCKETCALL' "$O/$n/$s.txt" | tr '\n' ' ')")
    "$HERE/home_mask.sh" verify "$O/$n/mask-$s" > "$O/$n/mask-$s-verify.txt" 2>&1 || WHY+=("$n: the game wrote into the player's folders for $s")
  done
  SIDE_CALLS=$total
}
side branch "$GAME"; say "online_off: branch: $SIDE_CALLS socket calls over the shots: $SHOTS"
if [ -n "$BASE" ]; then
  side base "$BASE"; say "online_off: base: $SIDE_CALLS socket calls over the shots: $SHOTS"
  for s in $SHOTS; do
    if cmp -s "$O/branch/$s.png" "$O/base/$s.png"; then say "online_off: shot $s equals the base's ($(md5sum < "$O/branch/$s.png" | cut -c1-12))"
    else WHY+=("shot $s differs from the base's ($O/branch/$s.png, $O/base/$s.png)"); fi
  done
else
  say "online_off: no base game given: shots not compared (the gate compares them against master)"
fi
# The Online tab keyed as a player keys it, online off (#775): no socket, and the report says the tab is the original's.
mkdir -p "$O/tab"
ct=$(env -u DISPLAY -u WAYLAND_DISPLAY -u XDG_SESSION_TYPE XDG_RUNTIME_DIR="$O/xdg" "${GENV[@]}" NFSU2_CACHE_DIR="$O/tab/cache" \
  OB_SW_OFF=1 OB_SW_REPORT="$O/tab/report.txt" OB_SW_TIMEOUT=120 timeout "$TMO" "$HERE/home_mask.sh" run "$O/tab/mask" \
  bash -c 'exec python3 "$1" "$2" --flow server-world > "$3" 2>&1' _ "$O/socktrace.py" "$GAME" "$O/tab/trace.txt"; \
  grep -c '^SOCKETCALL' "$O/tab/trace.txt")
grep -qx 'SOCKTRACE: exited normally' "$O/tab/trace.txt" || WHY+=("the traced Online tab run did not run to its end ($O/tab/trace.txt)")
[ "$ct" = 0 ] || WHY+=("online off made $ct socket call(s) in the Online tab: $(grep -m3 '^SOCKETCALL' "$O/tab/trace.txt" | tr '\n' ' ')")
for kv in ea_login=1 servers_screen=0 servers_screen_after_keys=0 world_entry_dialog=1 net=0 done=1; do
  grep -qx "$kv" "$O/tab/report.txt" 2> /dev/null || WHY+=("the Online tab report lacks $kv ($O/tab/report.txt)")
done
"$HERE/home_mask.sh" verify "$O/tab/mask" > "$O/tab/mask-verify.txt" 2>&1 || WHY+=("the Online tab run wrote into the player's folders")
say "online_off: Online tab run: $ct socket calls; $(tr '\n' ' ' < "$O/tab/report.txt" 2> /dev/null)"
say "online_off: witnesses: planted socket $p1, planted socketpair $p2, online on $won"
finish
