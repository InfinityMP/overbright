#!/bin/bash
# Online play between two machines, stood in for by two network stacks on this one (docs/playing/online.md,
# docs/developing/ob-server.md): the host game runs in an Ubuntu 22.04 container (its own network namespace, rootless
# podman), the client game runs on this machine, natively or as the Windows build under Wine. They talk over real UDP
# (QUIC) through the container's published port. Both are the developer harness's `--flow online`
# (src/bin/game/dev/flow/online.rs): the host waits for the client, picks a sprint, both are held for the server's go
# time, an AI driver takes each car to the finish, and each writes a report when the results arrive.
#
#   online_two_hosts.sh OUTDIR [CASE…]
#
# Cases (default: all; name = client kind, host fps / client fps, link):
#   linux-60-144     native client, host 60 fps, client 144 fps
#   linux-30-200     native client, host 30 fps, client 200 fps
#   wine-60-144      the Windows client under Wine, host 60 fps, client 144 fps
#   linux-netem      native client 60 / host 60 with the container's link delayed 40 ms ± 10 ms and 2 % loss
#                    (tc netem inside the container: SKIP when the container cannot set it, the reason in the log)
# Checks per case, each a line in OUTDIR/online_two_hosts.txt:
#   both games wrote a report; both name the same go time (server clock); each held its race the ticks the go time
#   asked for (± 1.5); each green (the moment its tick stands for, on the server clock) came at the go time, no
#   earlier than 5 ms before it and no later than a tick + 5 ms after it; both results lists are the same, two lines, both Finished (the server took both
#   times: none reached beyond its own clock plus its allowance); each game's race time at the line agrees with the
#   server's clock since the go time within 250 ms, and the time it reported is that race time (± a tick). The report
#   itself goes out after the race-over hold (report_after_ms in the reports, about 3 s).
#
# Environment: NFSU2_ROOT (the game; required), PODMAN (default podman), LINUX_DEV_GAME (a dev-harness game built for
# glibc 2.28, so it runs in the container), WIN_DEV_GAME (the Windows dev-harness game.exe), NATIVE_GAME (default
# $CARGO_TARGET_DIR/release/game, a dev-harness build). Without LINUX_DEV_GAME / WIN_DEV_GAME both are built with
# scripts/release/container/build.sh --linux --windows --dev-harness --fast into $ONLINE_BUILD (default
# OUTDIR/build). PORT_BASE (default 27120): case n uses UDP port PORT_BASE + n on 127.0.0.1.
# The player's folders: the native client runs under home_mask.sh; every case also checks that nothing in them
# changed (newer than the run's start). Run the script itself outside the mask (rootless podman needs the real user).
# Nothing is heard: the games run with NFSU2_AUDIO_HOST=none, the container has no /dev/snd, the Wine prefix has
# its sound drivers off. Nothing is shown: the native client is headless; Wine runs on a private Xvfb. Each game
# has its own data folder (the flow makes one) and its own NFSU2_CACHE_DIR under OUTDIR. Processes are waited for
# and stopped by PID; the containers by their own name.
# Exit: 0 every case passed (a SKIP counts), 1 a case failed, 2 usage. Last line:
# "ONLINE_TWO_HOSTS: PASS|FAIL (cases) (N s)".
set -u -o pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/../lib/common.sh"
ck_local_env
REPO=$(cd "$HERE/../.." && pwd)
O=${1:?usage: online_two_hosts.sh OUTDIR [CASE…]}
shift
mkdir -p "$O"; O=$(cd "$O" && pwd)
CASES=${*:-linux-60-144 linux-30-200 wine-60-144 linux-netem}
ck_need_root
PODMAN=${PODMAN:-podman}
ck_need_tools "$PODMAN"
TGT=${CARGO_TARGET_DIR:-$REPO/target}
NATIVE_GAME=${NATIVE_GAME:-$TGT/release/game}
PORT_BASE=${PORT_BASE:-27120}
T0=$(date +%s)
REP=$O/online_two_hosts.txt; : > "$REP"
say() { echo "$*" | tee -a "$REP"; }

# ---- the binaries ---------------------------------------------------------------------------------------------
if [ -z "${LINUX_DEV_GAME:-}" ] || { [ -z "${WIN_DEV_GAME:-}" ] && [[ " $CASES " == *" wine-"* ]]; }; then
  B=${ONLINE_BUILD:-$O/build}
  say "building the container dev games into $B (log $B.log)"
  JOBS=${JOBS:-8} FETCH_NETWORK=${FETCH_NETWORK:-default} "$REPO/scripts/release/container/build.sh" --linux --windows --dev-harness --fast --no-check "$REPO" "$B" > "$B.log" 2>&1 \
    || ck_die "the container build failed ($B.log)"
  LINUX_DEV_GAME=${LINUX_DEV_GAME:-$B/dist/linux-dev/game}
  WIN_DEV_GAME=${WIN_DEV_GAME:-$B/dist/windows-dev/game.exe}
fi
[ -x "$LINUX_DEV_GAME" ] || ck_die "no container game: $LINUX_DEV_GAME"
[ -x "$NATIVE_GAME" ] || ck_die "no native game: $NATIVE_GAME"

# ---- the host's image: Ubuntu 22.04 with what the game needs (lavapipe for a GPU-less container) and iproute2 ---
CF=$O/Containerfile
cat > "$CF" <<'EOF'
FROM docker.io/library/ubuntu:22.04
RUN apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
    libasound2 libudev1 libx11-6 libx11-xcb1 libxcursor1 libxi6 libxkbcommon0 libxkbcommon-x11-0 libwayland-client0 \
    libvulkan1 mesa-vulkan-drivers iproute2 && rm -rf /var/lib/apt/lists/*
EOF
IMG=localhost/overbright-online-host:$(sha256sum "$CF" | cut -c1-12)
if ! "$PODMAN" image exists "$IMG"; then
  say "building image $IMG"
  "$PODMAN" build -q -t "$IMG" -f "$CF" "$O" > "$O/image.log" 2>&1 || ck_die "image build failed ($O/image.log)"
fi

# ---- Wine (only for wine-* cases): a private prefix and Xvfb -----------------------------------------------------
XPID="" DNUM="" PFX=$O/win-home
cleanup() {
  [ -n "$DNUM" ] && env -u WAYLAND_DISPLAY -u XDG_SESSION_TYPE XDG_RUNTIME_DIR="$O/xdg" DISPLAY=":$DNUM" WINEPREFIX="$PFX" wineserver -k > /dev/null 2>&1
  [ -n "$XPID" ] && kill "$XPID" 2> /dev/null && wait "$XPID" 2> /dev/null
  for c in "${CONTAINERS[@]}"; do "$PODMAN" rm -f "$c" > /dev/null 2>&1; done
}
CONTAINERS=()
trap cleanup EXIT
mkdir -p "$O/xdg"; chmod 700 "$O/xdg"
W() { env -u WAYLAND_DISPLAY -u XDG_SESSION_TYPE XDG_RUNTIME_DIR="$O/xdg" DISPLAY=":$DNUM" WINEPREFIX="$PFX" WINEDEBUG=-all \
  WINEDLLOVERRIDES="mscoree=;mshtml=;winealsa.drv=;winepulse.drv=;wineoss.drv=;winecoreaudio.drv=" "$@"; }
wine_up() {
  [ -n "$DNUM" ] && return 0
  ck_need_tools wine Xvfb
  [ -n "${WIN_DEV_GAME:-}" ] && [ -f "$WIN_DEV_GAME" ] || ck_die "no Windows game: ${WIN_DEV_GAME:-}"
  exec 9> "$O/xvfb.display"
  Xvfb -displayfd 9 -screen 0 1280x720x24 -nolisten tcp > "$O/xvfb.log" 2>&1 &
  XPID=$!
  for _ in $(seq 50); do DNUM=$(cat "$O/xvfb.display" 2> /dev/null); [ -n "$DNUM" ] && break; sleep 0.1; done
  [ -n "$DNUM" ] || ck_die "Xvfb did not start ($O/xvfb.log)"
  W wineboot -u > "$O/wineboot.log" 2>&1
  W wine reg add 'HKCU\Software\Wine\Drivers' /v Graphics /d x11 /f >> "$O/wineboot.log" 2>&1
  W wine reg add 'HKCU\Software\Wine\Drivers' /v Audio /d '' /f >> "$O/wineboot.log" 2>&1
}
winpath() { local p=$1; printf 'Z:%s\n' "${p//\//\\}"; }

# ---- the player's own folders: nothing in them may change (the native client also runs under home_mask.sh; the
# Windows client keeps its data in the prefix and OUTDIR; podman itself cannot run inside the mask) --------------
MARK=$O/started.mark; : > "$MARK"
player_touched() {
  local data=${XDG_DATA_HOME:-$HOME/.local/share} cache=${XDG_CACHE_HOME:-$HOME/.cache} f
  for f in "$data/overbright" "$data/NFS Underground 2" "$data/NFS Underground 2 Mods" "$cache/overbright" "$cache/overbright-dev"; do
    [ -e "$f" ] && find "$f" -newer "$MARK" -print -quit 2> /dev/null
  done | head -3 | tr '\n' ' '
}

# ---- one case ---------------------------------------------------------------------------------------------------
FAIL=() N=0
# kv FILE KEY: a report's value
kv() { sed -n "s/^$2=//p" "$1" | head -1; }
run_case() {
  local name=$1 kind=$2 hfps=$3 cfps=$4 netem=$5
  N=$((N + 1))
  local port=$((PORT_BASE + N)) d=$O/$name
  mkdir -p "$d/host" "$d/client"
  local cname="ob-online-$$-$N"
  CONTAINERS+=("$cname")
  local net_cmd=":"
  [ "$netem" = 1 ] && net_cmd='i=$(ip -o link | awk -F": " '"'"'$2 != "lo" {sub(/@.*/, "", $2); print $2; exit}'"'"'); tc qdisc add dev "$i" root netem delay 40ms 10ms loss 2% && echo "netem: on $i" || echo "netem: unavailable"'
  say "$name: host (container, $hfps fps) port $port, client ($kind, $cfps fps)"
  "$PODMAN" run --rm --name "$cname" --cap-add NET_ADMIN -p "127.0.0.1:$port:$port/udp" \
    -v "$NFSU2_ROOT:/game:ro" -v "$LINUX_DEV_GAME:/ob/game:ro" -v "$d/host:/work" \
    -e NFSU2_ROOT=/game -e NFSU2_CACHE_DIR=/work/cache -e NFSU2_HEADLESS_ONLY=1 -e NFSU2_AUDIO_HOST=none \
    -e OVERBRIGHT_ONLINE_NAME=Host -e OVERBRIGHT_ONLINE_HOST=/work/host.id -e OVERBRIGHT_ONLINE_ADVERTISE=127.0.0.1 \
    -e OVERBRIGHT_ONLINE_PORT="$port" -e OB_ONLINE_FPS="$hfps" -e OB_ONLINE_REPORT=/work/report.txt -e RUST_LOG=info \
    "$IMG" sh -c "$net_cmd; exec /ob/game --flow online" > "$d/host.log" 2>&1 &
  local hpid=$!
  local code=""
  for _ in $(seq 600); do
    code=$(sed -n 's/^online: join code //p' "$d/host.log" | head -1)
    [ -n "$code" ] && break
    kill -0 "$hpid" 2> /dev/null || break
    sleep 0.5
  done
  if [ "$netem" = 1 ] && grep -q '^netem: unavailable' "$d/host.log"; then
    "$PODMAN" rm -f "$cname" > /dev/null 2>&1; wait "$hpid" 2> /dev/null
    say "$name: SKIP (tc netem could not be set in the container; $d/host.log)"
    return
  fi
  if [ -z "$code" ]; then
    "$PODMAN" rm -f "$cname" > /dev/null 2>&1; wait "$hpid" 2> /dev/null
    say "$name: FAIL (the host printed no join code; $d/host.log)"; FAIL+=("$name"); return
  fi
  local cpid
  local cenv=(NFSU2_ROOT="$NFSU2_ROOT" NFSU2_CACHE_DIR="$d/client/cache" NFSU2_HEADLESS_ONLY=1 NFSU2_AUDIO_HOST=none
    OVERBRIGHT_ONLINE_NAME=Guest OVERBRIGHT_ONLINE_JOIN="$code" OB_ONLINE_FPS="$cfps" RUST_LOG=info)
  if [ "$kind" = wine ]; then
    wine_up
    mkdir -p "$d/client/tmp"
    W "${cenv[@]}" NFSU2_ROOT="$(winpath "$NFSU2_ROOT")" NFSU2_CACHE_DIR="$(winpath "$d/client/cache")" \
      OB_ONLINE_REPORT="$(winpath "$d/client/report.txt")" TMP="$(winpath "$d/client/tmp")" TEMP="$(winpath "$d/client/tmp")" \
      timeout 900 wine "$WIN_DEV_GAME" --flow online > "$d/client.log" 2>&1 &
    cpid=$!
  else
    env -u DISPLAY -u WAYLAND_DISPLAY -u XDG_SESSION_TYPE XDG_RUNTIME_DIR="$O/xdg" "${cenv[@]}" OB_ONLINE_REPORT="$d/client/report.txt" \
      timeout 900 "$HERE/home_mask.sh" run "$d/client/mask" "$NATIVE_GAME" --flow online > "$d/client.log" 2>&1 &
    cpid=$!
  fi
  wait "$cpid"; local crc=$?
  # The host ends on its own once the results are out (it waits a few seconds for the others); bounded here.
  local i=0
  while kill -0 "$hpid" 2> /dev/null && [ $i -lt 120 ]; do sleep 1; i=$((i + 1)); done
  kill -0 "$hpid" 2> /dev/null && "$PODMAN" rm -f "$cname" > /dev/null 2>&1
  wait "$hpid"; local hrc=$?
  local h=$d/host/report.txt c=$d/client/report.txt why=()
  if [ "$kind" != wine ]; then
    "$HERE/home_mask.sh" verify "$d/client/mask" > "$d/client-mask.txt" 2>&1 || why+=("the client wrote into the player's folders ($d/client-mask.txt)")
  fi
  local touched; touched=$(player_touched)
  [ -z "$touched" ] || why+=("the player's folders changed: $touched")
  [ -s "$h" ] || why+=("no host report (rc $hrc)")
  [ -s "$c" ] || why+=("no client report (rc $crc)")
  [ "$(ck_bad "$d/host.log")" = 0 ] || why+=("host log has panic/validation lines")
  [ "$(ck_bad "$d/client.log")" = 0 ] || why+=("client log has panic/validation lines")
  if [ ${#why[@]} = 0 ]; then
    local hgo cgo; hgo=$(kv "$h" go_at_us); cgo=$(kv "$c" go_at_us)
    [ "$hgo" = "$cgo" ] && [ "$hgo" != 0 ] || why+=("go times differ: host $hgo client $cgo")
    local r
    for r in "host:$h" "client:$c"; do
      local who=${r%%:*} f=${r#*:}
      awk -v t="$(kv "$f" held_ticks)" -v n="$(kv "$f" need_s)" 'BEGIN { d = t - n * 60; exit !(d <= 1.5 && d >= -1.5) }' \
        || why+=("$who held $(kv "$f" held_ticks) ticks for $(kv "$f" need_s) s")
      awk -v n="$(kv "$f" need_s)" 'BEGIN { exit !(n >= 1.0) }' || why+=("$who: only $(kv "$f" need_s) s to hold")
      awk -v g="$(kv "$f" green_err_ms)" 'BEGIN { exit !(g == g + 0 && g >= -5 && g <= 1000 / 60 + 5) }' \
        || why+=("$who green $(kv "$f" green_err_ms) ms from the go time (longest frame $(kv "$f" longest_hold_frame_ms) ms)")
      awk -v d="$(kv "$f" finish_drift_ms)" 'BEGIN { if (d < 0) d = -d; exit !(d == d + 0 && d <= 250) }' \
        || why+=("$who crossed the line at $(kv "$f" crossed_ms) ms race time, $(kv "$f" crossed_server_ms) ms on the server clock")
      awk -v a="$(kv "$f" finish_ms)" -v b="$(kv "$f" crossed_ms)" 'BEGIN { d = a - b; if (d < 0) d = -d; exit !(d <= 17) }' \
        || why+=("$who reported $(kv "$f" finish_ms) ms for a crossing at $(kv "$f" crossed_ms) ms")
    done
    diff <(grep '^result=' "$h") <(grep '^result=' "$c") > /dev/null || why+=("the results lists differ")
    [ "$(grep -c '^result=.*|Finished|' "$h")" = 2 ] || why+=("not two finished lines: $(grep '^result=' "$h" | tr '\n' ' ')")
  fi
  local sum
  sum="go $(kv "$h" go_at_us 2> /dev/null); green host $(kv "$h" green_err_ms 2> /dev/null) ms client $(kv "$c" green_err_ms 2> /dev/null) ms; finish host $(kv "$h" finish_ms 2> /dev/null) (drift $(kv "$h" finish_drift_ms 2> /dev/null)) client $(kv "$c" finish_ms 2> /dev/null) (drift $(kv "$c" finish_drift_ms 2> /dev/null)) ms; held host $(kv "$h" held_ticks 2> /dev/null) client $(kv "$c" held_ticks 2> /dev/null) ticks"
  [ "$netem" = 1 ] && sum="$sum; $(grep -m1 '^netem:' "$d/host.log")"
  if [ ${#why[@]} = 0 ]; then
    say "$name: PASS ($sum)"
  else
    say "$name: FAIL ($(IFS=';'; echo "${why[*]}")) ($sum)"; FAIL+=("$name")
  fi
}

for c in $CASES; do
  case $c in
    linux-60-144) run_case "$c" linux 60 144 0 ;;
    linux-30-200) run_case "$c" linux 30 200 0 ;;
    wine-60-144) run_case "$c" wine 60 144 0 ;;
    linux-netem) run_case "$c" linux 60 60 1 ;;
    *) ck_die "unknown case $c" ;;
  esac
done
if [ ${#FAIL[@]} = 0 ]; then
  say "ONLINE_TWO_HOSTS: PASS ($(( $(date +%s) - T0 )) s)"; exit 0
fi
say "ONLINE_TWO_HOSTS: FAIL (${FAIL[*]}) ($(( $(date +%s) - T0 )) s)"; exit 1
