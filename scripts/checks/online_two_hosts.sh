#!/bin/bash
# Online play between machines, stood in for by container networks on this one (docs/playing/online.md,
# docs/developing/ob-server.md, docs/developing/online-test-network.md). Rootless podman only: no root, no sudo.
# The host game runs in an Ubuntu 22.04 container; each client game runs in a container behind its own router
# container (a "cone" router keeps a game's port for every destination, a "symmetric" one picks a new port per
# destination); a public network segment holds the host and the slot for the rendezvous / relay (a UDP echo today).
# Only the Windows client under Wine still runs on this machine, through a published port (#709 moves it behind a
# router). Every game is the developer harness's `--flow online` (src/bin/game/dev/flow/online.rs): the host waits for
# the others, picks a race (OB_ONLINE_MODE, default sprint), all are held for the server's go time, an AI driver takes
# each car to the finish, and each writes a report when the results arrive.
#
#   online_two_hosts.sh OUTDIR [CASE…]
#
# Cases (default: all; name = client kind, host fps / client fps, link):
#   linux-60-144     client behind a cone router, host 60 fps, client 144 fps
#   linux-30-200     client behind a symmetric router, host 30 fps, client 200 fps
#   wine-60-144      the Windows client under Wine (this machine, published port), host 60 fps, client 144 fps
#   linux-netem      client behind a cone router, 60 / 60 fps, the host's link delayed 40 ms ± 10 ms with 2 % loss
#                    (tc netem inside the container: a FAIL when the container cannot set it, the reason in the log)
#   circuit-30-200   a Circuit of OB_ONLINE_LAPS (default 2) laps, three games: host 30 fps, clients 200 and 60 fps
#   url-60-144       the same URL race: host 60 fps, clients 144 and 30 fps
#   streetx-60-120   the same Street X race: host 60 fps, clients 120 and 200 fps
#                    (the lapped cases make each game drive another car, so the finishes are well apart)
#   three-games      two clients (cone router 144 fps, symmetric router 30 fps) and the host (60 fps): three games
#   nat-blocked      the host behind a router without a forwarded port: the client cannot reach it, a passing
#                    negative check (the client must fail with a connection error, no race, no report)
#   nat-forwarded    the same, with the router forwarding the host's UDP port: the race is played (the control that
#                    shows nat-blocked fails because of the router and nothing else)
#   nat-upnp         the host behind a router that runs miniupnpd (UPnP and NAT-PMP, rootless in the router
#                    container) and has no forwarded port: the game, with port mapping on, asks for it, takes the
#                    router's address for its join code and races a client; run once per protocol (UPnP, then
#                    NAT-PMP); the router holds the mapping while the host runs and none after it quits (#711)
#   nat-upnp-off     the router without any such service (the port forwarded by hand): the game says the port was not
#                    opened automatically and the join code made by hand still races
#   routers          the routers themselves: the cone one keeps port 5555 to two destinations, the symmetric one does
#                    not, and an unsolicited datagram from another echo port is dropped by both
#   socket-trace     online off: the game opens no socket (gdb catchpoints on socket/socketpair), with two
#                    witnesses so a blind tracer cannot pass: a planted socket and the game with online on
# Nothing is skipped: a case that cannot run (no netem, no tool, no network range) is a FAIL with its reason, because a
# skipped network case proves nothing. A passing run needs every selected case to PASS.
# Checks per race case, each a line in OUTDIR/online_two_hosts.txt:
#   every game wrote a report; all name the same go time (server clock); each held its race the ticks the go time
#   asked for (± 1.5); each green (the moment its tick stands for, on the server clock) came at the go time, no
#   earlier than 5 ms before it and no later than a tick + 5 ms after it; all results lists are the same, one line per
#   game, all Finished (the server took every time: none reached beyond its own clock plus its allowance); each game's
#   race time at the line agrees with the server's clock since the go time within 250 ms, and the time it reported is
#   that race time (± a tick). The report itself goes out after the race-over hold (report_after_ms, about 3 s).
#   Every race case also checks: every game ran the asked mode and laps (the game's own lap code counted them), the
#   games stood on different grid slots, and the live order's place at the line is the place the results give.
#
# Environment: NFSU2_ROOT (the game; required), PODMAN (default podman), LINUX_DEV_GAME (a dev-harness game built for
# glibc 2.28, so it runs in the container), WIN_DEV_GAME (the Windows dev-harness game.exe), NATIVE_GAME (default
# $CARGO_TARGET_DIR/release/game, a dev-harness build; used by the socket trace and the Wine case's host-side client
# path), NET_BASE (default 77: the networks are 10.NB.0-3.0/24), NOJOIN_TIMEOUT (seconds a client waits in nat-blocked,
# default 40). Without LINUX_DEV_GAME / WIN_DEV_GAME both are built with scripts/release/container/build.sh --linux
# --windows --dev-harness --fast into $ONLINE_BUILD (default OUTDIR/build). PORT_BASE (default 27120): case n uses UDP
# port PORT_BASE + n.
# The player's folders: every case also checks that nothing in them changed (newer than the run's start); the socket
# trace and the Wine case's native path run under home_mask.sh. Run the script itself outside the mask (rootless podman
# needs the real user). Nothing is heard: the games run with NFSU2_AUDIO_HOST=none, the containers have no /dev/snd,
# the Wine prefix has its sound drivers off. Nothing is shown: the games are headless; Wine runs on a private Xvfb.
# Each game has its own data folder and its own NFSU2_CACHE_DIR under OUTDIR. Processes are waited for and stopped by
# PID; containers and networks by their own names (all removed at the end).
# Exit: 0 every case passed, 1 a case failed or could not run, 2 usage. Last line:
# "ONLINE_TWO_HOSTS: PASS|FAIL (cases) (N s)".
set -u -o pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/../lib/common.sh"
ck_local_env
REPO=$(cd "$HERE/../.." && pwd)
O=${1:?usage: online_two_hosts.sh OUTDIR [CASE…]}
shift
mkdir -p "$O"; O=$(cd "$O" && pwd)
CASES=${*:-linux-60-144 linux-30-200 circuit-30-200 url-60-144 streetx-60-120 wine-60-144 linux-netem three-games nat-blocked nat-forwarded nat-upnp nat-upnp-off routers socket-trace}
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
RACE_CASES=0
for c in $CASES; do case $c in routers | socket-trace) ;; *) RACE_CASES=1 ;; esac; done
if [ $RACE_CASES = 1 ] && { [ -z "${LINUX_DEV_GAME:-}" ] || { [ -z "${WIN_DEV_GAME:-}" ] && [[ " $CASES " == *" wine-"* ]]; }; }; then
  B=${ONLINE_BUILD:-$O/build}
  say "building the container dev games into $B (log $B.log)"
  JOBS=${JOBS:-8} FETCH_NETWORK=${FETCH_NETWORK:-default} "$REPO/scripts/release/container/build.sh" --linux --windows --dev-harness --fast --no-check "$REPO" "$B" > "$B.log" 2>&1 \
    || ck_die "the container build failed ($B.log)"
  LINUX_DEV_GAME=${LINUX_DEV_GAME:-$B/dist/linux-dev/game}
  WIN_DEV_GAME=${WIN_DEV_GAME:-$B/dist/windows-dev/game.exe}
fi
[ $RACE_CASES = 0 ] || [ -x "$LINUX_DEV_GAME" ] || ck_die "no container game: ${LINUX_DEV_GAME:-}"

# ---- the host's image: Ubuntu 22.04 with what the game needs (lavapipe for a GPU-less container) and iproute2 ---
CF=$O/Containerfile
cat > "$CF" <<'EOF'
FROM docker.io/library/ubuntu:22.04
RUN apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
    libasound2 libudev1 libx11-6 libx11-xcb1 libxcursor1 libxi6 libxkbcommon0 libxkbcommon-x11-0 libwayland-client0 \
    libvulkan1 mesa-vulkan-drivers iproute2 nftables python3 miniupnpd-nftables && rm -rf /var/lib/apt/lists/*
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
  for c in "${CONTAINERS[@]}"; do "$PODMAN" rm -f -t 1 "$c" > /dev/null 2>&1; done
  for c in "${NETS[@]}"; do "$PODMAN" network rm -f "$c" > /dev/null 2>&1; done
}
CONTAINERS=()
trap cleanup EXIT
mkdir -p "$O/xdg"; chmod 700 "$O/xdg"
W() { env -u WAYLAND_DISPLAY -u XDG_SESSION_TYPE XDG_RUNTIME_DIR="$O/xdg" DISPLAY=":$DNUM" WINEPREFIX="$PFX" WINEDEBUG=-all \
  WINEDLLOVERRIDES="mscoree=;mshtml=;winealsa.drv=;winepulse.drv=;wineoss.drv=;winecoreaudio.drv=" "$@"; }
wine_up() {
  [ -n "$DNUM" ] && return 0
  local t
  for t in wine Xvfb; do command -v "$t" > /dev/null 2>&1 || { WINE_WHY="$t is not installed: the Windows client cannot run"; return 1; }; done
  [ -n "${WIN_DEV_GAME:-}" ] && [ -f "$WIN_DEV_GAME" ] || { WINE_WHY="no Windows game: ${WIN_DEV_GAME:-}"; return 1; }
  exec 9> "$O/xvfb.display"
  Xvfb -displayfd 9 -screen 0 1280x720x24 -nolisten tcp > "$O/xvfb.log" 2>&1 &
  XPID=$!
  for _ in $(seq 50); do DNUM=$(cat "$O/xvfb.display" 2> /dev/null); [ -n "$DNUM" ] && break; sleep 0.1; done
  [ -n "$DNUM" ] || { WINE_WHY="Xvfb did not start ($O/xvfb.log)"; return 1; }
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

# ---- the test network (rootless podman networks; nothing needs root) ------------------------------------------------
#   public   10.NB.0.0/24   the "internet": the public host game .10, the rendezvous / relay slot .20 (a UDP echo
#                           stands in until ob-server's rendezvous exists), a game placed directly on it .30, and
#                           the routers' outside addresses .41 (client 1's), .42 (client 2's), .43 (the host's)
#   lan-c1   10.NB.1.0/24   client 1's home network: router .2, the game .10   (internal: no way out but the router)
#   lan-c2   10.NB.2.0/24   client 2's home network: router .2, the game .10
#   lan-h    10.NB.3.0/24   the host's home network: router .2, the game .10
# A router is a container with two interfaces (eth0 outside, eth1 inside) and nftables: it forwards outwards, answers
# only what a game inside sent first, and rewrites the source address (masquerade). "cone" keeps the game's own port for
# every destination; "symmetric" picks a new random port for each destination (what defeats hole punching). A router
# without a forwarded port drops everything unsolicited from outside; "forwarded" maps one UDP port to the game inside.
NB=${NET_BASE:-77}
# miniupnpd refuses a private address as the router's own, so a router that runs it gets this public-format address as
# an alias on its outside interface (nothing outside the test network is ever reached) and every router routes to it.
MAP_EXT=${MAP_EXT:-11.$NB.0.43}
NETS=()
net_up() {
  [ -n "${NET_READY:-}" ] && return 0
  local n
  for n in pub:0 lc1:1 lc2:2 lh:3; do
    local flag=--internal; [ "${n%%:*}" = pub ] && flag=
    "$PODMAN" network create $flag --subnet "10.$NB.${n##*:}.0/24" "ob-online-$$-${n%%:*}" > "$O/net-${n%%:*}.log" 2>&1 \
      || { NET_WHY="could not create the test network ${n%%:*} (10.$NB.${n##*:}.0/24; set NET_BASE for a free range): $(head -c 200 "$O/net-${n%%:*}.log")"; return 1; }
    NETS+=("ob-online-$$-${n%%:*}")
  done
  NET_READY=1
}
net() { echo "ob-online-$$-$1"; }
# router_up NAME PUBIP LAN LANIP KIND [UDPPORT] [SERVICE]: starts the router and waits until its rules are in.
# SERVICE "upnp": miniupnpd answers UPnP and NAT-PMP from the router's inside address and opens ports in nftables.
router_up() {
  local name=$1 pubip=$2 lan=$3 lanip=$4 kind=$5 fwd=${6:-} svc=${7:-}
  local masq=masquerade; [ "$kind" = symmetric ] && masq="masquerade random"
  local script="nft add table ip nat; nft 'add chain ip nat post { type nat hook postrouting priority 100; }'
    nft add rule ip nat post oifname eth0 $masq
    nft add table ip filter
    nft 'add chain ip filter input { type filter hook input priority 0; policy drop; }'
    nft add rule ip filter input ct state established,related accept
    nft add rule ip filter input iifname eth1 accept
    nft 'add chain ip filter forward { type filter hook forward priority 0; policy drop; }'
    nft add rule ip filter forward ct state established,related accept
    nft add rule ip filter forward iifname eth1 accept
    ip route add $MAP_EXT/32 dev eth0 2> /dev/null"
  if [ -n "$fwd" ]; then
    script="$script
    nft 'add chain ip nat pre { type nat hook prerouting priority -100; }'
    nft add rule ip nat pre iifname eth0 udp dport $fwd dnat to ${lanip%.*}.10:$fwd
    nft add rule ip filter forward ct status dnat accept"
  fi
  if [ -n "$svc" ]; then
    # miniupnpd (nftables build): its own tables, hooked beside ours; a forwarded packet must be accepted by every
    # forward chain, so ours lets through what the NAT destination-rewrote.
    script="$script
    nft add rule ip filter forward ct status dnat accept
    nft 'add chain ip nat pre { type nat hook prerouting priority -100; }'
    ip addr add $MAP_EXT/32 dev eth0
    printf '%s\\n' ext_ifname=eth0 ext_ip=$MAP_EXT listening_ip=eth1 enable_natpmp=yes enable_upnp=yes secure_mode=no \\
      system_uptime=yes 'allow 1024-65535 ${lanip%.*}.0/24 1024-65535' \\
      'deny 0-65535 0.0.0.0/0 0-65535' > /tmp/mu.conf
    miniupnpd -f /tmp/mu.conf -d > /tmp/mu.log 2>&1 &
    sleep 2; pgrep -x miniupnpd > /dev/null || { cat /tmp/mu.log; echo miniupnpd-failed; }"
  fi
  script="$script
    echo router-ready; exec sleep 3600"
  # The router's own address inside: the game's address is .10, the router's .2 (set with the network's ip=).
  CONTAINERS+=("$name")
  "$PODMAN" run -d --rm --stop-timeout 1 --name "$name" --network "$(net pub):ip=$pubip" --network "$(net "$lan"):ip=$lanip" \
    --cap-add NET_ADMIN --sysctl net.ipv4.ip_forward=1 "$IMG" sh -c "$script" > "$O/router-$name.log" 2>&1 || return 1
  local _
  for _ in $(seq 50); do
    "$PODMAN" logs "$name" 2> /dev/null | grep -q '^miniupnpd-failed' && return 1
    "$PODMAN" logs "$name" 2> /dev/null | grep -q '^router-ready' && return 0
    sleep 0.2
  done
  return 1
}
# stop_ctr NAME: stops a container by its own name
stop_ctr() { "$PODMAN" rm -f -t 1 "$1" > /dev/null 2>&1; }
# reap: removes every container an earlier case started (the routers keep running until here, their addresses are
# reused by the next case)
reap() { local c; for c in "${CONTAINERS[@]}"; do stop_ctr "$c"; done; CONTAINERS=(); }
# lanip LAN: the router's address on a home network, and a game's
LAN_NO() { case $1 in lc1) echo 1 ;; lc2) echo 2 ;; lh) echo 3 ;; esac; }

# ---- one race case ----------------------------------------------------------------------------------------------
#   run_case NAME HOSTFPS HOSTTOPO NETEM EXPECT KIND:CLIENTFPS:CLIENTTOPO…
# HOSTTOPO: public (on the public network), blocked (behind a router without a forwarded port), forwarded (behind a
# router that maps the game's UDP port), legacy (the container's own network with the port published on 127.0.0.1, for
# a client on this machine: the Windows client under Wine, #709 moves it behind a router too).
# CLIENTTOPO: cone | symmetric (behind that kind of router), direct (on the public network), legacy (this machine).
# EXPECT: race (every game reaches the results) or no-join (the clients cannot reach the host: a passing negative check).
FAIL=() N=0
# kv FILE KEY: a report's value
kv() { sed -n "s/^$2=//p" "$1" | head -1; }
# fail NAME REASON: a case that cannot run or does not hold is a failure, never a skip
fail() { say "$1: FAIL ($2)"; FAIL+=("$1"); }
RACE_MODE=${OB_ONLINE_MODE:-sprint}
RACE_LAPS=${OB_ONLINE_LAPS:-2}
# CAR_MIX=1: the games drive two different cars (240SX and COROLLA, alternating from the host), so they finish apart
# and the order at the line is not a coin toss; the 350Z the other cases use is left out because the test's AI driver
# is slow with it on Street X's track (a 2 lap run takes it about 100 s, the others about 60 s, and the server's time-out
# after the first finish counts it out). Otherwise all drive the 350Z.
CAR_MIX=0
car_of() { local cars=(240SX COROLLA 240SX COROLLA 240SX COROLLA); [ "$CAR_MIX" = 1 ] && echo "${cars[$1]}" || echo 350Z; }
run_case() {
  local name=$1 hfps=$2 htopo=$3 netem=$4 expect=$5; shift 5
  local clients=("$@") nclients=$#
  N=$((N + 1)); reap
  local port=$((PORT_BASE + N)) d=$O/$name players=$((nclients + 1))
  mkdir -p "$d/host"
  local c
  for c in $(seq "$nclients"); do mkdir -p "$d/client$c"; done
  local legacy=0 spec
  [ "$htopo" = legacy ] && legacy=1
  for spec in "${clients[@]}"; do
    [[ "$spec" == wine:* || "$spec" == *:legacy ]] && legacy=1
  done
  if [ $legacy = 0 ] || [ "$htopo" != legacy ]; then
    net_up || { fail "$name" "$NET_WHY"; return; }
  fi
  local hname="ob-online-$$-$N-host" rname=""
  local hnet=() hip adv pre=":" henv=()
  case $htopo in
    public) hnet=(--network "$(net pub):ip=10.$NB.0.10"); adv=10.$NB.0.10 ;;
    blocked | forwarded)
      rname="ob-online-$$-$N-rh"
      router_up "$rname" "10.$NB.0.43" lh "10.$NB.3.2" cone "$([ "$htopo" = forwarded ] && echo "$port")" \
        || { fail "$name" "the host's router did not start (podman logs $rname)"; return; }
      hnet=(--network "$(net lh):ip=10.$NB.3.10"); adv=10.$NB.0.43; pre="ip route replace default via 10.$NB.3.2" ;;
    mapped:* | mapoff)
      # mapped:PROTO: the router runs miniupnpd and the game asks (PROTO upnp or natpmp); no address is typed, the join
      # code takes what the router reports. mapoff: no service; the port is forwarded by hand and the address typed.
      rname="ob-online-$$-$N-rh"
      if [ "$htopo" = mapoff ]; then
        router_up "$rname" "10.$NB.0.43" lh "10.$NB.3.2" cone "$port" || { fail "$name" "the host's router did not start (podman logs $rname)"; return; }
        adv=10.$NB.0.43; henv+=(-e OVERBRIGHT_ONLINE_PORTMAP=on)
      else
        router_up "$rname" "10.$NB.0.43" lh "10.$NB.3.2" cone "" upnp || { fail "$name" "the host's miniupnpd router did not start (podman logs $rname)"; return; }
        adv=""; henv+=(-e OVERBRIGHT_ONLINE_PORTMAP="${htopo#mapped:}")
      fi
      henv+=(-e OVERBRIGHT_ONLINE_PORTMAP_PRIVATE_OK=1 -e OVERBRIGHT_ONLINE_STATUS=/work/portmap-status.txt)
      hnet=(--network "$(net lh):ip=10.$NB.3.10"); pre="ip route replace default via 10.$NB.3.2" ;;
    legacy) hnet=(-p "127.0.0.1:$port:$port/udp"); adv=127.0.0.1 ;;
  esac
  local net_cmd=":"
  [ "$netem" = 1 ] && net_cmd='i=$(ip -o link | awk -F": " '"'"'$2 != "lo" {sub(/@.*/, "", $2); print $2; exit}'"'"'); tc qdisc add dev "$i" root netem delay 40ms 10ms loss 2% && echo "netem: on $i" || echo "netem: unavailable"'
  local desc="" i=0
  for spec in "${clients[@]}"; do i=$((i + 1)); IFS=: read -r k f t <<< "$spec"; desc="$desc, client$i ($k $f fps, $t)"; done
  say "$name: host (container, $hfps fps, $htopo) port $port$desc"
  CONTAINERS+=("$hname")
  local cenvc=(-e NFSU2_ROOT=/game -e NFSU2_CACHE_DIR=/work/cache -e NFSU2_HEADLESS_ONLY=1 -e NFSU2_AUDIO_HOST=none -e RUST_LOG=info
    -e OB_ONLINE_PLAYERS="$players" -e OB_ONLINE_MODE="$RACE_MODE" -e OB_ONLINE_LAPS="$RACE_LAPS" -e OB_ONLINE_REPORT=/work/report.txt)
  "$PODMAN" run --rm --stop-timeout 1 --name "$hname" --cap-add NET_ADMIN "${hnet[@]}" \
    -v "$NFSU2_ROOT:/game:ro" -v "$LINUX_DEV_GAME:/ob/game:ro" -v "$d/host:/work" "${cenvc[@]}" \
    -e OVERBRIGHT_ONLINE_NAME=Host -e OVERBRIGHT_ONLINE_HOST=/work/host.id ${adv:+-e OVERBRIGHT_ONLINE_ADVERTISE="$adv"} "${henv[@]}" \
    -e OVERBRIGHT_ONLINE_PORT="$port" -e OB_ONLINE_FPS="$hfps" -e OB_ONLINE_CAR="$(car_of 0)" \
    "$IMG" sh -c "$pre; $net_cmd; exec /ob/game --flow online" > "$d/host.log" 2>&1 &
  local hpid=$!
  local code=""
  for _ in $(seq 600); do
    code=$(sed -n 's/^online: join code //p' "$d/host.log" | head -1)
    [ -n "$code" ] && break
    kill -0 "$hpid" 2> /dev/null || break
    sleep 0.5
  done
  if [ "$netem" = 1 ] && grep -q '^netem: unavailable' "$d/host.log"; then
    stop_ctr "$hname"; wait "$hpid" 2> /dev/null
    fail "$name" "tc netem could not be set in the container, so the delayed link was not tested; $d/host.log"; return
  fi
  if [ -z "$code" ]; then
    stop_ctr "$hname"; wait "$hpid" 2> /dev/null
    fail "$name" "the host printed no join code; $d/host.log"; return
  fi
  # Port mapping: while the host runs the router holds the mapping and the game said so; without a service it said why not.
  local mapwhy=()
  case $htopo in
    mapped:*)
      local proto_name="UPnP"; [ "${htopo#mapped:}" = natpmp ] && proto_name="NAT-PMP"
      grep -q "online: port mapping: port opened automatically ($proto_name)" "$d/host.log" || mapwhy+=("the host did not say the port was opened by $proto_name ($d/host.log)")
      "$PODMAN" exec "$rname" nft list ruleset > "$d/router-during.txt" 2>&1
      grep -q "dport $port" "$d/router-during.txt" || mapwhy+=("the router holds no mapping for port $port while the host runs ($d/router-during.txt)")
      grep -q '^portmap ok' "$d/host/portmap-status.txt" 2> /dev/null || mapwhy+=("the status file does not say ok ($d/host/portmap-status.txt)") ;;
    mapoff)
      grep -q 'online: port mapping: port not opened automatically' "$d/host.log" || mapwhy+=("the host did not say why the port was not opened ($d/host.log)") ;;
  esac
  # The clients: each in its own container behind its own router (or direct / on this machine).
  local cpids=() crcs=() n=0 clname
  for spec in "${clients[@]}"; do
    n=$((n + 1)); IFS=: read -r kind cfps topo <<< "$spec"
    local cd=$d/client$n gw="" cnet=() cip=""
    local cname="Guest$([ $n = 1 ] || echo "$n")"
    case $topo in
      cone | symmetric)
        local lan=lc$n
        router_up "ob-online-$$-$N-rc$n" "10.$NB.0.$((40 + n))" "$lan" "10.$NB.$n.2" "$topo" \
          || { fail "$name" "client $n's $topo router did not start (podman logs ob-online-$$-$N-rc$n)"; stop_ctr "$hname"; wait "$hpid" 2> /dev/null; return; }
        cnet=(--network "$(net "$lan"):ip=10.$NB.$n.10"); gw="ip route replace default via 10.$NB.$n.2" ;;
      direct) cnet=(--network "$(net pub):ip=10.$NB.0.$((29 + n))"); gw=":" ;;
    esac
    if [ "$kind" = wine ]; then
      wine_up || { fail "$name" "$WINE_WHY"; stop_ctr "$hname"; wait "$hpid" 2> /dev/null; return; }
      mkdir -p "$cd/tmp"
      W NFSU2_ROOT="$(winpath "$NFSU2_ROOT")" NFSU2_CACHE_DIR="$(winpath "$cd/cache")" NFSU2_HEADLESS_ONLY=1 NFSU2_AUDIO_HOST=none \
        OVERBRIGHT_ONLINE_NAME="$cname" OVERBRIGHT_ONLINE_JOIN="$code" OB_ONLINE_FPS="$cfps" RUST_LOG=info \
        OB_ONLINE_PLAYERS="$players" OB_ONLINE_MODE="$RACE_MODE" OB_ONLINE_LAPS="$RACE_LAPS" OB_ONLINE_CAR="$(car_of "$n")" \
        OB_ONLINE_REPORT="$(winpath "$cd/report.txt")" TMP="$(winpath "$cd/tmp")" TEMP="$(winpath "$cd/tmp")" \
        timeout 900 wine "$WIN_DEV_GAME" --flow online > "$d/client$n.log" 2>&1 &
    elif [ "$topo" = legacy ]; then
      env -u DISPLAY -u WAYLAND_DISPLAY -u XDG_SESSION_TYPE XDG_RUNTIME_DIR="$O/xdg" NFSU2_ROOT="$NFSU2_ROOT" NFSU2_CACHE_DIR="$cd/cache" \
        NFSU2_HEADLESS_ONLY=1 NFSU2_AUDIO_HOST=none OVERBRIGHT_ONLINE_NAME="$cname" OVERBRIGHT_ONLINE_JOIN="$code" OB_ONLINE_FPS="$cfps" \
        OB_ONLINE_PLAYERS="$players" OB_ONLINE_MODE="$RACE_MODE" OB_ONLINE_LAPS="$RACE_LAPS" OB_ONLINE_CAR="$(car_of "$n")" RUST_LOG=info OB_ONLINE_REPORT="$cd/report.txt" \
        timeout 900 "$HERE/home_mask.sh" run "$cd/mask" "$NATIVE_GAME" --flow online > "$d/client$n.log" 2>&1 &
    else
      local tmo=(); [ "$expect" = no-join ] && tmo=(-e OB_ONLINE_TIMEOUT="${NOJOIN_TIMEOUT:-40}")
      clname="ob-online-$$-$N-c$n"; CONTAINERS+=("$clname")
      "$PODMAN" run --rm --stop-timeout 1 --name "$clname" --cap-add NET_ADMIN "${cnet[@]}" \
        -v "$NFSU2_ROOT:/game:ro" -v "$LINUX_DEV_GAME:/ob/game:ro" -v "$cd:/work" "${cenvc[@]}" "${tmo[@]}" \
        -e OVERBRIGHT_ONLINE_NAME="$cname" -e OVERBRIGHT_ONLINE_JOIN="$code" -e OB_ONLINE_FPS="$cfps" -e OB_ONLINE_CAR="$(car_of "$n")" \
        "$IMG" sh -c "$gw; exec /ob/game --flow online" > "$d/client$n.log" 2>&1 &
    fi
    cpids+=($!)
  done
  for n in $(seq "$nclients"); do wait "${cpids[$((n - 1))]}"; crcs+=($?); done
  local why=("${mapwhy[@]}")
  if [ "$expect" = no-join ]; then
    # The host must still be waiting alone: stop it by name.
    stop_ctr "$hname"; wait "$hpid" 2> /dev/null
    for n in $(seq "$nclients"); do
      [ "${crcs[$((n - 1))]}" != 0 ] || why+=("client $n exited cleanly although the host is unreachable")
      [ ! -s "$d/client$n/report.txt" ] || why+=("client $n wrote a race report")
      grep -q '^online: in the room' "$d/client$n.log" && why+=("client $n got into the room")
      grep -q 'online: \(connection closed\|no results\)' "$d/client$n.log" || why+=("client $n's log names no connection failure ($d/client$n.log)")
    done
    grep -q 'players in; picking' "$d/host.log" && why+=("the host saw another player and picked a race")
    [ -s "$d/host/report.txt" ] && why+=("the host wrote a race report")
    local reason; reason=$(grep -h -m1 'online: \(connection closed\|no results\)' "$d/client1.log" | cut -c1-200)
    if [ ${#why[@]} = 0 ]; then
      say "$name: PASS (cannot be reached, as expected: client 1 says \"$reason\")"
    else
      fail "$name" "$(IFS=';'; echo "${why[*]}")"
    fi
    return
  fi
  # The host ends on its own once the results are out (it waits a few seconds for the others); bounded here.
  i=0
  while kill -0 "$hpid" 2> /dev/null && [ $i -lt 120 ]; do sleep 1; i=$((i + 1)); done
  kill -0 "$hpid" 2> /dev/null && stop_ctr "$hname"
  wait "$hpid"; local hrc=$?
  if [[ $htopo == mapped:* ]]; then
    # The host has quit: its mapping must be gone (the router container is still up).
    "$PODMAN" exec "$rname" nft list ruleset > "$d/router-after.txt" 2>&1
    ! grep -q "dport $port" "$d/router-after.txt" || why+=("the mapping for port $port is still in the router after the host quit ($d/router-after.txt)")
  fi
  local h=$d/host/report.txt
  local reps=("host:$h")
  for n in $(seq "$nclients"); do
    reps+=("client$n:$d/client$n/report.txt")
    [ -s "$d/client$n/report.txt" ] || why+=("no client $n report (rc ${crcs[$((n - 1))]})")
    [ "$(ck_bad "$d/client$n.log")" = 0 ] || why+=("client $n log has panic/validation lines")
    IFS=: read -r kind _ topo <<< "${clients[$((n - 1))]}"
    [ "$topo" = legacy ] && [ "$kind" != wine ] && { "$HERE/home_mask.sh" verify "$d/client$n/mask" > "$d/client$n-mask.txt" 2>&1 \
      || why+=("client $n wrote into the player's folders ($d/client$n-mask.txt)"); }
  done
  local touched; touched=$(player_touched)
  [ -z "$touched" ] || why+=("the player's folders changed: $touched")
  [ -s "$h" ] || why+=("no host report (rc $hrc)")
  [ "$(ck_bad "$d/host.log")" = 0 ] || why+=("host log has panic/validation lines")
  if [ ${#why[@]} = 0 ]; then
    local hgo; hgo=$(kv "$h" go_at_us)
    local r who f
    for r in "${reps[@]}"; do
      who=${r%%:*}; f=${r#*:}
      [ "$(kv "$f" go_at_us)" = "$hgo" ] && [ "$hgo" != 0 ] || why+=("go times differ: host $hgo $who $(kv "$f" go_at_us)")
      awk -v t="$(kv "$f" held_ticks)" -v n="$(kv "$f" need_s)" 'BEGIN { d = t - n * 60; exit !(d <= 1.5 && d >= -1.5) }' \
        || why+=("$who held $(kv "$f" held_ticks) ticks for $(kv "$f" need_s) s")
      awk -v n="$(kv "$f" need_s)" 'BEGIN { exit !(n >= 1.0) }' || why+=("$who: only $(kv "$f" need_s) s to hold")
      awk -v g="$(kv "$f" green_err_ms)" 'BEGIN { exit !(g == g + 0 && g >= -5 && g <= 1000 / 60 + 5) }' \
        || why+=("$who green $(kv "$f" green_err_ms) ms from the go time (longest frame $(kv "$f" longest_hold_frame_ms) ms)")
      awk -v d="$(kv "$f" finish_drift_ms)" 'BEGIN { if (d < 0) d = -d; exit !(d == d + 0 && d <= 250) }' \
        || why+=("$who crossed the line at $(kv "$f" crossed_ms) ms race time, $(kv "$f" crossed_server_ms) ms on the server clock")
      awk -v a="$(kv "$f" finish_ms)" -v b="$(kv "$f" crossed_ms)" 'BEGIN { d = a - b; if (d < 0) d = -d; exit !(d <= 17) }' \
        || why+=("$who reported $(kv "$f" finish_ms) ms for a crossing at $(kv "$f" crossed_ms) ms")
      [ "$who" = host ] || diff <(grep '^result=' "$h") <(grep '^result=' "${f}") > /dev/null || why+=("the results lists differ ($who)")
    done
    [ "$(grep -c '^result=.*|Finished|' "$h")" = "$players" ] || why+=("not $players finished lines: $(grep '^result=' "$h" | tr '\n' ' ')")
    # The mode: every game ran the mode asked for, a lapped mode its laps (counted by the game's own lap code, the
    # laps the setup named), each game on its own grid slot, and the live order's place at the line is the place the
    # server's results give (a finish within 400 ms of another's may be seen either way: the results are final).
    local slots=""
    for r in "${reps[@]}"; do
      who=${r%%:*}; f=${r#*:}
      [ "$(kv "$f" mode)" = "$RACE_MODE" ] || why+=("$who raced $(kv "$f" mode), not $RACE_MODE")
      [ "$RACE_MODE" = sprint ] || [ "$(kv "$f" laps)" = "$RACE_LAPS" ] || why+=("$who ran $(kv "$f" laps) laps, not $RACE_LAPS")
      [ "$RACE_MODE" = sprint ] || [ "$(kv "$f" laps_done)" = "$RACE_LAPS" ] || why+=("$who counted $(kv "$f" laps_done) laps, not $RACE_LAPS")
      slots="$slots $(kv "$f" grid_slot)"
      [ "$(kv "$f" line_place)" = "$(kv "$f" result_place)" ] \
        || awk -v g="$(kv "$f" neighbour_gap_ms)" 'BEGIN { exit !(g == g + 0 && g < 400) }' \
        || why+=("$who: the live order said place $(kv "$f" line_place) at the line, the results $(kv "$f" result_place) ($(kv "$f" neighbour_gap_ms) ms from the next)")
    done
    [ "$(echo $slots | tr ' ' '\n' | sort -u | wc -l)" = "$players" ] || why+=("the games did not take $players different grid slots:$slots")
  fi
  local sum
  sum="go $(kv "$h" go_at_us 2> /dev/null); green host $(kv "$h" green_err_ms 2> /dev/null) ms; finish host $(kv "$h" finish_ms 2> /dev/null) (drift $(kv "$h" finish_drift_ms 2> /dev/null)) ms; held host $(kv "$h" held_ticks 2> /dev/null) ticks"
  for n in $(seq "$nclients"); do
    local cr=$d/client$n/report.txt
    sum="$sum; client$n green $(kv "$cr" green_err_ms 2> /dev/null) ms finish $(kv "$cr" finish_ms 2> /dev/null) (drift $(kv "$cr" finish_drift_ms 2> /dev/null)) ms held $(kv "$cr" held_ticks 2> /dev/null) ticks"
  done
  [ "$netem" = 1 ] && sum="$sum; $(grep -m1 '^netem:' "$d/host.log")"
  if [ ${#why[@]} = 0 ]; then
    say "$name: PASS ($sum)"
  else
    fail "$name" "$(IFS=';'; echo "${why[*]}") ($sum)"
  fi
}

# ---- the routers themselves: what each does to a game's port --------------------------------------------------
# A UDP echo on the public network (the rendezvous / relay slot, .20) names the address and port it saw. A game behind
# a cone router sees the same port from both of the echo's ports; behind a symmetric router a different one; and a
# datagram sent from another port of the echo to the game's mapped port is dropped (the router answers only the
# destination the game wrote to).
cat > "$O/echo.py" <<'EOF'
import socket, threading
other = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); other.bind(("0.0.0.0", 9002))   # no game ever writes to it
def serve(port):
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.bind(("0.0.0.0", port))
    while True:
        d, a = s.recvfrom(200)
        if d.startswith(b"ping"):
            s.sendto(("%s:%d" % a).encode(), a)
        elif d.startswith(b"poke"):   # "poke ip:port": send a datagram from port 9002 to that address
            ip, p = d.split()[1].decode().split(":")
            other.sendto(b"intruder", (ip, int(p)))
for p in (9000, 9001):
    threading.Thread(target=serve, args=(p,), daemon=True).start()
threading.Event().wait()
EOF
cat > "$O/probe.py" <<'EOF'
import socket, sys, time
echo = sys.argv[1]
s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.bind(("0.0.0.0", 5555)); s.settimeout(3)
seen = []
for p in (9000, 9001):
    s.sendto(b"ping", (echo, p)); seen.append(s.recvfrom(200)[0].decode())
print("MAP", seen[0], seen[1], flush=True)
s.sendto(b"poke %s" % seen[0].encode(), (echo, 9001))   # asks the echo's port 9002, which no game wrote to, to poke the first mapping
s.settimeout(4)
try:
    d = s.recvfrom(200)[0]
    print("GOT", d.decode(), flush=True)
except socket.timeout:
    print("GOT nothing", flush=True)
EOF
run_routers() {
  local name=routers; N=$((N + 1)); reap
  net_up || { fail "$name" "$NET_WHY"; return; }
  mkdir -p "$O/$name"
  say "$name: cone and symmetric router behaviour against a UDP echo on the public network"
  local echo="ob-online-$$-$N-echo"; CONTAINERS+=("$echo")
  "$PODMAN" run -d --rm --stop-timeout 1 --name "$echo" --network "$(net pub):ip=10.$NB.0.20" -v "$O/echo.py:/echo.py:ro" "$IMG" python3 /echo.py > /dev/null 2>&1 \
    || { fail "$name" "the echo container did not start"; return; }
  sleep 1
  local why=() kind out a b sum=""
  for kind in cone symmetric; do
    router_up "ob-online-$$-$N-r-$kind" "10.$NB.0.41" lc1 "10.$NB.1.2" "$kind" || { why+=("the $kind router did not start"); continue; }
    CONTAINERS+=("ob-online-$$-$N-p-$kind")
    out=$("$PODMAN" run --rm --stop-timeout 1 --name "ob-online-$$-$N-p-$kind" --cap-add NET_ADMIN --network "$(net lc1):ip=10.$NB.1.10" \
      -v "$O/probe.py:/probe.py:ro" "$IMG" sh -c "ip route replace default via 10.$NB.1.2; python3 /probe.py 10.$NB.0.20" 2>&1)
    echo "$out" > "$O/$name/$kind.txt"
    read -r _ a b <<< "$(grep '^MAP' <<< "$out")"
    sum="$sum; $kind: ${a:-?} ${b:-?} $(grep '^GOT' <<< "$out")"
    [ -n "$a" ] && [ -n "$b" ] || { why+=("$kind: no answer from the echo ($O/$name/$kind.txt)"); continue; }
    [ "${a%%:*}" = "10.$NB.0.41" ] || why+=("$kind: the echo saw ${a%%:*}, not the router's address")
    if [ "$kind" = cone ]; then
      [ "${a##*:}" = 5555 ] && [ "${b##*:}" = 5555 ] || why+=("cone: the game's port 5555 became ${a##*:} / ${b##*:}")
    else
      [ "${a##*:}" != "${b##*:}" ] || why+=("symmetric: the same port ${a##*:} for both destinations")
    fi
    grep -q '^GOT nothing' <<< "$out" || why+=("$kind: a datagram from another echo port reached the game behind the router")
    stop_ctr "ob-online-$$-$N-r-$kind"
  done
  stop_ctr "$echo"
  if [ ${#why[@]} = 0 ]; then say "$name: PASS (${sum#; })"; else fail "$name" "$(IFS=';'; echo "${why[*]}")"; fi
}

# ---- online off: not one socket call -------------------------------------------------------------------------------
# The game runs under gdb with a catchpoint on the socket and socketpair system calls (no strace here; ptrace by the
# parent needs no root). Counted: calls on entry. The check has two witnesses so a silent tracer cannot pass: a planted
# socket (a program that opens one) and the game with online ON must both be seen.
cat > "$O/socktrace.gdb" <<'EOF'
set pagination off
set confirm off
set debuginfod enabled off
python
import gdb
def on_stop(ev):
    if not isinstance(ev, gdb.BreakpointEvent):
        return
    rax = int(gdb.parse_and_eval("$rax")) & 0xFFFFFFFFFFFFFFFF
    if rax != 0xFFFFFFFFFFFFFFDA:   # -ENOSYS: the call's entry (the stop at its return has the result)
        return
    nr = int(gdb.parse_and_eval("$orig_rax"))
    print("SOCKETCALL %s domain=%d" % ("socket" if nr == 41 else "socketpair", int(gdb.parse_and_eval("$rdi")) & 0xFFFFFFFF))
gdb.events.stop.connect(on_stop)
end
catch syscall socket
catch syscall socketpair
run
# Keep going until the program is gone ("continue" then fails and ends the script); every stop runs the handler.
while 1
continue
end
EOF
# trace_sockets OUTFILE CMD…: runs CMD under the tracer; prints the count of socket calls it made.
trace_sockets() {
  local out=$1; shift
  timeout "${TRACE_TIMEOUT:-300}" gdb -q -batch -x "$O/socktrace.gdb" --args "$@" > "$out" 2>&1
  grep -c '^SOCKETCALL' "$out"
}
run_socket_trace() {
  local name=socket-trace d=$O/socket-trace; N=$((N + 1))
  mkdir -p "$d"
  say "$name: the game with online off makes no socket call (gdb catchpoints on socket/socketpair)"
  local why=()
  command -v gdb > /dev/null 2>&1 || { fail "$name" "gdb is not installed: the trace cannot run"; return; }
  [ -x "$NATIVE_GAME" ] || { fail "$name" "no native game: $NATIVE_GAME"; return; }
  # Witness 1: a planted socket must be seen (and so must a planted socketpair).
  local planted; planted=$(trace_sockets "$d/planted.txt" python3 -c 'import socket; socket.socket(socket.AF_INET, socket.SOCK_DGRAM)')
  [ "$planted" -ge 1 ] || why+=("the tracer did not see a planted socket ($d/planted.txt)")
  local planted2; planted2=$(trace_sockets "$d/planted2.txt" python3 -c 'import socket; socket.socketpair()')
  [ "$planted2" -ge 1 ] || why+=("the tracer did not see a planted socketpair ($d/planted2.txt)")
  local gcmd=("$HERE/home_mask.sh" run "$d/mask-on" gdb -q -batch -x "$O/socktrace.gdb" --args)
  local genv=(NFSU2_ROOT="$NFSU2_ROOT" NFSU2_HEADLESS_ONLY=1 NFSU2_AUDIO_HOST=none RUST_LOG=info)
  # Witness 2: online ON (a host) must show sockets, or the tracer is blind to the game.
  local on
  env -u DISPLAY -u WAYLAND_DISPLAY -u XDG_SESSION_TYPE XDG_RUNTIME_DIR="$O/xdg" "${genv[@]}" NFSU2_CACHE_DIR="$d/cache-on" \
    OVERBRIGHT_ONLINE_NAME=Host OVERBRIGHT_ONLINE_HOST="$d/host.id" OVERBRIGHT_ONLINE_ADVERTISE=127.0.0.1 OVERBRIGHT_ONLINE_PORT=$((PORT_BASE + 90)) \
    OB_ONLINE_TIMEOUT=6 timeout "${TRACE_TIMEOUT:-300}" "${gcmd[@]}" "$NATIVE_GAME" --flow online > "$d/on.txt" 2>&1
  on=$(grep -c '^SOCKETCALL socket domain=\(2\|10\)$' "$d/on.txt")
  [ "$on" -ge 1 ] || why+=("the game with online on showed no network socket: the tracer cannot see the game ($d/on.txt)")
  # The check: online off.
  gcmd=("$HERE/home_mask.sh" run "$d/mask-off" gdb -q -batch -x "$O/socktrace.gdb" --args)
  env -u DISPLAY -u WAYLAND_DISPLAY -u XDG_SESSION_TYPE XDG_RUNTIME_DIR="$O/xdg" "${genv[@]}" NFSU2_CACHE_DIR="$d/cache-off" \
    timeout "${TRACE_TIMEOUT:-300}" "${gcmd[@]}" "$NATIVE_GAME" --shot explore "$d/off.png" > "$d/off.txt" 2>&1
  local off; off=$(grep -c '^SOCKETCALL' "$d/off.txt")
  grep -q 'exited normally' "$d/off.txt" || why+=("the traced game did not run to its end ($d/off.txt)")
  [ "$off" = 0 ] || why+=("online off made $off socket call(s): $(grep -m3 '^SOCKETCALL' "$d/off.txt" | tr '\n' ' ')")
  "$HERE/home_mask.sh" verify "$d/mask-off" > "$d/mask-off-verify.txt" 2>&1 || why+=("the traced game wrote into the player's folders")
  if [ ${#why[@]} = 0 ]; then
    say "$name: PASS (online off: $off socket calls; witnesses: planted socket $planted, planted socketpair $planted2, online on $on)"
  else
    fail "$name" "$(IFS=';'; echo "${why[*]}")"
  fi
}

for c in $CASES; do
  case $c in
    linux-60-144) run_case "$c" 60 public 0 race linux:144:cone ;;
    linux-30-200) run_case "$c" 30 public 0 race linux:200:symmetric ;;
    # The lapped modes, three games each (the host and two clients), each driving another car (see CAR_MIX). The name is the mode,
    # the host's frame rate and the first client's.
    circuit-30-200) RACE_MODE=circuit CAR_MIX=1; run_case "$c" 30 public 0 race linux:200:symmetric linux:60:cone; RACE_MODE=${OB_ONLINE_MODE:-sprint} CAR_MIX=0 ;;
    url-60-144) RACE_MODE=url CAR_MIX=1; run_case "$c" 60 public 0 race linux:144:cone linux:30:symmetric; RACE_MODE=${OB_ONLINE_MODE:-sprint} CAR_MIX=0 ;;
    streetx-60-120) RACE_MODE=streetx CAR_MIX=1; run_case "$c" 60 public 0 race linux:120:cone linux:200:symmetric; RACE_MODE=${OB_ONLINE_MODE:-sprint} CAR_MIX=0 ;;
    wine-60-144) run_case "$c" 60 legacy 0 race wine:144:legacy ;;
    linux-netem) run_case "$c" 60 public 1 race linux:60:cone ;;
    three-games) run_case "$c" 60 public 0 race linux:144:cone linux:30:symmetric ;;
    nat-blocked) run_case "$c" 60 blocked 0 no-join linux:60:cone ;;
    nat-forwarded) run_case "$c" 60 forwarded 0 race linux:60:cone ;;
    nat-upnp)
      run_case "$c-upnp" 60 mapped:upnp 0 race linux:60:cone
      run_case "$c-natpmp" 60 mapped:natpmp 0 race linux:60:cone ;;
    nat-upnp-off) run_case "$c" 60 mapoff 0 race linux:60:cone ;;
    routers) run_routers ;;
    socket-trace) run_socket_trace ;;
    *) ck_die "unknown case $c" ;;
  esac
done
if [ ${#FAIL[@]} = 0 ]; then
  say "ONLINE_TWO_HOSTS: PASS ($(( $(date +%s) - T0 )) s)"; exit 0
fi
say "ONLINE_TWO_HOSTS: FAIL (${FAIL[*]}) ($(( $(date +%s) - T0 )) s)"; exit 1
