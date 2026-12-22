#!/bin/bash
# Online play between machines, stood in for by container networks on this one (docs/playing/online.md,
# docs/developing/ob-server.md, docs/developing/online-test-network.md). Rootless podman only: no root, no sudo.
# The host game runs in an Ubuntu 22.04 container; each client game runs in a container behind its own router
# container (a "cone" router keeps a game's port for every destination, a "symmetric" one picks a new port per
# destination); a public network segment holds the host and the slot for the rendezvous / relay (a UDP echo today).
# The Windows client runs under Wine in a container of its own (the wine image: the host image plus WineHQ and Xvfb),
# behind a router like the Linux clients (#709). Every game is the developer harness's `--flow online` (crates/ob-game-dev/src/dev/flow/online.rs): the host waits for
# the others, picks a race (OB_ONLINE_MODE, default sprint), all are held for the server's go time, an AI driver takes
# each car to the finish, and each writes a report when the results arrive.
#
#   online_two_hosts.sh OUTDIR [CASE…]
#
# Cases (default: all; name = client kind, host fps / client fps, link):
#   linux-60-144     client behind a cone router, host 60 fps, client 144 fps
#   linux-30-200     client behind a symmetric router, host 30 fps, client 200 fps
#   wine-60-144      the Windows client under Wine in a container behind a cone router, host 60 fps, client 144 fps
#                    (no Wine or no display in the container is a FAIL with its reason, never a skip)
#   linux-netem      client behind a cone router, 60 / 60 fps, the host's link delayed 40 ms ± 10 ms with 2 % loss
#                    (tc netem inside the container: a FAIL when the container cannot set it, the reason in the log)
#   circuit-30-200   a Circuit of OB_ONLINE_LAPS (default 2) laps, three games: host 30 fps, clients 200 and 60 fps
#   url-60-144       the same URL race: host 60 fps, clients 144 and 30 fps
#   streetx-60-120   the same Street X race: host 60 fps, clients 120 and 200 fps
#                    (the lapped cases make each game drive another car, so the finishes are well apart)
#   drift-30-200     a Drift race of OB_ONLINE_LAPS (default 2) laps, three games: host 30 fps, clients 200 and 60 fps; each
#                    game reports its own drift score, the results list orders by score (highest first) and marks it
#                    as not checked, and every game finished (the server's score cap refused none, #726)
#   drag-60-144      a Drag race (no laps): host 60 fps, the client (cone router) 144 fps; the client's game jumps the light
#                    (OB_ONLINE_FALSE_START, the test driver's way: the original has no false-start rule) and reports
#                    "did not finish": both results lists show it so, and the host's game finishes the run
#   three-games      two clients (cone router 144 fps, symmetric router 30 fps) and the host (60 fps): three games
#   host-leaves      the host's container is stopped hard while three games roam: the named successor takes over, the other
#                    client is back within 10 s in the same room with the same code and names (#719)
#   host-leaves-mid-race  the same during a race, clients at 30 and 200 fps: both finish, their results lists agree and
#                    show the old host as "left" (#720)
#   career-host-leaves  host-leaves-mid-race with a career loaded in every game (#790): the host picks an open career
#                    event, both clients see "Counts for your career", the host is killed mid-race, both finish at the
#                    successor and both results are counted (the winner's cash went up, the career's progress changed)
#   career-no-successor  the host and one client that offers itself to nobody (OB_ONLINE_UNREACHABLE): the host is
#                    killed mid-race of a counted career event and nobody carries the room on; the client is back in
#                    career free roam, its career still loaded, nothing counted and its career's progress as it was
#   nat-blocked      the host behind a router without a forwarded port: the client cannot reach it, a passing
#                    negative check (the client must fail with a connection error, no race, no report)
#   nat-forwarded    the same, with the router forwarding the host's UDP port: the race is played (the control that
#                    shows nat-blocked fails because of the router and nothing else)
#   rendezvous       the meeting server (ob-server --rendezvous, #712) on the public network: a host behind a router
#                    that forwards its port registers from the socket it listens on, the address the meeting server
#                    returns is the router's mapped address for that socket, a joiner behind another router looks
#                    the room part up and proves the room's secret to it; a planted meeting server naming an
#                    attacker's address fails the join; lookups from one address are rate limited; the room part is
#                    gone once the host has left; behind a symmetric router the address seen is the router's port
#                    for this destination, not the listening port
#   world-16         the shared world (#759): ob-server on the public network, 16 simulated players (ob-rv-probe world,
#                    8 behind each of two cone routers) in one instance, each driving and sending its pose at the
#                    server's rate for 20 s; every player sees the 15 others and their poses; reports the server's CPU
#                    and memory and each player's bandwidth (the measure in docs/developing/online-test-network.md)
#   test-server      the test server's checklist (#783, docs/testing-an-online-test-server.md): ob-server started from a config
#                    file that pins one build (accept-build) and names a reset notice file, on the public network: the smoke
#                    case (ob-rv-probe smoke: connect, lobby, chat, race, challenge, leave; the challenge step is a printed SKIP
#                    until #778 is in) passes with the pinned build; one admin kick follows (#1079): a game joins, `ob-server admin kick`
#                    through the server's local socket with a reason, the game is shown the operator's words (naming the category),
#                    the audit log has the kick and its reason, `audit verify` says the chain is checked; another build is refused with words naming the build
#                    wanted and fails at connect; a connected game then sees the reset notice when deploy/server/
#                    wipe-test-server.sh stops the server, the identity files are gone while the server is down, the new
#                    join code is another one, the old code no longer connects, and the smoke case passes again on the new
#                    server (a deploy's smoke); no address of the test network appears in anything the game ships (the
#                    shipped-address check, scripts/checks/test_server_address.sh, is its own gate line)
#   relay            the relay (ob-server --relay, #713): host and joiner both behind SYMMETRIC routers (no forwarded port,
#                    no hole punching possible): a direct join fails, a joiner that did not look the room up gets no
#                    channel, and after a lookup three players join through the relay and sync their clocks with the host
#   nat-cone-punch   the meeting server with its relay (ob-server --relay, #714) on the public network; host (60 fps) and
#                    client (144 fps) each behind a cone router that forwards nothing; the client joins by room code:
#                    direct fails, both punch, the race runs on the punched path and the relay forwards nothing
#   relay-cone-symmetric  the same with the client behind a symmetric router: the race runs through the relay
#   relay-symmetric  host (30 fps) and client (200 fps) both behind symmetric routers: the race runs through the relay
#   punch-wine       nat-cone-punch with the Windows client under Wine (60 fps)
#   room-relay       game rooms on ob-server --game-rooms (#763) with its limits set low: four players (30, 60, 120 and
#                    200 fps; behind a cone router, a symmetric one, another cone one and on the public network) race
#                    in one game room for 30 s, everything relayed by the server: each gets the others' poses, the
#                    server's log shows nothing of theirs dropped for the bandwidth; a flooder in the room is closed for the rate while the others
#                    keep racing, a silent player is closed by the idle timeout, and the host's address cannot open a
#                    second room
#   lan-short-code   host and client on one network, no meeting server: the room code alone finds the host (the local
#                    "who hosts here" answer) and the race runs on the direct path
#   nat-upnp         the host behind a router that runs miniupnpd (UPnP and NAT-PMP, rootless in the router
#                    container) and has no forwarded port: the game, with port mapping on, asks for it, takes the
#                    router's address for its join code and races a client; run once per protocol (UPnP, then
#                    NAT-PMP); the router holds the mapping while the host runs and none after it quits (#711)
#   nat-upnp-off     the router without any such service (the port forwarded by hand): the game says the port was not
#                    opened automatically and the join code made by hand still races
#   routers          the routers themselves: the cone one keeps port 5555 to two destinations, the symmetric one does
#                    not, and an unsolicited datagram from another echo port is dropped by both
#   lan-lobby        the LAN tab's lobby (#747), two native games on this machine over loopback (no containers): with
#                    online play on, one creates a game in the lobby through Create Game's screens (#748: the name
#                    "Friday Sprint" typed, Sprint, six players, by join code), the other's lobby lists it (name, type,
#                    racers out of six, course, the lock), joins it from the list with its code, leaves, and joins again by Join code alone; the host's
#                    own list then counts both racers and names no joiner (--flow lan-lobby; the case uses ports of its
#                    own, never 27020/27021). Before the right code the guest tries a wrong one: refused, no session, the
#                    host's room untouched. Then, with both ready, the host's Start Race: an AI-driven race in both
#                    games (host 30 fps, guest 200 fps), Event Results, Continue to the LAN Lobby, Create Game and Join code
#                    again, and a second race (race again); results lists, go times, held ticks and green agree
#   lan-discovery    the lobby's question on machines with several adapters (#754): two dual-stack (IPv4 + IPv6)
#                    networks; the game answers on both, or only on one; the asking machine has two adapters with its default
#                    route out of the other one, or a VPN-like interface holding the default route; every case must list the
#                    game once at its IPv4 address (a Windows host is not covered: see docs/developing/online-test-network.md)
#   lan-lobby-three  three native games through the lobby's screens (host and two guests in other cars), two runs: host 30 and
#                    guests 120 and 200 fps, then host 200 and guests 60 and 30 fps; every game's results list is the same
#                    and each game's green falls on the go time at its own rate (#754)
#   server-world     the Online tab on a server (#775, docs/playing/online.md "The Online tab: a walk-through"): ob-server with its
#                    shared world on the public network and four games (`--flow server-world`: Online, Servers, the address typed,
#                    Refresh, Connect, the key question, Choose profile, the Online Main Menu, the shared world, Quit to Main Menu,
#                    Logoff), behind a cone router, a symmetric one, another cone one and on the public network, at 30, 60, 120 and
#                    200 fps; every game sees the three others by name in one world instance and drives; one game is a career
#                    profile (Career), three are Free Run; the fourth stays until the server is stopped, then keeps driving offline
#                    with its note; the server's log counts four entries and an empty world. Before the world every game opens the
#                    Server Lobby (--hub): all four listed; game 1 creates a lobby through Create Game's screens, game 2 joins it
#                    from the list, they chat in the room, mark Ready and race (AI-driven); games 3 and 4 watch the lobby with its
#                    racers appear and go; each then takes the lobby's Free roam button into the world; before that every game chats in the Server Lobby
#   server-challenge challenges and boards on ONE server (#781, #991): a single ob-server (shared world, Server Lobby, and its store and
#                    game folder beside them: challenges and rankings on the same address) with a seeded board, and four games
#                    (`--flow server-world` with OB_SW_CHALLENGE=1) behind a cone router, a symmetric one, another cone one and on the
#                    public network, at 30, 200, 60 and 120 fps; each reads Challenges (the trial list with the daily run) and
#                    Rankings (the same board in all four, its label, an empty board) from the Online Main Menu, enters the
#                    world, and plays a player challenge with its partner (1 with 2, 3 with 4): the first declined, the second
#                    accepted, both drive the Sprint, the server's verdict (one winner, named alike by both) ends it in free roam
#   socket-trace     online off: the game opens no socket (socktrace.py: seccomp notification on socket/socketpair) in the explore shot
#                    and in the career segment (--flow career, #784), with two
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
# $CARGO_TARGET_DIR/release/game, a dev-harness build; used by the socket trace), WINE_PACKAGE (the WineHQ
# package the wine image installs, default winehq-stable), WINE_IMAGE (use this image instead), NET_BASE (default: a free range per run from 64 + pid mod 128: the networks are 10.NB.0-3.0/24), NOJOIN_TIMEOUT (seconds a client waits in nat-blocked,
# default 40). Without LINUX_DEV_GAME / WIN_DEV_GAME both are built with scripts/release/container/build.sh --linux
# --windows --dev-harness --fast into $ONLINE_BUILD (default OUTDIR/build). PORT_BASE (default 27120): case n uses UDP
# port PORT_BASE + n.
# The player's folders: every case also checks that nothing in them changed (newer than the run's start); the socket
# trace runs under home_mask.sh. Run the script itself outside the mask (rootless podman
# needs the real user). Nothing is heard: the games run with NFSU2_AUDIO_HOST=none, the containers have no /dev/snd,
# the Wine prefix has its sound drivers off. Nothing is shown: the games are headless; Wine runs on an Xvfb inside its
# container.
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
CASES=${*:-linux-60-144 linux-30-200 circuit-30-200 drift-30-200 url-60-144 streetx-60-120 drag-60-144 wine-60-144 linux-netem three-games nat-blocked nat-forwarded nat-upnp nat-upnp-off nat-cone-punch relay-cone-symmetric relay-symmetric punch-wine lan-short-code rendezvous relay room-relay test-server routers socket-trace lan-lobby lan-lobby-three lan-discovery server-world server-challenge server-traffic server-traffic-ghost traffic-measure}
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
RV_ONLY=1
for c in $CASES; do case $c in routers | socket-trace | lan-lobby | lan-lobby-three) ;; rendezvous | relay | room-relay | world-16 | lan-discovery | test-server) ;; *) RACE_CASES=1 ;; esac; case $c in rendezvous | relay | room-relay | world-16 | lan-discovery | test-server) ;; *) RV_ONLY=0 ;; esac; done
if [ $RV_ONLY = 1 ] && [ -z "${LINUX_DEV_GAME:-}" ]; then
  # Only the meeting server and its probe are needed: a build of those alone (no game).
  B=${ONLINE_BUILD:-$O/build}
  say "building the container meeting server into $B (log $B.log)"
  ONLY_SERVER=1 JOBS=${JOBS:-8} FETCH_NETWORK=${FETCH_NETWORK:-default} "$REPO/scripts/release/container/build.sh" --linux --dev-harness --fast --no-check "$REPO" "$B" > "$B.log" 2>&1 \
    || ck_die "the container build failed ($B.log)"
  LINUX_DEV_GAME=$B/dist/linux-dev/game
elif [ $RACE_CASES = 1 ] && { [ -z "${LINUX_DEV_GAME:-}" ] || { [ -z "${WIN_DEV_GAME:-}" ] && [[ " $CASES " == *" wine-"* ]]; }; }; then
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

CONTAINERS=()
cleanup() {
  local c
  for c in "${CONTAINERS[@]}"; do "$PODMAN" rm -f -t 1 "$c" > /dev/null 2>&1; done
  for c in "${NETS[@]}"; do "$PODMAN" network rm -f "$c" > /dev/null 2>&1; done
}
trap cleanup EXIT
mkdir -p "$O/xdg"; chmod 700 "$O/xdg"

# ---- the wine image (only for wine-* cases): the host image plus WineHQ and Xvfb -------------------------------------
# Built on first use and kept by its content hash. WineHQ's own repository, because Ubuntu 22.04's Wine is too old.
WINE_PACKAGE=${WINE_PACKAGE:-winehq-stable}
WINE_IMG="" WINE_WHY=""
wine_image() {
  [ -n "$WINE_IMG" ] && return 0
  [ -n "${WINE_IMAGE:-}" ] && { WINE_IMG=$WINE_IMAGE; return 0; }   # an image of your own (the check of the failure path uses one without Wine)
  local wcf=$O/Containerfile.wine wi
  cat > "$wcf" <<EOF
FROM $IMG
RUN dpkg --add-architecture i386 && apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \\
    ca-certificates wget gnupg xvfb xauth cabextract && mkdir -pm755 /etc/apt/keyrings \\
    && wget -q -O /etc/apt/keyrings/winehq-archive.key https://dl.winehq.org/wine-builds/winehq.key \\
    && wget -q -NP /etc/apt/sources.list.d/ https://dl.winehq.org/wine-builds/ubuntu/dists/jammy/winehq-jammy.sources \\
    && apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --install-recommends $WINE_PACKAGE \\
    && rm -rf /var/lib/apt/lists/*
EOF
  wi=localhost/overbright-online-wine:$(sha256sum "$wcf" | cut -c1-12)
  if ! "$PODMAN" image exists "$wi"; then
    say "building image $wi (WineHQ $WINE_PACKAGE; log $O/image-wine.log)"
    "$PODMAN" build -q -t "$wi" -f "$wcf" "$O" > "$O/image-wine.log" 2>&1 \
      || { WINE_WHY="the wine image did not build, so the Windows client cannot run ($O/image-wine.log)"; return 1; }
  fi
  WINE_IMG=$wi
}
# The command a Windows client container runs: an Xvfb on :99, a prefix on the mounted work folder, then the game under
# Wine. Each step that can fail prints a line starting WINE-FAIL, which the case turns into the failure reason.
WINE_RUN='command -v wine > /dev/null 2>&1 || { echo "WINE-FAIL: wine is not installed in the container"; exit 97; }
command -v Xvfb > /dev/null 2>&1 || { echo "WINE-FAIL: Xvfb is not installed in the container"; exit 97; }
Xvfb :99 -screen 0 1280x720x24 -nolisten tcp > /work/xvfb.log 2>&1 &
for _ in $(seq 50); do [ -S /tmp/.X11-unix/X99 ] && break; sleep 0.2; done
[ -S /tmp/.X11-unix/X99 ] || { echo "WINE-FAIL: the display (Xvfb) did not start: $(head -c 300 /work/xvfb.log)"; exit 97; }
export DISPLAY=:99 WINEPREFIX=/work/prefix WINEDEBUG=-all WINEDLLOVERRIDES="mscoree=;mshtml=;winealsa.drv=;winepulse.drv=;wineoss.drv=;winecoreaudio.drv="
wineboot -u > /work/wineboot.log 2>&1 || { echo "WINE-FAIL: wineboot failed: $(tail -c 300 /work/wineboot.log)"; exit 97; }
wine reg add "HKCU\\Software\\Wine\\Drivers" /v Graphics /d x11 /f >> /work/wineboot.log 2>&1
wine reg add "HKCU\\Software\\Wine\\Drivers" /v Audio /d "" /f >> /work/wineboot.log 2>&1
exec wine /ob/game.exe --flow online'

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
# Without NET_BASE each run takes a free range of its own: from 64 + (pid mod 128) on, the next 10.NB that podman
# accepts (it refuses a subnet another network holds), so two runs at once never share a network.
NB=${NET_BASE:-$((64 + $$ % 128))}
# miniupnpd refuses a private address as the router's own, so a router that runs it gets this public-format address as
# an alias on its outside interface (nothing outside the test network is ever reached) and every router routes to it.
# Set from the range net_up settles on (unless MAP_EXT is given).
MAP_EXT_SET=${MAP_EXT:-}
MAP_EXT=${MAP_EXT:-11.$NB.0.43}
NETS=()
net_up() {
  [ -n "${NET_READY:-}" ] && return 0
  local n tries=0
  while :; do
    local ok=1
    for n in pub:0 lc1:1 lc2:2 lh:3; do
      local flag=--internal; [ "${n%%:*}" = pub ] && flag=
      if "$PODMAN" network create $flag --subnet "10.$NB.${n##*:}.0/24" "ob-online-$$-${n%%:*}" > "$O/net-${n%%:*}.log" 2>&1; then
        NETS+=("ob-online-$$-${n%%:*}")
      else ok=0; break; fi
    done
    [ $ok = 1 ] && break
    # Taken (another run or network holds the range): give back what this try made and move on, unless NET_BASE fixed it.
    local x; for x in "${NETS[@]}"; do "$PODMAN" network rm -f "$x" > /dev/null 2>&1; done; NETS=()
    tries=$((tries + 1))
    if [ -n "${NET_BASE:-}" ] || [ $tries -ge 128 ] || ! grep -qi 'already used\|overlap\|in use' "$O/net-${n%%:*}.log"; then
      NET_WHY="could not create the test network ${n%%:*} (10.$NB.${n##*:}.0/24; set NET_BASE for a free range): $(head -c 200 "$O/net-${n%%:*}.log")"; return 1
    fi
    NB=$(( (NB - 64 + 1) % 128 + 64 ))
  done
  [ -n "$MAP_EXT_SET" ] || MAP_EXT=11.$NB.0.43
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
# router that maps the game's UDP port).
# CLIENTTOPO: cone | symmetric (behind that kind of router), direct (on the public network).
# KIND: linux or wine (the Windows game under Wine, in the wine image).
# EXPECT: race (every game reaches the results) or no-join (the clients cannot reach the host: a passing negative check).
FAIL=() N=0
# kv FILE KEY: a report's value
kv() { sed -n "s/^$2=//p" "$1" | head -1; }
# fail NAME REASON: a case that cannot run or does not hold is a failure, never a skip
fail() { say "$1: FAIL ($2)"; FAIL+=("$1"); }
RACE_MODE=${OB_ONLINE_MODE:-sprint}
RACE_LAPS=${OB_ONLINE_LAPS:-2}
# FALSE_START: the games (0 the host, 1.. the clients) whose test driver forces a false start (a "did not finish" report).
FALSE_START=""
fs_env() { [[ " $FALSE_START " == *" $1 "* ]] && echo 1 || echo 0; }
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
  local spec
  net_up || { fail "$name" "$NET_WHY"; return; }
  local hname="ob-online-$$-$N-host" rname=""
  local hnet=() hip adv pre=":" rvenv=() rvlog="" henv=()
  case $htopo in
    cone-rv | symmetric-rv)
      # A meeting server with its relay on the public network; the host behind a router that forwards nothing.
      RV_DIR=${RV_BIN_DIR:-$(dirname "$LINUX_DEV_GAME")}
      [ -x "$RV_DIR/ob-server" ] || { fail "$name" "no ob-server in $RV_DIR (the container build puts it in dist/linux-dev)"; return; }
      rvlog=$d/rv.log; CONTAINERS+=("ob-online-$$-$N-rv")
      rv_ctr "ob-online-$$-$N-rv" pub "10.$NB.0.20" : /ob/ob-server --relay --port 27032 > "$rvlog" 2>&1 &
      rv_wait "$rvlog" 'listening on' 60 || { fail "$name" "the meeting server did not start ($rvlog)"; return; }
      rvenv=(-e OVERBRIGHT_ONLINE_RENDEZVOUS="10.$NB.0.20:27032")
      rname="ob-online-$$-$N-rh"
      router_up "$rname" "10.$NB.0.43" lh "10.$NB.3.2" "${htopo%-rv}" \
        || { fail "$name" "the host's router did not start (podman logs $rname)"; return; }
      hnet=(--network "$(net lh):ip=10.$NB.3.10"); adv=10.$NB.0.43; pre="ip route replace default via 10.$NB.3.2" ;;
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
  # A Windows client first makes its Wine prefix, which takes minutes on a busy disk: the host waits for it longer
  # than its default 600 s (the prefix's set-up is not under test).
  local htmo=()
  [[ " ${clients[*]}" == *" wine:"* ]] && htmo=(-e OB_ONLINE_TIMEOUT="${WINE_HOST_TIMEOUT:-1800}")
  local cenvc=(-e NFSU2_ROOT=/game -e NFSU2_CACHE_DIR=/work/cache -e NFSU2_HEADLESS_ONLY=1 -e NFSU2_AUDIO_HOST=none -e RUST_LOG=info
    -e OB_ONLINE_PLAYERS="$players" -e OB_ONLINE_MODE="$RACE_MODE" -e OB_ONLINE_LAPS="$RACE_LAPS" -e OB_ONLINE_REPORT=/work/report.txt)
  "$PODMAN" run --rm --stop-timeout 1 --name "$hname" --cap-add NET_ADMIN "${hnet[@]}" \
    -v "$NFSU2_ROOT:/game:ro" -v "$LINUX_DEV_GAME:/ob/game:ro" -v "$d/host:/work" "${cenvc[@]}" \
    -e OVERBRIGHT_ONLINE_NAME=Host -e OVERBRIGHT_ONLINE_HOST=/work/host.id ${adv:+-e OVERBRIGHT_ONLINE_ADVERTISE="$adv"} "${henv[@]}" \
    -e OVERBRIGHT_ONLINE_PORT="$port" -e OB_ONLINE_FPS="$hfps" "${rvenv[@]}" "${htmo[@]}" -e OB_ONLINE_CAR="$(car_of 0)" -e OB_ONLINE_FALSE_START="$(fs_env 0)" \
    "$IMG" sh -c "$pre; $net_cmd; exec /ob/game --flow online" > "$d/host.log" 2>&1 &
  local hpid=$!
  local code=""
  for _ in $(seq 600); do
    # A LAN join takes the room code alone (the host found by its answer on the local network); a join through the
    # meeting server gets the room code as the join code.
    if [ "$expect" = race-lan ]; then code=$(sed -n 's/^online: room code //p' "$d/host.log" 2> /dev/null | head -1)
    else code=$(sed -n 's/^online: join code //p' "$d/host.log" 2> /dev/null | head -1); fi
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
      wine_image || { fail "$name" "$WINE_WHY"; stop_ctr "$hname"; wait "$hpid" 2> /dev/null; return; }
      clname="ob-online-$$-$N-c$n"; CONTAINERS+=("$clname")
      # The Windows game sees the container's folders as Z:\ paths; its environment is the container's.
      "$PODMAN" run --rm --stop-timeout 1 --name "$clname" --cap-add NET_ADMIN "${cnet[@]}" \
        -v "$NFSU2_ROOT:/game:ro" -v "$WIN_DEV_GAME:/ob/game.exe:ro" -v "$cd:/work" \
        -e NFSU2_ROOT='Z:\game' -e NFSU2_CACHE_DIR='Z:\work\cache' -e OB_ONLINE_REPORT='Z:\work\report.txt' \
        -e TMP='Z:\work\tmp' -e TEMP='Z:\work\tmp' -e NFSU2_HEADLESS_ONLY=1 -e NFSU2_AUDIO_HOST=none -e RUST_LOG=info \
        -e OB_ONLINE_PLAYERS="$players" -e OB_ONLINE_MODE="$RACE_MODE" -e OB_ONLINE_LAPS="$RACE_LAPS" -e OB_ONLINE_CAR="$(car_of "$n")" \
        -e OVERBRIGHT_ONLINE_NAME="$cname" -e OVERBRIGHT_ONLINE_JOIN="$code" -e OB_ONLINE_FPS="$cfps" "${rvenv[@]}" \
        "$WINE_IMG" sh -c "$gw; mkdir -p /work/tmp /work/cache; $WINE_RUN" > "$d/client$n.log" 2>&1 &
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
        -e OVERBRIGHT_ONLINE_NAME="$cname" -e OVERBRIGHT_ONLINE_JOIN="$code" -e OB_ONLINE_FPS="$cfps" "${rvenv[@]}" -e OB_ONLINE_CAR="$(car_of "$n")" -e OB_ONLINE_FALSE_START="$(fs_env "$n")" \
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
    grep -q '^WINE-FAIL' "$d/client$n.log" 2> /dev/null && why+=("client $n: $(grep -m1 '^WINE-FAIL' "$d/client$n.log" | cut -c1-300)")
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
      [ "$who" = host ] || diff <(grep '^result=' "$h") <(grep '^result=' "${f}") > /dev/null || why+=("the results lists differ ($who)")
      # A game that forced a false start reported "did not finish" before the green: no green, no line crossed, no time.
      [ "$(kv "$f" did_not_finish)" = 1 ] && continue
      awk -v g="$(kv "$f" green_err_ms)" 'BEGIN { exit !(g == g + 0 && g >= -5 && g <= 1000 / 60 + 5) }' \
        || why+=("$who green $(kv "$f" green_err_ms) ms from the go time (longest frame $(kv "$f" longest_hold_frame_ms) ms)")
      awk -v d="$(kv "$f" finish_drift_ms)" 'BEGIN { if (d < 0) d = -d; exit !(d == d + 0 && d <= 250) }' \
        || why+=("$who crossed the line at $(kv "$f" crossed_ms) ms race time, $(kv "$f" crossed_server_ms) ms on the server clock")
      awk -v a="$(kv "$f" finish_ms)" -v b="$(kv "$f" crossed_ms)" 'BEGIN { d = a - b; if (d < 0) d = -d; exit !(d <= 17) }' \
        || why+=("$who reported $(kv "$f" finish_ms) ms for a crossing at $(kv "$f" crossed_ms) ms")
    done
    local nfs; nfs=$(wc -w <<< "$FALSE_START")
    [ "$(grep -c '^result=.*|Finished|' "$h")" = "$((players - nfs))" ] || why+=("not $((players - nfs)) finished lines: $(grep '^result=' "$h" | tr '\n' ' ')")
    # Every forced false start is a "did not finish" line, with no time, in the host's list and in each client's.
    [ "$(grep -c '^result=.*|DidNotFinish|-$' "$h")" = "$nfs" ] || why+=("not $nfs did-not-finish lines: $(grep '^result=' "$h" | tr '\n' ' ')")
    for r in "${reps[@]}"; do
      who=${r%%:*}; f=${r#*:}
      [ "$(grep -c '^result=.*|DidNotFinish|-$' "$f")" = "$nfs" ] || why+=("$who's results list has not $nfs did-not-finish lines")
    done
    # The path each client took, and what the relay carried (its last line: forwarded packets).
    local want="" fwd
    case $expect in race-punched) want=punched ;; race-relayed) want=relayed ;; race-lan) want=direct ;; esac
    if [ -n "$want" ]; then
      for n in $(seq "$nclients"); do
        [ "$(kv "$d/client$n/report.txt" path)" = "$want" ] || why+=("client $n took the path '$(kv "$d/client$n/report.txt" path)', not $want")
      done
    fi
    # The status line the game shows (and the launcher's page) names the path the case forces.
    local wantword="" wantroute=""
    case $expect in
      race-punched) wantword="punched through the routers"; wantroute=punched ;;
      race-relayed) wantword="relayed"; wantroute=relayed ;;
      race-lan) wantword="local network"; wantroute=local ;;
    esac
    if [ -n "$wantroute" ]; then
      for n in $(seq "$nclients"); do
        [ "$(kv "$d/client$n/report.txt" route)" = "$wantroute" ] || why+=("client $n's status route is '$(kv "$d/client$n/report.txt" route)', not $wantroute")
        grep -q "^status=Connected, $wantword" "$d/client$n/report.txt" || why+=("client $n's status line is '$(kv "$d/client$n/report.txt" status)', not 'Connected, $wantword...'")
      done
    fi
    if [ -n "$rvlog" ]; then
      fwd=$(sed -n 's/^relay: .* forwarded=\([0-9]*\) .*/\1/p' "$rvlog" | tail -1)
      case $expect in
        race-punched) [ "${fwd:-0}" = 0 ] || why+=("the relay forwarded $fwd packets of a punched race ($rvlog)") ;;
        race-relayed) [ "${fwd:-0}" -gt 100 ] || why+=("the relay forwarded only ${fwd:-0} packets of a relayed race ($rvlog)") ;;
      esac
    fi
    # The mode: every game ran the mode asked for, a lapped mode its laps (counted by the game's own lap code, the
    # laps the setup named), each game on its own grid slot, and the live order's place at the line is the place the
    # server's results give (a finish within 400 ms of another's may be seen either way: the results are final).
    local slots=""
    for r in "${reps[@]}"; do
      who=${r%%:*}; f=${r#*:}
      [ "$(kv "$f" mode)" = "$RACE_MODE" ] || why+=("$who raced $(kv "$f" mode), not $RACE_MODE")
      # Sprint and Drag are one run of the track: one lap, not the lapped modes' OB_ONLINE_LAPS.
      [ "$RACE_MODE" = sprint ] || [ "$RACE_MODE" = drag ] || [ "$(kv "$f" laps)" = "$RACE_LAPS" ] || why+=("$who ran $(kv "$f" laps) laps, not $RACE_LAPS")
      [ "$RACE_MODE" = sprint ] || [ "$RACE_MODE" = drag ] || [ "$(kv "$f" laps_done)" = "$RACE_LAPS" ] || why+=("$who counted $(kv "$f" laps_done) laps, not $RACE_LAPS")
      slots="$slots $(kv "$f" grid_slot)"
      if [ "$RACE_MODE" = drift ]; then
        # A score race has no live order. The score this game reported is its line of the results.
        [ "$(kv "$f" score)" = "$(kv "$f" result_score)" ] && [ "$(kv "$f" score)" != - ] \
          || why+=("$who reported score $(kv "$f" score), the results list gives it $(kv "$f" result_score)")
        continue_checks=0
      else continue_checks=1; fi
      [ "$continue_checks" = 0 ] || [ "$(kv "$f" did_not_finish)" = 1 ] \
        || [ "$(kv "$f" line_place)" = "$(kv "$f" result_place)" ] \
        || awk -v g="$(kv "$f" neighbour_gap_ms)" 'BEGIN { exit !(g == g + 0 && g < 400) }' \
        || why+=("$who: the live order said place $(kv "$f" line_place) at the line, the results $(kv "$f" result_place) ($(kv "$f" neighbour_gap_ms) ms from the next)")
    done
    if [ "$RACE_MODE" = drift ]; then
      # Highest score first.
      grep '^result=' "$h" | awk -F'|' '{ print $4 }' | sort -rn -c 2> /dev/null || why+=("the results are not in score order: $(grep '^result=' "$h" | tr '\n' ' ')")
    fi
    [ "$(echo $slots | tr ' ' '\n' | sort -u | wc -l)" = "$players" ] || why+=("the games did not take $players different grid slots:$slots")
  fi
  local sum
  sum="go $(kv "$h" go_at_us 2> /dev/null); green host $(kv "$h" green_err_ms 2> /dev/null) ms; finish host $(kv "$h" finish_ms 2> /dev/null) (drift $(kv "$h" finish_drift_ms 2> /dev/null)) ms; held host $(kv "$h" held_ticks 2> /dev/null) ticks"
  for n in $(seq "$nclients"); do
    local cr=$d/client$n/report.txt
    sum="$sum; client$n green $(kv "$cr" green_err_ms 2> /dev/null) ms finish $(kv "$cr" finish_ms 2> /dev/null) (drift $(kv "$cr" finish_drift_ms 2> /dev/null)) ms held $(kv "$cr" held_ticks 2> /dev/null) ticks"
  done
  [ "$netem" = 1 ] && sum="$sum; $(grep -m1 '^netem:' "$d/host.log")"
  for n in $(seq "$nclients"); do sum="$sum; client$n path $(kv "$d/client$n/report.txt" path 2> /dev/null)"; done
  [ -n "$rvlog" ] && sum="$sum; relay forwarded $(sed -n 's/^relay: .* forwarded=\([0-9]*\) .*/\1/p' "$rvlog" | tail -1) packets"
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

# ---- the meeting server (rendezvous) ------------------------------------------------------------------------------
# ob-server --rendezvous runs on the public network (.20); the games are ob-rv-probe, which starts the game's own server
# (ob_server::Server, the code that listens in Host game) on a fixed UDP port with the meeting server set, so it
# registers from the very socket it listens on. The host's router forwards that port (cone: keeps the port for every
# destination), so the address the meeting server sees must be the router's address and that port, and a joiner behind
# another router can look it up and prove the room's secret to it.
rv_wait() { # rv_wait FILE PATTERN SECONDS
  local _
  for _ in $(seq $(($3 * 5))); do grep -q "$2" "$1" 2> /dev/null && return 0; sleep 0.2; done
  return 1
}
rv_ctr() { # rv_ctr NAME NET IP GATEWAYCMD CMD…: a container with the test binaries, in the foreground (call with &)
  local name=$1 netw=$2 ip=$3 gw=$4; shift 4
  "$PODMAN" run --rm --stop-timeout 1 --name "$name" --cap-add NET_ADMIN --network "$(net "$netw"):ip=$ip" -v "$RV_DIR:/ob:ro" "$IMG" sh -c "$gw; exec $*"
}
run_rendezvous() {
  local name=rendezvous d=$O/rendezvous; N=$((N + 1)); reap
  net_up || { fail "$name" "$NET_WHY"; return; }
  mkdir -p "$d"
  RV_DIR=${RV_BIN_DIR:-$(dirname "$LINUX_DEV_GAME")}
  [ -x "$RV_DIR/ob-server" ] && [ -x "$RV_DIR/ob-rv-probe" ] || { fail "$name" "no ob-server / ob-rv-probe in $RV_DIR (the container build puts them in dist/linux-dev)"; return; }
  local port=$((PORT_BASE + 60)) rvp=27030 why=() pub="10.$NB.0" rv rogue
  rv=$pub.20:$rvp; rogue=$pub.21:$rvp
  local x
  for x in rv rogue host evil j1 j2 j3 j4; do CONTAINERS+=("ob-online-$$-$N-$x"); done   # (started in background shells: named here so the cleanup finds them)
  say "$name: meeting server on $rv; host behind a cone router (port $port forwarded), joiner behind another"
  rv_ctr "ob-online-$$-$N-rv" pub $pub.20 : /ob/ob-server --rendezvous --port $rvp > "$d/rv.log" 2>&1 &
  rv_ctr "ob-online-$$-$N-rogue" pub $pub.21 : /ob/ob-server --rendezvous --port $rvp > "$d/rogue.log" 2>&1 &
  rv_wait "$d/rv.log" 'listening on' 60 && rv_wait "$d/rogue.log" 'listening on' 60 || { fail "$name" "a meeting server did not start ($d/rv.log)"; return; }
  router_up "ob-online-$$-$N-rh" "$pub.43" lh "10.$NB.3.2" cone "$port" || { fail "$name" "the host's router did not start"; return; }
  router_up "ob-online-$$-$N-rj" "$pub.41" lc1 "10.$NB.1.2" cone || { fail "$name" "the joiner's router did not start"; return; }
  # The host: registers from its listening socket (the router forwards that port), leaves after 40 s.
  rv_ctr "ob-online-$$-$N-host" lh 10.$NB.3.10 "ip route replace default via 10.$NB.3.2" /ob/ob-rv-probe host $rv $port 40 > "$d/host.log" 2>&1 &
  local hpid=$!
  rv_wait "$d/host.log" '^REGISTERED' 40 || { fail "$name" "the host did not register ($d/host.log)"; return; }
  local line seen code room
  line=$(grep -m1 '^REGISTERED' "$d/host.log"); seen=$(sed -n 's/.* seen_as=\([^ ]*\) .*/\1/p' <<< "$line"); code=${line##*code=}
  room=$(sed -n 's/.* room=\([0-9]*\) .*/\1/p' <<< "$line")
  [ "$seen" = "$pub.43:$port" ] || why+=("the meeting server saw the host as $seen, not the router's mapped address $pub.43:$port")
  local jgw="ip route replace default via 10.$NB.1.2"
  rv_ctr "ob-online-$$-$N-j1" lc1 10.$NB.1.10 "$jgw" /ob/ob-rv-probe join $rv "$code" > "$d/join.log" 2>&1
  grep -q "^FOUND $pub.43:$port\$" "$d/join.log" || why+=("the lookup did not return the router's mapped address $pub.43:$port ($d/join.log)")
  grep -q "^PROVEN $pub.43:$port\$" "$d/join.log" || why+=("the joiner did not prove the room's secret to the found address ($d/join.log)")
  # A planted meeting server: it names an attacker's address (a game's server that wished for the same room part and
  # has a secret of its own); the join through it must fail.
  rv_ctr "ob-online-$$-$N-evil" pub $pub.50 : /ob/ob-rv-probe host $rogue $port 25 "$code" > "$d/attacker.log" 2>&1 &
  local apid=$!
  rv_wait "$d/attacker.log" '^REGISTERED' 40 || why+=("the planted host did not register ($d/attacker.log)")
  rv_ctr "ob-online-$$-$N-j2" lc1 10.$NB.1.10 "$jgw" /ob/ob-rv-probe join $rogue "$code" > "$d/join-planted.log" 2>&1
  grep -q "^FOUND $pub.50:$port\$" "$d/join-planted.log" || why+=("the planted meeting server did not name the attacker ($d/join-planted.log)")
  grep -q '^PROVEN' "$d/join-planted.log" && why+=("the join through the planted meeting server succeeded")
  grep -q "^REFUSED $pub.50:$port" "$d/join-planted.log" || why+=("the join through the planted meeting server was not refused ($d/join-planted.log)")
  # Lookups from one address are rate limited (the joiner's router address): ten at once, then refused.
  rv_ctr "ob-online-$$-$N-j3" lc1 10.$NB.1.10 "$jgw" /ob/ob-rv-probe flood $rogue "$code" 16 > "$d/flood.log" 2>&1
  local ans lim
  ans=$(sed -n 's/^FLOOD answered=\([0-9]*\) .*/\1/p' "$d/flood.log"); lim=$(sed -n 's/.*rate_limited=\([0-9]*\) .*/\1/p' "$d/flood.log")
  [ "${ans:-0}" -ge 5 ] && [ "${ans:-0}" -le 12 ] && [ "${lim:-0}" -ge 3 ] || why+=("lookups were not rate limited as set (answered ${ans:-?}, refused ${lim:-?}: $d/flood.log)")
  # The host leaves on its own after its 40 s: the room part is gone at once.
  wait "$hpid" 2> /dev/null; wait "$apid" 2> /dev/null
  grep -q '^LEAVING' "$d/host.log" || why+=("the host did not leave cleanly ($d/host.log)")
  rv_ctr "ob-online-$$-$N-j4" lc1 10.$NB.1.10 "$jgw" /ob/ob-rv-probe look $rv "$code" > "$d/look-after.log" 2>&1
  grep -q '^NOT-FOUND' "$d/look-after.log" || why+=("the room part is still listed after the host left ($d/look-after.log)")
  # Behind a symmetric router the port the meeting server sees is the router's pick for this destination, not the
  # listening port: the address it hands out is still what it saw (hole punching cannot use it, #714).
  reap
  for x in rv2 host2; do CONTAINERS+=("ob-online-$$-$N-$x"); done
  rv_ctr "ob-online-$$-$N-rv2" pub $pub.20 : /ob/ob-server --rendezvous --port $rvp > "$d/rv2.log" 2>&1 &
  router_up "ob-online-$$-$N-rs" "$pub.43" lh "10.$NB.3.2" symmetric || why+=("the symmetric router did not start")
  rv_wait "$d/rv2.log" 'listening on' 60 || why+=("the second meeting server did not start")
  rv_ctr "ob-online-$$-$N-host2" lh 10.$NB.3.10 "ip route replace default via 10.$NB.3.2" /ob/ob-rv-probe host $rv $port 2 > "$d/host-sym.log" 2>&1
  local sseen; sseen=$(sed -n 's/^REGISTERED .* seen_as=\([^ ]*\) .*/\1/p' "$d/host-sym.log" | head -1)
  { [ -n "$sseen" ] && [ "${sseen%%:*}" = "$pub.43" ] && [ "${sseen##*:}" != "$port" ]; } \
    || why+=("symmetric: expected the router's address with a port other than $port, saw '${sseen:-nothing}' ($d/host-sym.log)")
  if [ ${#why[@]} = 0 ]; then
    say "$name: PASS (host seen as $seen = the router's mapped address; found and proven by a joiner behind another router; planted meeting server refused; $ans lookups answered then $lim refused; gone after the host left; symmetric router: seen as $sseen)"
  else
    fail "$name" "$(IFS=';'; echo "${why[*]}")"
  fi
}

# ---- the relay ------------------------------------------------------------------------------------------------------
# ob-server --relay on the public network (.20). The host (ob-rv-probe host ... relay) and the joiners sit behind
# symmetric routers: the host's router forwards nothing and picks a new port for each destination, so nobody can reach
# the host directly and hole punching cannot work. Everything has to go through the relay, which the host reaches from
# the very socket it registered with.
run_relay() {
  local name=relay d=$O/relay; N=$((N + 1)); reap
  net_up || { fail "$name" "$NET_WHY"; return; }
  mkdir -p "$d"
  RV_DIR=${RV_BIN_DIR:-$(dirname "$LINUX_DEV_GAME")}
  [ -x "$RV_DIR/ob-server" ] && [ -x "$RV_DIR/ob-rv-probe" ] || { fail "$name" "no ob-server / ob-rv-probe in $RV_DIR (the container build puts them in dist/linux-dev)"; return; }
  local port=$((PORT_BASE + 61)) rvp=27031 why=() pub="10.$NB.0" rv x
  rv=$pub.20:$rvp
  for x in rv host j1 j2 j3 j4; do CONTAINERS+=("ob-online-$$-$N-$x"); done
  say "$name: relay on $rv; host and joiners each behind a symmetric router"
  rv_ctr "ob-online-$$-$N-rv" pub $pub.20 : /ob/ob-server --relay --port $rvp > "$d/rv.log" 2>&1 &
  rv_wait "$d/rv.log" 'listening on' 60 || { fail "$name" "the relay did not start ($d/rv.log)"; return; }
  grep -q 'relay on' "$d/rv.log" || why+=("the server did not say the relay is on ($d/rv.log)")
  router_up "ob-online-$$-$N-rh" "$pub.43" lh "10.$NB.3.2" symmetric || { fail "$name" "the host's router did not start"; return; }
  router_up "ob-online-$$-$N-rj" "$pub.41" lc1 "10.$NB.1.2" symmetric || { fail "$name" "the joiner's router did not start"; return; }
  router_up "ob-online-$$-$N-rk" "$pub.42" lc2 "10.$NB.2.2" symmetric || { fail "$name" "the second joiner's router did not start"; return; }
  rv_ctr "ob-online-$$-$N-host" lh 10.$NB.3.10 "ip route replace default via 10.$NB.3.2" /ob/ob-rv-probe host $rv $port 70 relay > "$d/host.log" 2>&1 &
  local hpid=$!
  rv_wait "$d/host.log" '^REGISTERED' 40 || { fail "$name" "the host did not register ($d/host.log)"; return; }
  local line code seen
  line=$(grep -m1 '^REGISTERED' "$d/host.log"); code=${line##*code=}; seen=$(sed -n 's/.* seen_as=\([^ ]*\) .*/\1/p' <<< "$line")
  [ "${seen%%:*}" = "$pub.43" ] && [ "${seen##*:}" != "$port" ] || why+=("the host was not behind a symmetric router (seen as $seen)")
  local jgw="ip route replace default via 10.$NB.1.2" kgw="ip route replace default via 10.$NB.2.2"
  # 1. A joiner that did not look the room up gets no channel (from another address, so no lookup of its own).
  rv_ctr "ob-online-$$-$N-j2" lc2 10.$NB.2.10 "$kgw" /ob/ob-rv-probe relay-nolookup $rv "$code" > "$d/nolookup.log" 2>&1
  grep -q '^RELAY-REFUSED.*looked the room up' "$d/nolookup.log" || why+=("a joiner without a lookup was not refused with the relay's reason ($d/nolookup.log)")
  # 2. Direct: the address the meeting server hands out is the host's router mapping for the meeting server only; a
  # joiner behind another router cannot reach it, with or without the secret.
  rv_ctr "ob-online-$$-$N-j3" lc1 10.$NB.1.10 "$jgw" /ob/ob-rv-probe join $rv "$code" > "$d/join-direct.log" 2>&1
  grep -q '^PROVEN' "$d/join-direct.log" && why+=("a direct join behind symmetric routers worked, so this case does not need the relay ($d/join-direct.log)")
  # 3. Through the relay: three players, after the lookup.
  rv_ctr "ob-online-$$-$N-j1" lc1 10.$NB.1.10 "$jgw" /ob/ob-rv-probe relay-join $rv "$code" 3 > "$d/join-relay.log" 2>&1
  grep -q '^RELAY-JOINED n=3' "$d/join-relay.log" || why+=("three joiners did not get through the relay ($d/join-relay.log)")
  wait "$hpid" 2> /dev/null
  grep -q '^LEAVING' "$d/host.log" || why+=("the host did not leave cleanly ($d/host.log)")
  if [ ${#why[@]} = 0 ]; then
    say "$name: PASS (host and joiners behind symmetric routers: direct join failed, no channel without a lookup, three players joined and synced their clocks through the relay)"
  else
    fail "$name" "$(IFS=';'; echo "${why[*]}")"
  fi
}

# ---- game rooms relayed by the server (#763) ------------------------------------------------------------------------
# ob-server --game-rooms on the public network (.20) with low limits: 4 KiB/s per player, 1024-byte messages, a 10 s
# idle timeout, one room per address. The players are ob-rv-probe room-* (the room protocol as the game speaks it, with
# poses paced as the game's client paces them at its frame rate); none can reach another, all go through the server.
run_room_relay() {
  local name=room-relay d=$O/room-relay; N=$((N + 1)); reap
  net_up || { fail "$name" "$NET_WHY"; return; }
  mkdir -p "$d"
  RV_DIR=${RV_BIN_DIR:-$(dirname "$LINUX_DEV_GAME")}
  [ -x "$RV_DIR/ob-server" ] && [ -x "$RV_DIR/ob-rv-probe" ] || { fail "$name" "no ob-server / ob-rv-probe in $RV_DIR (the container build puts them in dist/linux-dev)"; return; }
  local sp=27033 why=() pub="10.$NB.0" x secs=30 kib=4
  for x in srv host j1 j2 j3 flood silent again; do CONTAINERS+=("ob-online-$$-$N-$x"); done
  say "$name: ob-server --game-rooms on $pub.20:$sp, $kib KiB/s per player, idle 10 s, one room per address"
  rv_ctr "ob-online-$$-$N-srv" pub $pub.20 : /ob/ob-server --game-rooms --port $sp --advertise $pub.20 --player-bandwidth $kib \
    --max-message 1024 --idle-timeout 10 --rooms-per-address 1 > "$d/server.log" 2>&1 &
  rv_wait "$d/server.log" '^join code: ' 60 || { fail "$name" "the server did not start ($d/server.log)"; return; }
  local jc; jc=$(sed -n 's/^join code: //p' "$d/server.log" | head -1)
  router_up "ob-online-$$-$N-rh" "$pub.43" lh "10.$NB.3.2" cone || { fail "$name" "the host's router did not start"; return; }
  router_up "ob-online-$$-$N-r1" "$pub.41" lc1 "10.$NB.1.2" symmetric || { fail "$name" "a router did not start"; return; }
  router_up "ob-online-$$-$N-r2" "$pub.42" lc2 "10.$NB.2.2" cone || { fail "$name" "a router did not start"; return; }
  local hgw="ip route replace default via 10.$NB.3.2" g1="ip route replace default via 10.$NB.1.2" g2="ip route replace default via 10.$NB.2.2"
  rv_ctr "ob-online-$$-$N-host" lh 10.$NB.3.10 "$hgw" /ob/ob-rv-probe room-host "$jc" $((secs + 6)) 30 > "$d/host.log" 2>&1 &
  local hpid=$!
  rv_wait "$d/host.log" '^GAME code=' 30 || { fail "$name" "no game was created ($d/host.log)"; return; }
  local gc; gc=$(sed -n 's/^GAME code=//p' "$d/host.log" | head -1)
  rv_ctr "ob-online-$$-$N-j1" lc1 10.$NB.1.10 "$g1" /ob/ob-rv-probe room-join "$jc" "$gc" $secs 60 > "$d/p60.log" 2>&1 &
  local p1=$!
  rv_ctr "ob-online-$$-$N-j2" lc2 10.$NB.2.10 "$g2" /ob/ob-rv-probe room-join "$jc" "$gc" $secs 120 > "$d/p120.log" 2>&1 &
  local p2=$!
  rv_ctr "ob-online-$$-$N-j3" pub $pub.30 : /ob/ob-rv-probe room-join "$jc" "$gc" $secs 200 > "$d/p200.log" 2>&1 &
  local p3=$!
  sleep 3
  # The host's address has its one room: a second is refused.
  rv_ctr "ob-online-$$-$N-again" lh 10.$NB.3.11 "$hgw" /ob/ob-rv-probe room-create "$jc" > "$d/again.log" 2>&1
  grep -q '^CREATE-REFUSED TooManyGames' "$d/again.log" || why+=("a second room from the host's address was not refused ($d/again.log)")
  # A flooder and a silent player join the race.
  rv_ctr "ob-online-$$-$N-flood" pub $pub.31 : /ob/ob-rv-probe room-flood "$jc" "$gc" 20 > "$d/flood.log" 2>&1 &
  local pf=$!
  rv_ctr "ob-online-$$-$N-silent" pub $pub.32 : /ob/ob-rv-probe room-silent "$jc" "$gc" 20 > "$d/silent.log" 2>&1 &
  local ps=$!
  wait "$hpid" "$p1" "$p2" "$p3" "$pf" "$ps" 2> /dev/null
  grep -q 'KICKED RateLimit' "$d/flood.log" || why+=("the flooder was not closed for the rate ($d/flood.log)")
  grep -q 'KICKED Timeout' "$d/silent.log" || why+=("the silent player was not closed by the idle timeout ($d/silent.log)")
  local f st sum="" players
  # The honest players' numbers: each got each other honest player's poses, each stayed to the end; their QUIC bytes
  # up (acknowledgements of the relayed poses included) are shown.
  for f in host p60 p120 p200; do
    st=$(grep '^ROOM-STATS' "$d/$f.log" | tail -1)
    [ -n "$st" ] || { why+=("$f wrote no numbers ($d/$f.log)"); continue; }
    local sent up s end got n_from
    sent=$(sed -n 's/.* sent=\([0-9]*\).*/\1/p' <<< "$st"); up=$(sed -n 's/.* up_bytes=\([0-9]*\).*/\1/p' <<< "$st")
    s=$(sed -n 's/.* secs=\([0-9.]*\).*/\1/p' <<< "$st"); end=$(sed -n 's/.* end=\(.*\)/\1/p' <<< "$st")
    got=$(sed -n 's/.* got=\([^ ]*\).*/\1/p' <<< "$st")
    [ "$end" = stayed ] || why+=("$f did not stay to the end ($end)")
    # Poses from at least the three other honest players, each at least 20 s worth at about 30 a second.
    n_from=$(tr ',' '\n' <<< "$got" | awk -F: '$2 >= 500' | wc -l)
    [ "$n_from" -ge 3 ] || why+=("$f got fewer than three players' poses through the server (got $got)")
    local rate; rate=$(awk -v u="${up:-0}" -v s="${s:-0}" 'BEGIN { if (s > 0) printf "%d", u / s; else print 0 }')
    sum="$sum; $f: sent $sent poses, $rate B/s up on the wire, got $got"
  done
  players=$(grep -c '^traffic: ' "$d/server.log")
  [ "$players" -ge 2 ] || why+=("the server printed no traffic lines ($d/server.log)")
  stop_ctr "ob-online-$$-$N-srv"
  # The server's own count when each connection went: the four racers (and the second room's try) lost nothing to the
  # bandwidth allowance, the flooder did.
  local clean dropped
  clean=$(grep -c 'gone: .* 0 dropped for the bandwidth' "$d/server.log"); dropped=$(grep 'gone: ' "$d/server.log" | grep -vc ' 0 dropped for the bandwidth')
  [ "$clean" -ge 5 ] || why+=("fewer than five connections went without a drop for the bandwidth ($clean; $d/server.log)")
  [ "$dropped" = 1 ] || why+=("$dropped connections lost messages to the bandwidth allowance, expected the flooder's alone ($d/server.log)")
  sum="$sum; server: $clean connections without a drop, the flooder's: $(grep 'gone: ' "$d/server.log" | grep -v ' 0 dropped for the bandwidth' | sed 's/.*gone: //' | head -1)"
  sum="$sum; server's busiest line: $(grep '^traffic: ' "$d/server.log" | sort -k2,2n -k7,7n | tail -1)"
  if [ ${#why[@]} = 0 ]; then
    say "$name: PASS (second room refused; flooder closed for the rate; silent player closed after the idle timeout${sum})"
  else
    fail "$name" "$(IFS=';'; echo "${why[*]}")${sum}"
  fi
}

# ---- the shared world (#759): 16 simulated players ------------------------------------------------------------------
# ob-server runs the world on the public network (.20); two probe containers, each behind its own cone router, put 8
# simulated players each into it (ob-rv-probe world: real QUIC clients sending poses at the server's rate). The server's
# CPU time and memory are read from its container's process (/proc) over the probes' run.
run_world() {
  local name=world-16 d=$O/world-16; N=$((N + 1)); reap
  net_up || { fail "$name" "$NET_WHY"; return; }
  mkdir -p "$d"
  RV_DIR=${RV_BIN_DIR:-$(dirname "$LINUX_DEV_GAME")}
  [ -x "$RV_DIR/ob-server" ] && [ -x "$RV_DIR/ob-rv-probe" ] || { fail "$name" "no ob-server / ob-rv-probe in $RV_DIR (the container build puts them in dist/linux-dev)"; return; }
  local wp=27033 why=() pub="10.$NB.0" secs=${WORLD_SECS:-20} x
  for x in srv rj rk p1 p2; do CONTAINERS+=("ob-online-$$-$N-$x"); done
  say "$name: ob-server world on $pub.20:$wp; 2 x 8 simulated players behind cone routers for ${secs} s"
  rv_ctr "ob-online-$$-$N-srv" pub $pub.20 : /ob/ob-server --port $wp --advertise $pub.20 --world --world-capacity 16 --world-instances 2 > "$d/server.log" 2>&1 &
  rv_wait "$d/server.log" '^join code' 60 || { fail "$name" "the server did not start ($d/server.log)"; return; }
  local code; code=$(sed -n 's/^join code: //p' "$d/server.log" | head -1)
  router_up "ob-online-$$-$N-rj" "$pub.41" lc1 "10.$NB.1.2" cone || { fail "$name" "the first router did not start"; return; }
  router_up "ob-online-$$-$N-rk" "$pub.42" lc2 "10.$NB.2.2" cone || { fail "$name" "the second router did not start"; return; }
  local spid; spid=$("$PODMAN" inspect -f '{{.State.Pid}}' "ob-online-$$-$N-srv" 2> /dev/null)
  cpu_ticks() { awk '{print $14 + $15}' "/proc/$spid/stat" 2> /dev/null || echo 0; }
  local t0 c0 t1 c1; t0=$(date +%s.%N); c0=$(cpu_ticks)
  rv_ctr "ob-online-$$-$N-p1" lc1 10.$NB.1.10 "ip route replace default via 10.$NB.1.2" /ob/ob-rv-probe world "$code" 8 "$secs" a > "$d/probe1.log" 2>&1 &
  local p1=$!
  rv_ctr "ob-online-$$-$N-p2" lc2 10.$NB.2.10 "ip route replace default via 10.$NB.2.2" /ob/ob-rv-probe world "$code" 8 "$secs" b > "$d/probe2.log" 2>&1 &
  local p2=$!
  wait "$p1" "$p2" 2> /dev/null
  t1=$(date +%s.%N); c1=$(cpu_ticks)
  local hz rss; hz=$(getconf CLK_TCK); rss=$(awk '/^VmHWM/ {print $2}' "/proc/$spid/status" 2> /dev/null)
  local cpu; cpu=$(awk -v a="$c0" -v b="$c1" -v s="$t0" -v e="$t1" -v hz="$hz" 'BEGIN { if (e > s) printf "%.1f", 100 * (b - a) / hz / (e - s); else print "?" }')
  for x in 1 2; do
    grep -q '^WORLD-OK' "$d/probe$x.log" || why+=("probe $x: not every player saw the 15 others and their poses ($d/probe$x.log)")
    grep -q '^WORLD .*instances={1: 8}.*count_seen=16\.\.16' "$d/probe$x.log" || why+=("probe $x: its players were not all in instance 1 with 16 players ($d/probe$x.log)")
  done
  grep '^WORLD ' "$d/probe1.log" "$d/probe2.log" | tee -a "$REP"
  say "$name: server cpu ${cpu}% of one core over $(awk -v s="$t0" -v e="$t1" 'BEGIN{printf "%.0f", e - s}') s (joins included), peak memory ${rss:-?} kB"
  if [ ${#why[@]} = 0 ]; then
    say "$name: PASS (16 players in one world instance behind two cone routers, every one saw the others and their poses)"
  else
    fail "$name" "$(IFS=';'; echo "${why[*]}")"
  fi
}

# ---- the test server (#783): version pinning, the smoke case after a deploy, the wipe ---------------------------------
# ob-server runs on the public network (.20) from a config file in $d/state (mounted at the same path inside, so the
# wipe script sees what the server sees): one build pinned, a reset notice file, an identity. Probes run in containers on
# the same network. The wipe script is the one operators run (deploy/server/wipe-test-server.sh), told to stop and start
# this container; its start command first records whether the identity files were gone while the server was down.
run_test_server() {
  local name=test-server d=$O/test-server; N=$((N + 1)); reap
  net_up || { fail "$name" "$NET_WHY"; return; }
  mkdir -p "$d/state"
  RV_DIR=${RV_BIN_DIR:-$(dirname "$LINUX_DEV_GAME")}
  [ -x "$RV_DIR/ob-server" ] && [ -x "$RV_DIR/ob-rv-probe" ] || { fail "$name" "no ob-server / ob-rv-probe in $RV_DIR (the container build puts them in dist/linux-dev)"; return; }
  local sp=27034 why=() pub="10.$NB.0" st="$d/state" want=0.14.0-test1 wrong=0.13.0 sctr="ob-online-$$-$N-srv"
  local notice="Test server reset: your place there is gone. Join again with the new code."
  CONTAINERS+=("$sctr" "ob-online-$$-$N-hold")
  cat > "$st/ob-server.conf" <<CONF
port = $sp
advertise = $pub.20
identity = $st/server.id
name = Test server
game-rooms
world
countdown = 3
accept-build = $want
reset-notice-file = $st/reset-notice.txt
admin-socket = $st/admin/admin.sock
CONF
  # The server's own start (a detached container) and stop, as the wipe script is told them.
  cat > "$d/start.sh" <<START
#!/bin/bash
# the state must be gone while the server is down: this line is the proof
if [ -e "$st/server.id" ] || [ -e "$st/server.id.secret" ]; then echo "STATE-LEFT" >> "$d/wipe-proof.txt"; else echo "STATE-GONE" >> "$d/wipe-proof.txt"; fi
exec "$PODMAN" run -d --rm --stop-timeout 5 --name "$sctr" --cap-add NET_ADMIN --network "$(net pub):ip=$pub.20" -v "$RV_DIR:/ob:ro" -v "$st:$st:rw" "$IMG" \\
  sh -c "exec /ob/ob-server --config $st/ob-server.conf >> $st/server.log 2>&1" > /dev/null
START
  chmod +x "$d/start.sh"
  : > "$d/wipe-proof.txt"
  bash "$d/start.sh" 2>> "$d/start.err"
  say "$name: ob-server from a config file (one build pinned, a reset notice file) on $pub.20:$sp"
  rv_wait "$st/server.log" '^join code: ' 60 || { fail "$name" "the server did not start ($st/server.log)"; return; }
  sed -i '/^STATE-/d' "$d/wipe-proof.txt"
  grep -q "test server: takes only build $want" "$st/server.log" || true
  local jc1; jc1=$(sed -n 's/^join code: //p' "$st/server.log" | tail -1)
  local sum=""
  # 1. the smoke case with the pinned build
  rv_ctr "ob-online-$$-$N-s1" pub $pub.30 : /ob/ob-rv-probe smoke "$jc1" "$want" > "$d/smoke1.log" 2>&1
  grep -q '^SMOKE-OK' "$d/smoke1.log" || why+=("the smoke case failed on the pinned build ($d/smoke1.log)")
  for step in connect lobby lobby-ready chat race leave; do
    grep -q "^SMOKE $step ok" "$d/smoke1.log" || why+=("smoke step '$step' did not pass ($d/smoke1.log)")
  done
  grep -q '^SMOKE challenge SKIP .*#778' "$d/smoke1.log" || why+=("the challenge step is not a printed SKIP naming #778 ($d/smoke1.log)")
  cat "$d/smoke1.log" | sed 's/^/test-server smoke: /' >> "$REP"
  # 2. another build is refused with the build wanted in the words
  rv_ctr "ob-online-$$-$N-s2" pub $pub.31 : /ob/ob-rv-probe smoke "$jc1" "$wrong" > "$d/smoke-wrong.log" 2>&1
  grep -q '^SMOKE-FAIL' "$d/smoke-wrong.log" && grep -q "^SMOKE connect FAIL .*takes only build $want" "$d/smoke-wrong.log" \
    || why+=("the other build was not refused with words naming $want ($d/smoke-wrong.log)")
  sum="$sum; refused build $wrong: $(sed -n 's/^SMOKE connect FAIL //p' "$d/smoke-wrong.log" | head -1)"
  # 2b. one admin kick (#1079, docs/running-a-lobby-server.md "Admin access"): a player joins, the operator kicks it with a
  # reason through `ob-server admin` on the server's local socket (run inside the server's container, as its own user),
  # the player sees the kick's words, the audit log has the line and the chain verifies
  local adm=("$PODMAN" exec "$sctr" /ob/ob-server admin --socket "$st/admin/admin.sock")
  rv_ctr "ob-online-$$-$N-kick" pub $pub.35 : /ob/ob-rv-probe hold "$jc1" "$want" 40 > "$d/kick.log" 2>&1 &
  local kpid=$!
  rv_wait "$d/kick.log" '^JOINED' 20 || why+=("the game to kick did not join ($d/kick.log)")
  "${adm[@]}" players --find Holder > "$d/admin-players.txt" 2>&1 || why+=("ob-server admin players failed ($d/admin-players.txt)")
  local kconn; kconn=$(grep -o 'conn:[0-9]*' "$d/admin-players.txt" | head -1)
  [ -n "$kconn" ] || why+=("the admin's player list does not show the joined game ($d/admin-players.txt)")
  "${adm[@]}" kick "${kconn:-conn:0}" --why cheating --reason "smoke check: kick through the admin socket" > "$d/admin-kick.txt" 2>&1 \
    || why+=("the admin kick was refused ($d/admin-kick.txt)")
  rv_wait "$d/kick.log" '^\(KICKED\|CLOSED\)' 10 || why+=("the kicked game saw nothing ($d/kick.log)")
  grep -q "^KICKED .*cheating" "$d/kick.log" || why+=("the kicked game was not shown the operator's words naming the category ($d/kick.log)")
  wait "$kpid" 2> /dev/null
  sed 's/^/test-server admin: /' "$d/admin-kick.txt" >> "$REP"
  "${adm[@]}" audit --last 10 > "$d/admin-audit.txt" 2>&1
  grep -q 'kick' "$d/admin-audit.txt" && grep -q 'smoke check: kick through the admin socket' "$d/admin-audit.txt" \
    || why+=("the audit log has no line for the kick, with its reason ($d/admin-audit.txt)")
  "${adm[@]}" audit verify > "$d/admin-verify.txt" 2>&1
  grep -q '^chain checked to #' "$d/admin-verify.txt" || why+=("the audit chain does not verify ($d/admin-verify.txt)")
  sum="$sum; admin kick: $(head -1 "$d/admin-verify.txt")"
  # 3. a game stays connected, then the wipe runs
  cp "$st/server.id.secret" "$d/secret-before" 2> /dev/null || why+=("the server kept no identity secret before the wipe")
  rv_ctr "ob-online-$$-$N-hold" pub $pub.32 : /ob/ob-rv-probe hold "$jc1" "$want" 60 > "$d/hold.log" 2>&1 &
  local hpid=$!
  rv_wait "$d/hold.log" '^JOINED' 20 || why+=("the held game did not join ($d/hold.log)")
  "$HERE/../../deploy/server/wipe-test-server.sh" --config "$st/ob-server.conf" --notice "$notice" \
    --stop-cmd "$PODMAN stop -t 5 $sctr > /dev/null" --start-cmd "bash $d/start.sh" > "$d/wipe.log" 2>&1 \
    || why+=("the wipe script failed ($d/wipe.log)")
  wait "$hpid" 2> /dev/null
  cat "$d/wipe.log" | sed 's/^/test-server wipe: /' >> "$REP"
  grep -q "^KICKED $notice\$" "$d/hold.log" || why+=("the connected game was not shown the reset notice ($d/hold.log)")
  grep -qx 'STATE-GONE' "$d/wipe-proof.txt" || why+=("the identity files were still there while the server was down ($d/wipe-proof.txt)")
  local jc2; jc2=""
  local i; for i in $(seq 100); do jc2=$(sed -n 's/^join code: //p' "$st/server.log" | tail -1); [ "$jc2" != "$jc1" ] && [ -n "$jc2" ] && break; sleep 0.2; done
  [ -n "$jc2" ] && [ "$jc2" != "$jc1" ] || why+=("the new server has no new join code ($st/server.log)")
  [ -e "$st/server.id.secret" ] && ! cmp -s "$st/server.id.secret" "$d/secret-before" || why+=("the server's secret is not new after the wipe")
  [ ! -e "$st/reset-notice.txt" ] || why+=("the notice file was left behind")
  [ -r "$st/ob-server.conf" ] || why+=("the wipe removed the config")
  # 4. the old code is dead; the new server passes the smoke case (the check after a deploy)
  rv_ctr "ob-online-$$-$N-s3" pub $pub.33 : /ob/ob-rv-probe smoke "$jc1" "$want" > "$d/smoke-old.log" 2>&1
  grep -q '^SMOKE-FAIL' "$d/smoke-old.log" || why+=("the old join code still works after the wipe ($d/smoke-old.log)")
  rv_ctr "ob-online-$$-$N-s4" pub $pub.34 : /ob/ob-rv-probe smoke "$jc2" "$want" > "$d/smoke2.log" 2>&1
  grep -q '^SMOKE-OK' "$d/smoke2.log" || why+=("the smoke case failed on the server after the wipe ($d/smoke2.log)")
  sed 's/^/test-server smoke after the wipe: /' "$d/smoke2.log" >> "$REP"
  stop_ctr "$sctr"
  if [ ${#why[@]} = 0 ]; then
    say "$name: PASS (smoke passed on the pinned build; another build refused with the build wanted; the wipe showed the connected game the notice, left no identity while the server was down, gave a new join code that the old one cannot use, and the smoke case passed again; challenge step: SKIP until #778${sum})"
  else
    fail "$name" "$(IFS=';'; echo "${why[*]}")${sum}"
  fi
}

# ---- the Online tab on a server (#775) ---------------------------------------------------------------------------------
# ob-server with the shared world on the public network (.20); four games (`--flow server-world`, crates/ob-game-dev/src/dev/flow/server_world.rs)
# each in a container: game 1 behind a cone router (30 fps), game 2 behind a symmetric router (60 fps, a career profile),
# game 3 behind another cone router (120 fps), game 4 on the public network (200 fps, the one that sees the server go).
# The games key the Online tab as a player does and report each step (OB_SW_REPORT). The address they type is the test
# network's own and appears nowhere else.
run_server_world() {
  local name=server-world d=$O/server-world; N=$((N + 1)); reap
  net_up || { fail "$name" "$NET_WHY"; return; }
  mkdir -p "$d"
  RV_DIR=${RV_BIN_DIR:-$(dirname "$LINUX_DEV_GAME")}
  [ -x "$RV_DIR/ob-server" ] || { fail "$name" "no ob-server in $RV_DIR (the container build puts it in dist/linux-dev)"; return; }
  local sp=27035 why=() pub="10.$NB.0" sctr="ob-online-$$-$N-srv" n
  local specs=("1 lc1 cone 30 0" "2 lc2 symmetric 60 1" "3 lh cone 120 0" "4 pub direct 200 0")
  CONTAINERS+=("$sctr")
  say "$name: ob-server (shared world) on $pub.20:$sp; four games: cone router 30 fps, symmetric router 60 fps (career profile), cone router 120 fps, public network 200 fps (loses the server)"
  rv_ctr "$sctr" pub $pub.20 : /ob/ob-server --port $sp --advertise $pub.20 --name TestTrack --world --world-capacity 16 --world-instances 2 --game-rooms --hub > "$d/server.log" 2>&1 &
  rv_wait "$d/server.log" '^join code' 60 || { fail "$name" "the server did not start ($d/server.log)"; return; }
  local pids=() spec
  for spec in "${specs[@]}"; do
    read -r n lan kind fps career <<< "$spec"
    local g=$d/game$n gnet gw=":" role=""
    mkdir -p "$g/id"
    if [ "$lan" = pub ]; then
      gnet=(--network "$(net pub):ip=$pub.3$n"); role=lose
    else
      router_up "ob-online-$$-$N-r$n" "$pub.4$n" "$lan" "10.$NB.$(LAN_NO "$lan").2" "$kind" \
        || { fail "$name" "game $n's $kind router did not start (podman logs ob-online-$$-$N-r$n)"; return; }
      gnet=(--network "$(net "$lan"):ip=10.$NB.$(LAN_NO "$lan").10"); gw="ip route replace default via 10.$NB.$(LAN_NO "$lan").2"
    fi
    CONTAINERS+=("ob-online-$$-$N-g$n")
    "$PODMAN" run --rm --stop-timeout 1 --name "ob-online-$$-$N-g$n" --cap-add NET_ADMIN "${gnet[@]}" \
      -v "$NFSU2_ROOT:/game:ro" -v "$LINUX_DEV_GAME:/ob/game:ro" -v "$g:/work" \
      -e NFSU2_ROOT=/game -e NFSU2_CACHE_DIR=/work/cache -e XDG_DATA_HOME=/work/data -e XDG_CONFIG_HOME=/work/config \
      -e NFSU2_HEADLESS_ONLY=1 -e NFSU2_AUDIO_HOST=none -e RUST_LOG=info \
      -e OVERBRIGHT_ONLINE_ON=1 -e OVERBRIGHT_ONLINE_NAME="Driver$n" -e OVERBRIGHT_ONLINE_IDENTITY=/work/id/host.id \
      -e OVERBRIGHT_ONLINE_SESSION=/work/id/online-session.txt -e OVERBRIGHT_ONLINE_CONNECTION=/work/id/connection.txt \
      -e OB_SW_SERVER="$pub.20:$sp" -e OB_SW_PLAYERS=4 -e OB_SW_FPS="$fps" -e OB_SW_CAREER="$career" -e OB_SW_ROLE="$role" \
      -e OB_SW_PROFILE="DRIVER$n" -e OB_SW_HUB=1 -e OB_SW_INDEX="$n" -e OB_LOBBY_CREATE="Friday Sprint|sprint|4|open" -e OB_LOBBY_GUEST_CAR=350Z -e OB_SW_HOLD="${SW_HOLD:-10}" -e OB_SW_TIMEOUT="${SW_TIMEOUT:-900}" -e OB_SW_REPORT=/work/report.txt \
      "$IMG" sh -c "$gw; exec /ob/game --flow server-world" > "$g/log.txt" 2>&1 &
    pids+=($!)
  done
  # Games 1 to 3 log off by themselves; the server is stopped once they have, and game 4 then sees it go.
  local i
  for i in 0 1 2; do wait "${pids[$i]}"; done
  stop_ctr "$sctr"
  wait "${pids[3]}"
  local n r
  for n in 1 2 3 4; do
    r=$d/game$n/report.txt
    [ -f "$r" ] || { why+=("game $n wrote no report ($d/game$n/log.txt)"); continue; }
    [ "$(kv "$r" done)" = 1 ] || why+=("game $n: $(kv "$r" error) ($d/game$n/log.txt)")
    [ "$(kv "$r" servers_screen)" = 1 ] || why+=("game $n: Online did not open the Servers screen")
    [ "$(kv "$r" listed)" = "$pub.20:$sp" ] || why+=("game $n: the list holds '$(kv "$r" listed)'")
    [[ "$(kv "$r" row)" == "TestTrack|"* ]] || why+=("game $n: Refresh's row '$(kv "$r" row)'")
    # The Server Lobby (#773): every game saw all four listed; game 1's lobby was listed for game 2 and joined, the room held
    # both (chat both ways), the race ran in both games, and games 3 and 4 saw the lobby with its racers, the presence list
    # turn to "in a game" and "racing", and the lobby go.
    [ "$(kv "$r" hub_entered)" = 1 ] || why+=("game $n did not enter the Server Lobby")
    [ "$(kv "$r" hub_players)" = "DRIVER1,DRIVER2,DRIVER3,DRIVER4" ] || why+=("game $n's presence list: '$(kv "$r" hub_players)'")
    [ "$(kv "$r" hub_chat_ok)" = 1 ] || why+=("game $n: the Server Lobby's chat lines (a control character and a ^ typed) did not arrive cleaned from all three others")
    [ "$(kv "$r" hub_all_back)" = 1 ] || why+=("game $n: the lobby was not over (players still in a game or racing) in the Server Lobby")
    [ "$(kv "$r" free_roam_from_hub)" = 1 ] || why+=("game $n: no Free roam from the Server Lobby")
    case $n in
      1) [[ "$(kv "$r" lobby_room)" == "DRIVER1|"*"|0|1;DRIVER2|"* ]] || why+=("game 1's lobby room: '$(kv "$r" lobby_room)'")
         [ "$(kv "$r" chat_ok)" = 1 ] || why+=("game 1's chat")
         [ -n "$(kv "$r" r1_finish_ms)" ] && [ "$(kv "$r" r1_finish_ms)" != - ] || why+=("game 1 did not finish the lobby race") ;;
      2) [[ "$(kv "$r" hub_row)" == "Friday Sprint|1/4|false" ]] || why+=("game 2's list row: '$(kv "$r" hub_row)'")
         [ "$(kv "$r" lobby_joined)" = 2 ] || why+=("game 2 did not join the lobby")
         [ "$(kv "$r" chat_ok)" = 1 ] || why+=("game 2's chat")
         [ "$(kv "$r" r1_finish_ms)" = "$(kv "$d/game1/report.txt" r1_finish_ms)" ] || true
         [ "$(kv "$r" r1_go_at_us)" = "$(kv "$d/game1/report.txt" r1_go_at_us)" ] || why+=("the lobby race's go times differ") ;;
      *) [ "$(kv "$r" hub_saw_in_game)" = 1 ] && [ "$(kv "$r" hub_saw_racing)" = 1 ] || why+=("game $n did not see the lobby's players in a game and racing")
         [ "$(kv "$r" hub_lobby_racers)" = 2 ] || why+=("game $n saw $(kv "$r" hub_lobby_racers) racers in the lobby, not 2") ;;
    esac
    [ "$(kv "$r" entering_dialog)" = 1 ] || why+=("game $n: no entering dialog")
    [ "$(kv "$r" entered)" = 1 ] || why+=("game $n did not enter the world")
    [ "$(kv "$r" world_players)" = 4 ] || why+=("game $n saw $(kv "$r" world_players) players, not 4")
    [ "$(kv "$r" instance)" = 1 ] || why+=("game $n was in instance $(kv "$r" instance), not 1")
    local want="" m
    for m in 1 2 3 4; do [ "$m" = "$n" ] || want="${want:+$want,}DRIVER$m"; done
    [ "$(kv "$r" others)" = "$want" ] || why+=("game $n saw '$(kv "$r" others)', not '$want'")
    # The games leave when their own drive is done (30 fps ends before 200 fps), so at the end a game may have gone: the
    # others it still sees must be some of the three, and at least one.
    local a left
    left=$(kv "$r" others_after)
    [ -n "$left" ] || why+=("game $n saw nobody at the end of the drive")
    for a in ${left//,/ }; do [[ ",$want," == *",$a,"* ]] || why+=("game $n saw '$a' at the end of the drive, not one of '$want'"); done
    awk -v m="$(kv "$r" drove_m)" 'BEGIN { exit !(m + 0 > 5) }' || why+=("game $n drove only $(kv "$r" drove_m) m")
    [ "$(kv "$r" career)" = "$([ "$n" = 2 ] && echo 1 || echo 0)" ] || why+=("game $n: career=$(kv "$r" career)")
    if [ "$n" = 4 ]; then
      [[ "$(kv "$r" lost_note)" == *"lost"*"offline"* ]] || why+=("game 4's note after the loss: '$(kv "$r" lost_note)'")
      [ "$(kv "$r" lost_still_driving)" = 1 ] && [ "$(kv "$r" lost_others)" = 0 ] || why+=("game 4 after the loss: driving $(kv "$r" lost_still_driving), other cars $(kv "$r" lost_others)")
      awk -v m="$(kv "$r" lost_moved_m)" 'BEGIN { exit !(m + 0 > 1) }' || why+=("game 4 did not keep driving after the loss ($(kv "$r" lost_moved_m) m)")
      [ "$(kv "$r" left_to_main)" = 1 ] || why+=("game 4's Quit to Main Menu after the loss did not reach the main menu")
    else
      [ "$(kv "$r" back_on_online_main)" = 1 ] || why+=("game $n: Quit to Main Menu did not return to the Online Main Menu of the server")
      [ "$(kv "$r" session_ended)" = 1 ] || why+=("game $n: the session did not end")
      [ "$(kv "$r" logoff_question)" = 1 ] && [ "$(kv "$r" logoff)" = 1 ] || why+=("game $n: Logoff did not reach the main menu")
    fi
  done
  [ "$(grep -c 'enters world' "$d/server.log")" = 4 ] || why+=("the server logged $(grep -c 'enters world' "$d/server.log") entries, not 4 ($d/server.log)")
  grep -q 'is empty' "$d/server.log" || why+=("the server never logged an empty world ($d/server.log)")
  # The address of the test network is typed into the game's own list only; nothing else may carry it out of the containers.
  local touched; touched=$(player_touched)
  [ -z "$touched" ] || why+=("the player's own folders changed: $touched")
  if [ ${#why[@]} = 0 ]; then
    say "$name: PASS (four games: Servers, Refresh '$(kv "$d/game1/report.txt" row)', key and profile, the Online Main Menu, the world with the other three by name in instance 1, Quit to Main Menu, Logoff; the career profile's Career entry; the fourth kept driving $(kv "$d/game4/report.txt" lost_moved_m) m after the server went: '$(kv "$d/game4/report.txt" lost_note)')"
  else
    fail "$name" "$(IFS=';'; echo "${why[*]}")"
  fi
}

# ---- challenges and boards on one server (#781, #991) ---------------------------------------------------------------------
# ONE ob-server process answers the lobby, the shared world, the challenges and the rankings on one address (`--store` and
# `--game-dir` beside `--world --hub`); four games as in server-world (`--flow server-world` with OB_SW_CHALLENGE=1,
# crates/ob-game-dev/src/dev/flow/server_world.rs `boards_phase` and `challenge_phase`): game 1 behind a cone router at 30 fps,
# game 2 behind a symmetric one at 200 fps, game 3 behind another cone one at 60 fps, game 4 on the public network at 120.
# (`--traffic local`: the games stand about for minutes, and shared traffic's removal of a game in a group, #864's open
# finding, would end this case's world for a reason that is not its subject.) The server's store holds three seeded times for one trial (ob-rv-probe seed-board, before the server starts). Every game
# reads Challenges (the trial list with the daily run) and Rankings (that board, the label, an empty board) from the Online
# Main Menu, enters the world, and plays a player challenge with its partner (1 with 2, 3 with 4): the first is declined,
# the second accepted, both drive the Sprint with the AI racer, the server's verdict reaches both.
run_server_challenge() {
  local name=server-challenge d=$O/server-challenge; N=$((N + 1)); reap
  net_up || { fail "$name" "$NET_WHY"; return; }
  mkdir -p "$d/store"
  RV_DIR=${RV_BIN_DIR:-$(dirname "$LINUX_DEV_GAME")}
  [ -x "$RV_DIR/ob-server" ] && [ -x "$RV_DIR/ob-verify-worker" ] && [ -x "$RV_DIR/ob-rv-probe" ] \
    || { fail "$name" "no ob-server / ob-verify-worker / ob-rv-probe in $RV_DIR (the container build puts them in dist/linux-dev)"; return; }
  local sp=27037 why=() pub="10.$NB.0" sctr="ob-online-$$-$N-srv" n trial=tt-4701-f.c3
  local specs=("1 lc1 cone 30" "2 lc2 symmetric 200" "3 lh cone 60" "4 pub direct 120")
  CONTAINERS+=("$sctr")
  say "$name: one ob-server (world, Server Lobby, store and game folder: challenges and rankings on the same address) and four games: cone router 30 fps, symmetric router 200 fps, cone router 60 fps, public network 120 fps; the boards hold three seeded times"
  "$PODMAN" run --rm --network none -v "$RV_DIR:/ob:ro" -v "$d/store:/store" "$IMG" /ob/ob-rv-probe seed-board /store/runs.db "$trial" BOB:59250:w ANN:61500 CY:61500 > "$d/seed.log" 2>&1 \
    && grep -q '^SEEDED 3' "$d/seed.log" || { fail "$name" "the board could not be seeded ($d/seed.log)"; return; }
  "$PODMAN" run --rm --stop-timeout 1 --name "$sctr" --cap-add NET_ADMIN --network "$(net pub):ip=$pub.20" -v "$RV_DIR:/ob:ro" -v "$NFSU2_ROOT:/game:ro" -v "$d/store:/store" "$IMG" \
    /ob/ob-server --port $sp --advertise $pub.20 --name TestTrack --world --world-capacity 16 --world-instances 2 --hub --traffic local \
      --store /store/runs.db --game-dir /game --worker /ob/ob-verify-worker --weak-sandbox > "$d/server.log" 2>&1 &
  rv_wait "$d/server.log" '^join code' 90 || { fail "$name" "the server did not start ($d/server.log)"; return; }
  grep -q 'challenges and rankings: on' "$d/server.log" || why+=("the server did not say challenges and rankings are on ($d/server.log)")
  local pids=() spec
  for spec in "${specs[@]}"; do
    read -r n lan kind fps <<< "$spec"
    local g=$d/game$n gnet gw=":"
    mkdir -p "$g/id"
    if [ "$lan" = pub ]; then
      gnet=(--network "$(net pub):ip=$pub.3$n")
    else
      router_up "ob-online-$$-$N-r$n" "$pub.4$n" "$lan" "10.$NB.$(LAN_NO "$lan").2" "$kind" \
        || { fail "$name" "game $n's $kind router did not start (podman logs ob-online-$$-$N-r$n)"; return; }
      gnet=(--network "$(net "$lan"):ip=10.$NB.$(LAN_NO "$lan").10"); gw="ip route replace default via 10.$NB.$(LAN_NO "$lan").2"
    fi
    CONTAINERS+=("ob-online-$$-$N-g$n")
    "$PODMAN" run --rm --stop-timeout 1 --name "ob-online-$$-$N-g$n" --cap-add NET_ADMIN "${gnet[@]}" \
      -v "$NFSU2_ROOT:/game:ro" -v "$LINUX_DEV_GAME:/ob/game:ro" -v "$g:/work" \
      -e NFSU2_ROOT=/game -e NFSU2_CACHE_DIR=/work/cache -e XDG_DATA_HOME=/work/data -e XDG_CONFIG_HOME=/work/config \
      -e NFSU2_HEADLESS_ONLY=1 -e NFSU2_AUDIO_HOST=none -e RUST_LOG=info \
      -e OVERBRIGHT_ONLINE_ON=1 -e OVERBRIGHT_ONLINE_NAME="Driver$n" -e OVERBRIGHT_ONLINE_IDENTITY=/work/id/host.id \
      -e OVERBRIGHT_ONLINE_SESSION=/work/id/online-session.txt -e OVERBRIGHT_ONLINE_CONNECTION=/work/id/connection.txt \
      -e OB_SW_SERVER="$pub.20:$sp" -e OB_SW_PLAYERS=4 -e OB_SW_FPS="$fps" -e OB_SW_CAREER=0 -e OB_SW_ROLE="" \
      -e OB_SW_PROFILE="DRIVER$n" -e OB_SW_INDEX="$n" -e OB_SW_CHALLENGE=1 -e OB_SW_BOARD_TRIAL="$trial" \
      -e OB_SW_HOLD="${SW_HOLD:-8}" -e OB_SW_TIMEOUT="${SW_TIMEOUT:-900}" -e OB_SW_REPORT=/work/report.txt \
      "$IMG" sh -c "$gw; exec /ob/game --flow server-world" > "$g/log.txt" 2>&1 &
    pids+=($!)
  done
  local p; for p in "${pids[@]}"; do wait "$p"; done
  stop_ctr "$sctr"
  local r want_rows="1|BOB|59250|Witnessed;2|ANN|61500|Verified;2|CY|61500|Verified" partner
  for n in 1 2 3 4; do
    r=$d/game$n/report.txt
    [ -f "$r" ] || { why+=("game $n wrote no report ($d/game$n/log.txt)"); continue; }
    [ "$(kv "$r" done)" = 1 ] || why+=("game $n: $(kv "$r" error) ($d/game$n/log.txt)")
    # One address: the Online Main Menu offered Challenges and Rankings for the very server the lobby and world are on.
    [ "$(kv "$r" strip_challenges)" = 1 ] && [ "$(kv "$r" strip_rankings)" = 1 ] || why+=("game $n: the Online Main Menu's strip lacks Challenges or Rankings")
    awk -v n="$(kv "$r" challenges_trials)" 'BEGIN { exit !(n + 0 >= 2) }' || why+=("game $n: Challenges listed '$(kv "$r" challenges_trials)' trials")
    [ "$(kv "$r" challenges_daily)" = 1 ] && [ "$(kv "$r" challenges_has_trial)" = 1 ] || why+=("game $n: the list lacks the daily run or $trial")
    [ "$(kv "$r" board_label)" = "This server only, not verified worldwide" ] || why+=("game $n: the board's label '$(kv "$r" board_label)'")
    [ "$(kv "$r" board_rows)" = "$want_rows" ] || why+=("game $n: the board's rows '$(kv "$r" board_rows)'")
    [ "$(kv "$r" board_mine)" = 0 ] || why+=("game $n: a row of the board is marked as this player's own")
    [ "$(kv "$r" empty_board)" = 1 ] || why+=("game $n: an empty board gave no 'Nobody' dialog")
    [ "$(kv "$r" boards_back_on_online_main)" = 1 ] || why+=("game $n: Back from Rankings did not return to the Online Main Menu")
    [ "$(kv "$r" entered)" = 1 ] && [ "$(kv "$r" world_players)" = 4 ] || why+=("game $n did not enter the world with four players")
    partner=$(kv "$r" challenge_partner)
    [ "$partner" = "$(case $n in 1) echo 2 ;; 2) echo 1 ;; 3) echo 4 ;; 4) echo 3 ;; esac)" ] || why+=("game $n: partner '$partner'")
    local notes; notes=$(kv "$r" challenge_notes)
    if [ "$n" = 1 ] || [ "$n" = 3 ]; then
      [ "$(kv "$r" challenge_offered)" = 1 ] || why+=("game $n: the pause menu did not offer Challenge")
      # (a refused try, "busy" while the other game's activity was on its way to the server, is tried again: the notes hold
      # the decline of the first challenge that went out and the acceptance of the second; "Challenge sent" itself can be
      # overwritten within one frame by the acceptance of a fast partner)
      [[ "$notes" == *"DRIVER$partner declined your challenge"* ]] || why+=("game $n: no note that the first challenge was declined: '$notes'")
      [[ "$notes" == *"Challenge accepted"* ]] || why+=("game $n: no note that the second was accepted: '$notes'")
    else
      [ "$(kv "$r" popup_1_from)" = "DRIVER$partner" ] && [ "$(kv "$r" popup_2_from)" = "DRIVER$partner" ] || why+=("game $n: the challenge popups came from '$(kv "$r" popup_1_from)' and '$(kv "$r" popup_2_from)', not DRIVER$partner")
      [ "$(kv "$r" popup_1_rows)" = "$(kv "$r" popup_2_rows)" ] || why+=("game $n: the two popups' rows differ")
    fi
    [[ "$notes" == *"won the challenge"* ]] || why+=("game $n: the server's verdict is not a win for one of the two: '$notes'")
    [[ "$notes" != *"not counted"* ]] || why+=("game $n: the challenge was not counted: '$notes'")
    [ "$(kv "$r" challenge_back_in_free_roam)" = 1 ] || why+=("game $n: not back in free roam after the challenge")
    [ "$(kv "$r" back_on_online_main)" = 1 ] && [ "$(kv "$r" session_ended)" = 1 ] && [ "$(kv "$r" logoff)" = 1 ] || why+=("game $n: Quit to Main Menu and Logoff did not complete")
  done
  # Each pair: exactly one winner, named the same by both.
  local a b ya yb
  for a in 1 3; do
    b=$((a + 1))
    ya=$(kv "$d/game$a/report.txt" challenge_notes); yb=$(kv "$d/game$b/report.txt" challenge_notes)
    if [[ "$ya" == *"You won the challenge"* ]]; then [[ "$yb" == *"DRIVER$a won the challenge"* ]] || why+=("pair $a/$b: game $a won, game $b's note is '$yb'")
    elif [[ "$yb" == *"You won the challenge"* ]]; then [[ "$ya" == *"DRIVER$b won the challenge"* ]] || why+=("pair $a/$b: game $b won, game $a's note is '$ya'")
    else why+=("pair $a/$b: neither game's note says it won ('$ya' / '$yb')"); fi
  done
  [ "$(grep -c 'challenge [0-9]*: Won' "$d/server.log")" = 2 ] || why+=("the server logged $(grep -c 'challenge [0-9]*: Won' "$d/server.log") challenge verdicts, not 2 ($d/server.log)")
  grep -q 'challenge [0-9]*: NotCounted' "$d/server.log" && why+=("the server logged a challenge that was not counted ($d/server.log)")
  [ "$(grep -c 'enters world' "$d/server.log")" = 4 ] || why+=("the server logged $(grep -c 'enters world' "$d/server.log") entries, not 4")
  local touched; touched=$(player_touched)
  [ -z "$touched" ] || why+=("the player's own folders changed: $touched")
  if [ ${#why[@]} = 0 ]; then
    say "$name: PASS (one server for lobby, world, challenges and rankings; four games read the same board '$(kv "$d/game1/report.txt" board_rows)' with its label; two player challenges, the first declined and the second accepted and raced at 30/200 and 60/120 fps: '$(kv "$d/game1/report.txt" challenge_notes | cut -c1-120)' / '$(kv "$d/game3/report.txt" challenge_notes | cut -c1-120)')"
  else
    fail "$name" "$(IFS=';'; echo "${why[*]}")"
  fi
}

# ---- shared traffic with four real games (#864) --------------------------------------------------------------------------
# ob-server with the shared world and four games (`--flow server-world` with OB_SW_TRAFFIC, crates/ob-game-dev/src/dev/flow/server_world.rs
# `traffic_phase`), the same network as server-world: game 1 behind a cone router (30 fps), game 2 behind a symmetric one (60 fps),
# game 3 behind another cone one (120 fps), game 4 on the public network (200 fps). The games enter the world one after the other
# (game 1 first: the owner; game 4 late) and record the traffic cars they send and receive (dev::traffic_tap, trace.txt).
#   tw_games DIR MODE SERVERTRAFFIC WAIT1 WAIT2 WAIT3 WAIT4: starts the server and the games, waits for the games, stops the server.
#   MODE scenario (owner leaves, late joiner, split and merge) or steady (the measure); SERVERTRAFFIC the server's --traffic.
# In steady mode the server's CPU is read from its /proc/1/stat around the games' window (TW_WARM, TW_STEADY seconds).
tw_games() {
  local d=$1 mode=$2 straffic=$3; shift 3
  local waits=("$@") sp=27036 pub="10.$NB.0" sctr="ob-online-$$-$N-srv" n
  local specs=("1 lc1 cone 30" "2 lc2 symmetric 60" "3 lh cone 120" "4 pub direct 200")
  mkdir -p "$d"
  CONTAINERS+=("$sctr")
  rv_ctr "$sctr" pub $pub.20 : /ob/ob-server --port $sp --advertise $pub.20 --name TestTrack --world --world-capacity 16 --world-instances 2 --traffic "$straffic" > "$d/server.log" 2>&1 &
  rv_wait "$d/server.log" '^join code' 60 || { TW_WHY="the server did not start ($d/server.log)"; return 1; }
  local pids=() spec fps
  for spec in "${specs[@]}"; do
    read -r n lan kind fps <<< "$spec"
    local g=$d/game$n gnet gw=":"
    mkdir -p "$g/id"
    if [ "$lan" = pub ]; then
      gnet=(--network "$(net pub):ip=$pub.3$n")
    else
      router_up "ob-online-$$-$N-r$n" "$pub.4$n" "$lan" "10.$NB.$(LAN_NO "$lan").2" "$kind" \
        || { TW_WHY="game $n's $kind router did not start"; return 1; }
      gnet=(--network "$(net "$lan"):ip=10.$NB.$(LAN_NO "$lan").10"); gw="ip route replace default via 10.$NB.$(LAN_NO "$lan").2"
    fi
    CONTAINERS+=("ob-online-$$-$N-g$n")
    "$PODMAN" run --rm --stop-timeout 1 --name "ob-online-$$-$N-g$n" --cap-add NET_ADMIN "${gnet[@]}" \
      -v "$NFSU2_ROOT:/game:ro" -v "$LINUX_DEV_GAME:/ob/game:ro" -v "$g:/work" \
      -e NFSU2_ROOT=/game -e NFSU2_CACHE_DIR=/work/cache -e XDG_DATA_HOME=/work/data -e XDG_CONFIG_HOME=/work/config \
      -e NFSU2_HEADLESS_ONLY=1 -e NFSU2_AUDIO_HOST=none -e RUST_LOG=info \
      -e OVERBRIGHT_ONLINE_ON=1 -e OVERBRIGHT_ONLINE_NAME="Driver$n" -e OVERBRIGHT_ONLINE_IDENTITY=/work/id/host.id \
      -e OVERBRIGHT_ONLINE_SESSION=/work/id/online-session.txt -e OVERBRIGHT_ONLINE_CONNECTION=/work/id/connection.txt \
      -e OB_SW_SERVER="$pub.20:$sp" -e OB_SW_PLAYERS=4 -e OB_SW_FPS="$fps" -e OB_SW_CAREER=0 -e OB_SW_ROLE="" \
      -e OB_SW_PROFILE="DRIVER$n" -e OB_SW_INDEX="$n" -e OB_SW_TIMEOUT="${SW_TIMEOUT:-900}" -e OB_SW_REPORT=/work/report.txt \
      -e OB_SW_TRAFFIC="$mode" -e OB_SW_TRACE=/work/trace.txt -e OB_TW_WAIT="${waits[$((n - 1))]}" \
      -e OB_TW_WARM="${TW_WARM:-8}" -e OB_TW_STEADY="${TW_STEADY:-40}" -e OB_TW_SETTLE="${TW_SETTLE:-10}" -e OB_TW_AWAY="${TW_AWAY:-10}" \
      "$IMG" sh -c "$gw; exec /ob/game --flow server-world" > "$g/log.txt" 2>&1 &
    pids+=($!)
  done
  if [ "$mode" = steady ]; then
    # The server's CPU over the window: from the fourth entry plus the warm-up, TW_STEADY seconds.
    local i; for i in $(seq 240); do [ "$(grep -c 'enters world' "$d/server.log")" -ge 4 ] && break; sleep 1; done
    sleep "${TW_WARM:-8}"
    local c0 c1
    c0=$("$PODMAN" exec "$sctr" cat /proc/1/stat 2> /dev/null | sed 's/.*) //' | awk '{print $12 + $13}')
    sleep "${TW_STEADY:-40}"
    c1=$("$PODMAN" exec "$sctr" cat /proc/1/stat 2> /dev/null | sed 's/.*) //' | awk '{print $12 + $13}')
    echo "${c0:-0} ${c1:-0}" > "$d/server_cpu_ticks.txt"
  fi
  local p; for p in "${pids[@]}"; do wait "$p"; done
  stop_ctr "$sctr"
  return 0
}

# run_server_traffic [MODE]: the server's traffic mode, shared (default) or ghost (the cars are shared, nobody takes one by a hit)
run_server_traffic() {
  local mode=${1:-shared} name=server-traffic d=$O/server-traffic; N=$((N + 1)); reap
  [ "$mode" = shared ] || { name=server-traffic-$mode; d=$O/server-traffic-$mode; }
  net_up || { fail "$name" "$NET_WHY"; return; }
  RV_DIR=${RV_BIN_DIR:-$(dirname "$LINUX_DEV_GAME")}
  [ -x "$RV_DIR/ob-server" ] || { fail "$name" "no ob-server in $RV_DIR (the container build puts it in dist/linux-dev)"; return; }
  say "$name: ob-server (shared world, traffic $mode) and four games at 30, 60, 120 and 200 fps entering one after the other (game 4 late); the owner leaves, game 3 is put 700 m away and back"
  TW_WHY=""
  tw_games "$d" scenario "$mode" 0 4 8 25 || { fail "$name" "$TW_WHY"; return; }
  local why=() n r
  for n in 1 2 3 4; do
    r=$d/game$n/report.txt
    [ -f "$r" ] || { why+=("game $n wrote no report ($d/game$n/log.txt)"); continue; }
    [ "$(kv "$r" done)" = 1 ] || why+=("game $n: $(kv "$r" error) ($d/game$n/log.txt)")
    [ "$(kv "$r" traffic_mode)" = scenario ] || why+=("game $n did not run the scenario")
  done
  local verdict
  verdict=$(python3 -I "$HERE/traffic_trace.py" scenario "$d" 2>&1 | tee "$d/judge.txt" | grep '^FAIL' | tr '\n' ';')
  grep -q '^TRAFFIC_TRACE: PASS' "$d/judge.txt" || why+=("the traces: $verdict (see $d/judge.txt)")
  local touched; touched=$(player_touched)
  [ -z "$touched" ] || why+=("the player's own folders changed: $touched")
  if [ ${#why[@]} = 0 ]; then
    say "$name: PASS ($(grep -E '^(received_total|owner_left_at|late_game_entered_at|split_at|drawn_cars)' "$d/judge.txt" | tr '\n' ' '))"
  else
    fail "$name" "$(IFS=';'; echo "${why[*]}")"
  fi
}

# Bandwidth and CPU with the traffic on and off (#864, T9): the same four games and server, once with the server's traffic
# `local` (each game its own: nothing shared goes over the network) and once `shared`; each game counts its own CPU time and
# its container's network bytes over the window, the server its CPU over the same seconds (podman exec on /proc/1/stat) and
# logs its own byte rates every 10 s. Report-only against the issue's budget (docs/developing/online-test-network.md, "The
# server-traffic case"): the lines of this case have the numbers.
run_traffic_measure() {
  local name=traffic-measure d=$O/traffic-measure; N=$((N + 1)); reap
  net_up || { fail "$name" "$NET_WHY"; return; }
  RV_DIR=${RV_BIN_DIR:-$(dirname "$LINUX_DEV_GAME")}
  [ -x "$RV_DIR/ob-server" ] || { fail "$name" "no ob-server in $RV_DIR"; return; }
  local m why=() n
  for m in local ghost shared; do
    say "$name: four games, traffic $m, ${TW_STEADY:-40} s window after ${TW_WARM:-8} s"
    reap
    TW_WHY=""
    tw_games "$d/$m" steady "$m" 0 0 0 0 || { fail "$name" "$TW_WHY"; return; }
    # `shared` is measured too; its numbers may be missing when a game did not finish (reported, not failed); `local` and
    # `ghost` must finish.
    for n in 1 2 3 4; do
      [ "$(kv "$d/$m/game$n/report.txt" done)" = 1 ] || { [ "$m" = shared ] && say "$name: shared: game $n did not finish (see $d/$m/game$n/log.txt)" || why+=("$m: game $n did not finish ($d/$m/game$n/log.txt)"); }
    done
  done
  python3 -I "$HERE/traffic_measure.py" "$d" | tee "$d/numbers.txt" | while read -r l; do say "$name: $l"; done
  if [ ${#why[@]} = 0 ]; then say "$name: PASS (measured; numbers above)"; else fail "$name" "$(IFS=';'; echo "${why[*]}")"; fi
}

# ---- online off: not one socket call -------------------------------------------------------------------------------
# The game runs under socktrace.py: a seccomp filter hands every socket and socketpair system call of the game, its
# threads and children to the tracer before it runs (no strace, no ptrace, no root). Counted: calls on entry. The check has two witnesses so a silent tracer cannot pass: a planted
# socket (a program that opens one) and the game with online ON must both be seen.
cp "$HERE/socktrace.py" "$O/socktrace.py"
# trace_sockets OUTFILE CMD…: runs CMD under the tracer; prints the count of socket calls it made.
trace_sockets() {
  local out=$1; shift
  timeout "${TRACE_TIMEOUT:-300}" python3 "$O/socktrace.py" "$@" > "$out" 2>&1
  grep -c '^SOCKETCALL' "$out"
}
run_socket_trace() {
  local name=socket-trace d=$O/socket-trace; N=$((N + 1))
  mkdir -p "$d"
  say "$name: the game with online off makes no socket call (socktrace.py: seccomp notification on socket/socketpair)"
  local why=()
  python3 -c "import socket; socket.send_fds" > /dev/null 2>&1 || { fail "$name" "python3 (3.9 or newer) is not installed: the trace cannot run"; return; }
  [ -x "$NATIVE_GAME" ] || { fail "$name" "no native game: $NATIVE_GAME"; return; }
  # Witness 1: a planted socket must be seen (and so must a planted socketpair).
  local planted; planted=$(trace_sockets "$d/planted.txt" python3 -c 'import socket; socket.socket(socket.AF_INET, socket.SOCK_DGRAM)')
  [ "$planted" -ge 1 ] || why+=("the tracer did not see a planted socket ($d/planted.txt)")
  local planted2; planted2=$(trace_sockets "$d/planted2.txt" python3 -c 'import socket; socket.socketpair()')
  [ "$planted2" -ge 1 ] || why+=("the tracer did not see a planted socketpair ($d/planted2.txt)")
  local gcmd=("$HERE/home_mask.sh" run "$d/mask-on" python3 "$O/socktrace.py")
  local genv=(NFSU2_ROOT="$NFSU2_ROOT" NFSU2_HEADLESS_ONLY=1 NFSU2_AUDIO_HOST=none RUST_LOG=info)
  # Witness 2: online ON (a host) must show sockets, or the tracer is blind to the game.
  local on
  env -u DISPLAY -u WAYLAND_DISPLAY -u XDG_SESSION_TYPE XDG_RUNTIME_DIR="$O/xdg" "${genv[@]}" NFSU2_CACHE_DIR="$d/cache-on" \
    OVERBRIGHT_ONLINE_NAME=Host OVERBRIGHT_ONLINE_HOST="$d/host.id" OVERBRIGHT_ONLINE_ADVERTISE=127.0.0.1 OVERBRIGHT_ONLINE_PORT=$((PORT_BASE + 90)) HOME_MASK_NET=private \
    OB_ONLINE_TIMEOUT=6 timeout "${TRACE_TIMEOUT:-300}" "${gcmd[@]}" "$NATIVE_GAME" --flow online > "$d/on.txt" 2>&1
  on=$(grep -c '^SOCKETCALL socket domain=\(2\|10\)$' "$d/on.txt")
  [ "$on" -ge 1 ] || why+=("the game with online on showed no network socket: the tracer cannot see the game ($d/on.txt)")
  # The check: online off.
  gcmd=("$HERE/home_mask.sh" run "$d/mask-off" python3 "$O/socktrace.py")
  env -u DISPLAY -u WAYLAND_DISPLAY -u XDG_SESSION_TYPE XDG_RUNTIME_DIR="$O/xdg" "${genv[@]}" NFSU2_CACHE_DIR="$d/cache-off" \
    timeout "${TRACE_TIMEOUT:-300}" "${gcmd[@]}" "$NATIVE_GAME" --shot explore "$d/off.png" > "$d/off.txt" 2>&1
  local off; off=$(grep -c '^SOCKETCALL' "$d/off.txt")
  grep -qx 'SOCKTRACE: exited normally' "$d/off.txt" || why+=("the traced game did not run to its end ($d/off.txt)")
  [ "$off" = 0 ] || why+=("online off made $off socket call(s): $(grep -m3 '^SOCKETCALL' "$d/off.txt" | tr '\n' ' ')")
  "$HERE/home_mask.sh" verify "$d/mask-off" > "$d/mask-off-verify.txt" 2>&1 || why+=("the traced game wrote into the player's folders")
  # The career segment with online off (#784: races of each kind, an outrun, shops, the garage, a car lot, a sponsor,
  # scenes, SMS, a shoot, a World Map jump, autosaves): no socket either.
  gcmd=("$HERE/home_mask.sh" run "$d/mask-career" python3 "$O/socktrace.py")
  env -u DISPLAY -u WAYLAND_DISPLAY -u XDG_SESSION_TYPE XDG_RUNTIME_DIR="$O/xdg" "${genv[@]}" NFSU2_CACHE_DIR="$d/cache-off" \
    XDG_DATA_HOME="$d/career-data" NFSU2_CAREER_HZ=60 timeout "${TRACE_TIMEOUT:-300}" "${gcmd[@]}" "$NATIVE_GAME" --flow career > "$d/career.txt" 2>&1
  local career; career=$(grep -c '^SOCKETCALL' "$d/career.txt")
  grep -qx 'SOCKTRACE: exited normally' "$d/career.txt" || why+=("the traced career segment did not run to its end ($d/career.txt)")
  [ "$career" = 0 ] || why+=("the career segment with online off made $career socket call(s): $(grep -m3 '^SOCKETCALL' "$d/career.txt" | tr '\n' ' ')")
  "$HERE/home_mask.sh" verify "$d/mask-career" > "$d/mask-career-verify.txt" 2>&1 || why+=("the traced career segment wrote into the player's folders")
  if [ ${#why[@]} = 0 ]; then
    say "$name: PASS (online off: $off socket calls, career segment $career; witnesses: planted socket $planted, planted socketpair $planted2, online on $on)"
  else
    fail "$name" "$(IFS=';'; echo "${why[*]}")"
  fi
}

# ---- the LAN tab's lobby (#747) ---------------------------------------------------------------------------------
# Two native games over loopback, each under its own home mask, data and cache folders, headless and silent.
run_lan_lobby() {
  local name=lan-lobby d=$O/lan-lobby; N=$((N + 1))
  mkdir -p "$d/host" "$d/guest"
  say "$name: a game created through Create Game in one game's lobby is listed in another's, joined from the list and by Join code; both see each other in the Game Room"
  [ -x "$NATIVE_GAME" ] || { fail "$name" "no native game: $NATIVE_GAME"; return; }
  # The room's port and the lobby's query port are this case's own (PORT_BASE + n, + 100): the game's 27020/27021 stay
  # untouched, whoever uses them on this machine. The query port variable is read by dev-harness builds only.
  local rport=$((PORT_BASE + N)) dport=$((PORT_BASE + N + 100)) busy
  busy=$(ss -Huln 2>/dev/null | awk '{print $5}' | grep -E ":($rport|$dport)$" | tr '\n' ' ')
  [ -z "$busy" ] || { fail "$name" "UDP $rport/$dport in use on this machine ($busy)"; return; }
  local code=$d/room-code.txt; rm -f "$code"
  one() { # one ROLE NAME: a game of the case (its PID in $!)
    local r=$1 who=$2 g=$d/$1 keep=()
    # Keep chat log (#757): on for the host only, so the guest's folder shows that off writes nothing.
    [ "$r" = host ] && keep=(OVERBRIGHT_ONLINE_CHAT_LOG=on)
    env -u DISPLAY -u WAYLAND_DISPLAY -u XDG_SESSION_TYPE XDG_RUNTIME_DIR="$O/xdg" NFSU2_ROOT="$NFSU2_ROOT" NFSU2_HEADLESS_ONLY=1 \
      NFSU2_AUDIO_HOST=none NFSU2_CACHE_DIR="$g/cache" XDG_DATA_HOME="$g/data" RUST_LOG=info \
      OVERBRIGHT_ONLINE_ON=1 OVERBRIGHT_ONLINE_NAME="$who" OVERBRIGHT_ONLINE_IDENTITY="$g/id/host.id" \
      OVERBRIGHT_ONLINE_SESSION="$g/id/online-session.txt" OVERBRIGHT_ONLINE_CONNECTION="$g/id/connection.txt" "${keep[@]}" \
      OVERBRIGHT_ONLINE_ADVERTISE=127.0.0.1 OB_LOBBY_ROOM_PORT="$rport" OB_LOBBY_DISCOVERY_PORT="$dport" OB_LOBBY_ROLE="$r" OB_LOBBY_CODE_FILE="$code" OB_LOBBY_EXPECT="Friday Sprint" \
      OB_LOBBY_CREATE="Friday Sprint|sprint|6|code" OB_LOBBY_WRONG_CODE=1 \
      OB_LOBBY_RACES=2 OB_LOBBY_FPS="$([ "$r" = host ] && echo 30 || echo 200)" \
      OB_LOBBY_REPORT="$g/report.txt" OB_LOBBY_TIMEOUT="${LOBBY_TIMEOUT:-900}" \
      timeout 1200 "$HERE/home_mask.sh" run "$g/mask" "$NATIVE_GAME" --flow lan-lobby > "$g/log.txt" 2>&1 &
  }
  mkdir -p "$d/host/id" "$d/guest/id"
  one host Host; local hp=$!
  one guest Guest; local gp=$!
  wait "$gp"; local grc=$?
  wait "$hp"; local hrc=$?
  local hr=$d/host/report.txt gr=$d/guest/report.txt why=()
  [ "$hrc" = 0 ] || why+=("the host's game ended with $hrc ($(kv "$hr" error) $d/host/log.txt)")
  [ "$grc" = 0 ] || why+=("the guest's game ended with $grc ($(kv "$gr" error) $d/guest/log.txt)")
  [ -f "$hr" ] && [ -f "$gr" ] || why+=("a report is missing")
  [[ "$(kv "$hr" staged)" == "Friday Sprint|Sprint|"*"|6|Code" ]] || why+=("the host's lobby game: $(kv "$hr" staged)")
  [[ "$(kv "$gr" guest_row0)" == "Friday Sprint|Sprint|1/6|"*"|true" ]] || why+=("the guest's list: $(kv "$gr" guest_row0)")
  [ "$(kv "$hr" notice)" = 1 ] || why+=("the host's Create Game did not show the first-use notice first")
  [ "$(kv "$gr" notice)" = 1 ] || why+=("the guest's first join did not show the first-use notice first")
  [[ "$(kv "$gr" wrong_code)" == refused\|* ]] || why+=("a wrong code was not refused: $(kv "$gr" wrong_code)")
  [ "$(kv "$gr" joined_from_list)" = 2 ] || why+=("not joined from the list")
  [ "$(kv "$gr" joined_by_code)" = 2 ] || why+=("not joined by Join code")
  [ "$(kv "$hr" rejoined)" = 2 ] || why+=("the host did not see the guest come back")
  # The Game Room (#749): each game shows both players on their rows, the guest's car (picked in the room's car select)
  # and its Ready mark, the host marked; the host's Start opens with the guest ready; the guest leaves through Back.
  [[ "$(kv "$hr" host_room)" == "Host|"*"|0|1;Guest|"*"|1|0" ]] || why+=("the host's room: $(kv "$hr" host_room)")
  [ "$(kv "$hr" host_room)" = "$(kv "$gr" guest_room)" ] || why+=("the rooms differ: host $(kv "$hr" host_room), guest $(kv "$gr" guest_room)")
  [ "$(kv "$hr" host_can_start)" = 1 ] || why+=("the host's Start Race did not open with the guest ready")
  [ "$(kv "$gr" left_room)" = 1 ] || why+=("the guest did not leave the room through Back")
  # Chat (#757): each game typed a line with a control character and a ^ in it through the keyboard path and showed the
  # other's cleaned; the log exists on the host (Keep chat log on) with both lines and not at all on the guest.
  [ "$(kv "$hr" chat_ok)" = 1 ] && [ "$(kv "$gr" chat_ok)" = 1 ] || why+=("chat: host $(kv "$hr" host_chat); guest $(kv "$gr" guest_chat)")
  [ "$(kv "$hr" chat_log_has_both)" = 1 ] || why+=("the host's chat log (Keep chat log on) lacks the lines")
  [ "$(kv "$gr" chat_log_dir)" = 0 ] || why+=("the guest wrote a chat log with Keep chat log off")
  # Part 2 (#750): Start Race's countdown seen by both and stopped by the guest's Cancel Ready (no race), then the
  # host's Kick Player: the host alone with the guest's name barred, the guest told with the original's words, and its
  # Join code refused.
  [ "$(kv "$hr" countdown)" = 1 ] && [ "$(kv "$gr" guest_countdown)" = 1 ] || why+=("the countdown was not seen by both")
  [ "$(kv "$hr" stopped)" = 1 ] && [ "$(kv "$gr" guest_stopped)" = 1 ] || why+=("Cancel Ready did not stop the countdown")
  [ "$(kv "$hr" kicked)" = guest ] || why+=("the host's kick: $(kv "$hr" kicked)")
  [ "$(kv "$gr" kicked_dialog)" = "The host has removed you from the game." ] || why+=("the kicked guest saw: $(kv "$gr" kicked_dialog)")
  [ -n "$(kv "$gr" rejoin_refused)" ] || why+=("the kicked guest's Join code was not refused")
  [[ "$(kv "$hr" host_row0)" == "Friday Sprint|"*"|2/6|"* ]] || why+=("the host's own list: $(kv "$hr" host_row0)")
  grep -q 'Guest' <(grep -E '^(host|guest)_row' "$hr" "$gr") && why+=("a joiner's name is listed")
  local v
  for v in host guest; do
    "$HERE/home_mask.sh" verify "$d/$v/mask" > "$d/$v/mask-verify.txt" 2>&1 || why+=("the $v's game wrote into the player's folders")
  done
  # Two races (#754): Start Race from the Game Room, an AI-driven race in both games (host 30 fps, guest 200 fps), Event
  # Results, Continue to the LAN Lobby, then Create Game and Join code again and the second race; the results lists, go
  # times, held ticks and green agree in both games.
  lobby_race_checks 2 "$hr" "$gr"
  if [ ${#why[@]} = 0 ]; then
    say "$name: PASS (guest saw $(kv "$gr" guest_row0); host saw $(kv "$hr" host_row0); room $(kv "$hr" host_room); wrong code: $(kv "$gr" wrong_code); races: $(kv "$hr" r1_result | head -1) / $(kv "$hr" r2_finish_ms) ms)"
  else
    fail "$name" "$(IFS=';'; echo "${why[*]}")"
  fi
}

# Checks the races of the lobby's reports (`rN_*` keys, `--flow lan-lobby` with OB_LOBBY_RACES): in each round every game
# ended on Event Results and went on with Continue; the go times are one; the held start is the wait's length in ticks and
# the green falls on the go time; each game's crossing is on the server clock where it says (drift 250 ms at most) and
# its reported time is the crossing's; every game's results list is the same and has every game as Finished. Appends to the
# caller's `why`. lobby_race_checks ROUNDS REPORT... (the first is the reference).
lobby_race_checks() {
  local rounds=$1 n f ref
  shift
  for n in $(seq "$rounds"); do
    ref=$1
    for f in "$@"; do
      local who=${f%/report.txt}; who=${who##*/}
      [ "$(kv "$f" r${n}_continued)" = 1 ] || why+=("$who: race $n did not end with Continue to the LAN Lobby")
      [ "$(kv "$f" r${n}_go_at_us)" = "$(kv "$ref" r${n}_go_at_us)" ] && [ "$(kv "$f" r${n}_go_at_us)" != 0 ] \
        || why+=("race $n: go times differ: $(kv "$ref" r${n}_go_at_us) / $who $(kv "$f" r${n}_go_at_us)")
      awk -v t="$(kv "$f" r${n}_held_ticks)" -v w="$(kv "$f" r${n}_need_s)" 'BEGIN { d = t - w * 60; exit !(d <= 1.5 && d >= -1.5) }' \
        || why+=("$who held $(kv "$f" r${n}_held_ticks) ticks for $(kv "$f" r${n}_need_s) s in race $n")
      awk -v g="$(kv "$f" r${n}_green_err_ms)" 'BEGIN { exit !(g == g + 0 && g >= -5 && g <= 1000 / 60 + 5) }' \
        || why+=("$who green $(kv "$f" r${n}_green_err_ms) ms from the go time in race $n (longest frame $(kv "$f" r${n}_longest_hold_frame_ms) ms)")
      awk -v d="$(kv "$f" r${n}_finish_drift_ms)" 'BEGIN { if (d < 0) d = -d; exit !(d == d + 0 && d <= 250) }' \
        || why+=("$who crossed the line at $(kv "$f" r${n}_crossed_ms) ms race time, drift $(kv "$f" r${n}_finish_drift_ms) ms on the server clock in race $n")
      awk -v a="$(kv "$f" r${n}_finish_ms)" -v b="$(kv "$f" r${n}_crossed_ms)" 'BEGIN { d = a - b; if (d < 0) d = -d; exit !(d <= 17) }' \
        || why+=("$who reported $(kv "$f" r${n}_finish_ms) ms for a crossing at $(kv "$f" r${n}_crossed_ms) ms in race $n")
      diff <(grep "^r${n}_result=" "$ref") <(grep "^r${n}_result=" "$f") > /dev/null || why+=("race $n: the results lists differ ($who)")
    done
    [ "$(grep -c "^r${n}_result=.*|Finished|" "$ref")" = "$#" ] || why+=("race $n: not every game finished: $(grep "^r${n}_result=" "$ref" | tr '\n' ' ')")
  done
}

# ---- three games through the lobby at 30, 60, 120 and 200 fps (#754) ----------------------------------------------------
# The host and two guests, three game processes on this machine over loopback, all through the lobby's screens (Create Game,
# Join code, the room's car select and Ready, Start Race, Event Results, Continue): one race each run (`--flow lan-lobby`,
# OB_LOBBY_SCENARIO=race), the guests in other cars so the finishes are well apart. Two runs, so every display rate
# is met: host 30, guests 120 and 200; then host 200, guests 60 and 30. Every game's results list is the same.
run_lan_lobby_three() {
  local run fpsset
  for run in 1 2; do
    case $run in 1) fpsset="30 120 200" ;; 2) fpsset="200 60 30" ;; esac
    lobby_three "lan-lobby-three-$run" $fpsset
  done
}
lobby_three() { # lobby_three NAME HOSTFPS G1FPS G2FPS
  local name=$1 hf=$2 g1f=$3 g2f=$4 d=$O/$1; N=$((N + 1))
  mkdir -p "$d"
  say "$name: three games through the lobby (host $hf fps, guests $g1f and $g2f fps): create, join, ready, race, Continue"
  [ -x "$NATIVE_GAME" ] || { fail "$name" "no native game: $NATIVE_GAME"; return; }
  local rport=$((PORT_BASE + N)) dport=$((PORT_BASE + N + 100)) busy
  busy=$(ss -Huln 2>/dev/null | awk '{print $5}' | grep -E ":($rport|$dport)$" | tr '\n' ' ')
  [ -z "$busy" ] || { fail "$name" "UDP $rport/$dport in use on this machine ($busy)"; return; }
  local code=$d/room-code.txt; rm -f "$code"
  local pids=() who role fps car i=0
  for who in Host Guest Guest2; do
    case $who in Host) role=host; fps=$hf; car=350Z ;; Guest) role=guest; fps=$g1f; car=240SX ;; *) role=guest; fps=$g2f; car=COROLLA ;; esac
    local g=$d/$who; mkdir -p "$g/id"
    env -u DISPLAY -u WAYLAND_DISPLAY -u XDG_SESSION_TYPE XDG_RUNTIME_DIR="$O/xdg" NFSU2_ROOT="$NFSU2_ROOT" NFSU2_HEADLESS_ONLY=1 \
      NFSU2_AUDIO_HOST=none NFSU2_CACHE_DIR="$g/cache" XDG_DATA_HOME="$g/data" RUST_LOG=info \
      OVERBRIGHT_ONLINE_ON=1 OVERBRIGHT_ONLINE_NAME="$who" OVERBRIGHT_ONLINE_IDENTITY="$g/id/host.id" \
      OVERBRIGHT_ONLINE_SESSION="$g/id/online-session.txt" OVERBRIGHT_ONLINE_CONNECTION="$g/id/connection.txt" \
      OVERBRIGHT_ONLINE_ADVERTISE=127.0.0.1 OB_LOBBY_ROOM_PORT="$rport" OB_LOBBY_DISCOVERY_PORT="$dport" OB_LOBBY_ROLE="$role" \
      OB_LOBBY_CODE_FILE="$code" OB_LOBBY_SCENARIO=race OB_LOBBY_PLAYERS=3 OB_LOBBY_GUEST_CAR="$car" OB_LOBBY_RACES=1 OB_LOBBY_FPS="$fps" \
      OB_LOBBY_CREATE="Three Sprint|sprint|4|code" OB_LOBBY_EXPECT="Three Sprint" \
      OB_LOBBY_REPORT="$g/report.txt" OB_LOBBY_TIMEOUT="${LOBBY_TIMEOUT:-900}" \
      timeout 1200 "$HERE/home_mask.sh" run "$g/mask" "$NATIVE_GAME" --flow lan-lobby > "$g/log.txt" 2>&1 &
    pids+=($!)
    i=$((i + 1))
    # The host first (its code file), then the guests.
    [ "$who" = Host ] && sleep 2
  done
  local rcs=() p
  for p in "${pids[@]}"; do wait "$p"; rcs+=($?); done
  local why=() w
  local reps=("$d/Host/report.txt" "$d/Guest/report.txt" "$d/Guest2/report.txt")
  i=0
  for w in Host Guest Guest2; do
    [ "${rcs[$i]}" = 0 ] || why+=("$w's game ended with ${rcs[$i]} ($(kv "$d/$w/report.txt" error) $d/$w/log.txt)")
    [ -f "$d/$w/report.txt" ] || why+=("no report from $w")
    "$HERE/home_mask.sh" verify "$d/$w/mask" > "$d/$w/mask-verify.txt" 2>&1 || why+=("$w's game wrote into the player's folders")
    i=$((i + 1))
  done
  [ ${#why[@]} != 0 ] || lobby_race_checks 1 "${reps[@]}"
  if [ ${#why[@]} = 0 ]; then
    say "$name: PASS (one results list in three games: $(grep '^r1_result=' "${reps[0]}" | tr '\n' ' '))"
  else
    fail "$name" "$(IFS=';'; echo "${why[*]}")"
  fi
}

# ---- LAN discovery on machines with several adapters (#754) -------------------------------------------------------------
# The lobby's question must reach a game on any of the machine's networks, whatever holds the default route. Two internal
# dual-stack (IPv4 and IPv6 unique-local) networks, "a" and "b"; the game (ob-rv-probe lan-host: the game's own answer
# function) sits on b, or on both; the asking machine (ob-rv-probe lan-find: the lobby's Refresh) is
#   multi-host     on b, the game on a and b            (the game has two adapters)
#   other-adapter  on a and b, its default route out of a, the game on b only    (the question must leave by b too)
#   vpn            on b, with a VPN-like interface (vpn0, 10.8.0.2/24) that holds the default route
# Each must list the game once, by its IPv4 address. Not covered: a Windows host (the probe is a Linux program; the game
# under Wine has no interface listing) - see docs/developing/online-test-network.md.
lan_ctr() { # lan_ctr NAME "NET:IP NET:IP…" SETUPCMD CMD…: a container on those networks, in the foreground (call with &)
  local name=$1 nets=$2 setup=$3; shift 3
  local args=() n
  for n in $nets; do args+=(--network "$(net "${n%%:*}"):ip=${n#*:}"); done
  "$PODMAN" run --rm --stop-timeout 1 --name "$name" --cap-add NET_ADMIN "${args[@]}" -v "$RV_DIR:/ob:ro" "$IMG" sh -c "$setup; exec $*"
}
run_lan_discovery() {
  local name=lan-discovery d=$O/lan-discovery; N=$((N + 1)); reap
  net_up || { fail "$name" "$NET_WHY"; return; }
  mkdir -p "$d"
  RV_DIR=${RV_BIN_DIR:-$(dirname "$LINUX_DEV_GAME")}
  say "$name: the lobby's question finds a game on a machine with two adapters, a default route out of the other one, and a VPN-like interface (IPv4 and IPv6 on every adapter)"
  [ -x "$RV_DIR/ob-rv-probe" ] || { fail "$name" "no ob-rv-probe in $RV_DIR (the container build puts it in dist/linux-dev)"; return; }
  local hx; hx=$(printf '%02x' "$NB")
  local x
  for x in a:8 b:9; do
    "$PODMAN" network create --internal --ipv6 --subnet "10.$NB.${x##*:}.0/24" --subnet "fd$hx:0:0:${x##*:}::/64" "ob-online-$$-lan${x%%:*}" > "$O/net-lan${x%%:*}.log" 2>&1 \
      || { fail "$name" "could not create network lan${x%%:*} (10.$NB.${x##*:}.0/24, fd$hx:0:0:${x##*:}::/64): $(head -c 200 "$O/net-lan${x%%:*}.log")"; return; }
    NETS+=("ob-online-$$-lan${x%%:*}")
  done
  local why=() port=27021 sc
  for sc in multi-host other-adapter vpn; do
    local hn="ob-online-$$-$N-$sc-host" cn="ob-online-$$-$N-$sc-find" hnets cnets csetup
    case $sc in
      multi-host) hnets="lana:10.$NB.8.10 lanb:10.$NB.9.10"; cnets="lanb:10.$NB.9.20"; csetup=":" ;;
      other-adapter) hnets="lanb:10.$NB.9.10"; cnets="lana:10.$NB.8.20 lanb:10.$NB.9.20"; csetup="ip route replace default via 10.$NB.8.254 dev eth0" ;;
      vpn) hnets="lanb:10.$NB.9.10"; cnets="lanb:10.$NB.9.20"; csetup="ip link add vpn0 type dummy && ip addr add 10.8.0.2/24 dev vpn0 && ip link set vpn0 up && ip route replace default dev vpn0" ;;
    esac
    CONTAINERS+=("$hn" "$cn")
    lan_ctr "$hn" "$hnets" ":" /ob/ob-rv-probe lan-host $port 30 > "$d/$sc-host.log" 2>&1 &
    local hp=$!
    rv_wait "$d/$sc-host.log" '^LAN-HOST ready' 20 || { why+=("$sc: the game's probe did not start ($d/$sc-host.log)"); stop_ctr "$hn"; wait "$hp"; continue; }
    lan_ctr "$cn" "$cnets" "$csetup" /ob/ob-rv-probe lan-find $port 12 > "$d/$sc-find.log" 2>&1
    stop_ctr "$hn"; wait "$hp" 2> /dev/null
    [ "$(sed -n 's/^LAN-FOUND-COUNT //p' "$d/$sc-find.log")" = 1 ] || why+=("$sc: the question found $(sed -n 's/^LAN-FOUND-COUNT //p' "$d/$sc-find.log") games, not 1 ($d/$sc-find.log)")
    grep -qE '^LAN-FOUND 10\.' "$d/$sc-find.log" || why+=("$sc: the game was not found at an IPv4 address ($(grep '^LAN-FOUND ' "$d/$sc-find.log" | head -1))")
  done
  if [ ${#why[@]} = 0 ]; then
    say "$name: PASS (found on two adapters, on the other adapter of a machine whose default route goes out of the first, and beside a VPN-like default route; every adapter had IPv6)"
  else
    fail "$name" "$(IFS=';'; echo "${why[*]}")"
  fi
}

# ---- the host leaves (#719, #720) -------------------------------------------------------------------------------------
# Three games on one network (the successor is dialled at its address on it, as on a local network): the host (60 fps) and
# two clients. Everybody holds the successor's key ("online: handover ready" in each client's log); then the host's
# container is killed hard (SIGKILL: no handover, no goodbye; the others notice by its silence). A host's game that
# quits by itself says goodbye first; the harder case is the one tested here.
#   host-leaves           free roam (OB_ONLINE_ROAM=1): within 10 s the two others are in the room again under the same
#                         room code and the same names, one of them hosts, and each sees the other's car.
#   host-leaves-mid-race  a sprint, killed 8 s after both clients' cars were released: both finish, on one results list that
#                         both games show, the host's line is not a finish, and each game's reported time is its crossing's.
#   career-host-leaves    host-leaves-mid-race with OB_ONLINE_CAREER=1 (#790, see the case list above).
#   career-no-successor   the host and one client that nobody can take as successor; the client's report says where it is.
# run_leave NAME MID CLIENT1FPS CLIENT2FPS [CAREER] [NOSUCC]  (NOSUCC=1: one client, unreachable, no successor)
run_leave() {
  local name=$1 mid=$2 f1=$3 f2=$4 career=${5:-0} nosucc=${6:-0} hfps=60
  N=$((N + 1)); reap
  local port=$((PORT_BASE + N)) d=$O/$name roam=$((1 - mid)) players=3 clients="1 2"
  [ "$nosucc" = 1 ] && { players=2; clients="1"; }
  mkdir -p "$d/host" "$d/client1" "$d/client2"
  net_up || { fail "$name" "$NET_WHY"; return; }
  local hname="ob-online-$$-$N-host" tmo=$((150 + 150 * mid))
  say "$name: host (container, $hfps fps, public) killed $([ $mid = 1 ] && echo mid-race || echo in free roam); clients $f1$([ "$nosucc" = 1 ] || echo " and $f2") fps on the same network$([ "$career" = 1 ] && echo ", a career in every game")$([ "$nosucc" = 1 ] && echo ", no successor"); port $port"
  CONTAINERS+=("$hname")
  local cenvc=(-e NFSU2_ROOT=/game -e NFSU2_CACHE_DIR=/work/cache -e NFSU2_HEADLESS_ONLY=1 -e NFSU2_AUDIO_HOST=none -e RUST_LOG=info
    -e OB_ONLINE_PLAYERS="$players" -e OB_ONLINE_MODE=sprint -e OB_ONLINE_REPORT=/work/report.txt -e OB_ONLINE_ROAM="$roam" -e OB_ONLINE_TIMEOUT="$tmo"
    -e OB_ONLINE_CAREER="$career")
  "$PODMAN" run --rm --stop-timeout 1 --name "$hname" --cap-add NET_ADMIN --network "$(net pub):ip=10.$NB.0.10" \
    -v "$NFSU2_ROOT:/game:ro" -v "$LINUX_DEV_GAME:/ob/game:ro" -v "$d/host:/work" "${cenvc[@]}" \
    -e OVERBRIGHT_ONLINE_NAME=Host -e OVERBRIGHT_ONLINE_HOST=/work/host.id -e OVERBRIGHT_ONLINE_ADVERTISE="10.$NB.0.10" \
    -e OVERBRIGHT_ONLINE_PORT="$port" -e OB_ONLINE_FPS="$hfps" -e OB_ONLINE_CAR=350Z \
    "$IMG" sh -c "exec /ob/game --flow online" > "$d/host.log" 2>&1 &
  local hpid=$! code="" _
  for _ in $(seq 600); do
    code=$(sed -n 's/^online: join code //p' "$d/host.log" 2> /dev/null | head -1)
    [ -n "$code" ] && break
    kill -0 "$hpid" 2> /dev/null || break
    sleep 0.5
  done
  [ -n "$code" ] || { stop_ctr "$hname"; wait "$hpid" 2> /dev/null; fail "$name" "the host printed no join code; $d/host.log"; return; }
  local room; room=$(sed -n 's/^online: room code //p' "$d/host.log" | head -1)
  local cpids=() n fps
  for n in $clients; do
    fps=$f1; [ $n = 2 ] && fps=$f2
    local cn="ob-online-$$-$N-c$n"; CONTAINERS+=("$cn")
    "$PODMAN" run --rm --stop-timeout 1 --name "$cn" --cap-add NET_ADMIN --network "$(net pub):ip=10.$NB.0.$((29 + n))" \
      -v "$NFSU2_ROOT:/game:ro" -v "$LINUX_DEV_GAME:/ob/game:ro" -v "$d/client$n:/work" "${cenvc[@]}" -e OB_ONLINE_UNREACHABLE="$nosucc" \
      -e OVERBRIGHT_ONLINE_NAME="Guest$([ $n = 1 ] || echo 2)" -e OVERBRIGHT_ONLINE_JOIN="$code" -e OB_ONLINE_FPS="$fps" -e OB_ONLINE_CAR=350Z \
      "$IMG" sh -c "exec /ob/game --flow online" > "$d/client$n.log" 2>&1 &
    cpids+=($!)
  done
  local why=() ready=0 kill_ms=0 t
  # Wait until the moment: everybody holds the successor's key (and, mid-race, both cars are released), then kill the host.
  for t in $(seq 360); do
    if [ "$nosucc" = 1 ]; then
      # No successor: nobody ever holds a successor's key; the moment is the client's race running.
      grep -q '^online: race running' "$d/client1.log" && { ready=1; break; }
    elif grep -q '^online: handover ready' "$d/client1.log" && grep -q '^online: handover ready' "$d/client2.log" \
      && { [ $mid = 0 ] || { grep -q '^online: race running' "$d/client1.log" && grep -q '^online: race running' "$d/client2.log"; }; }; then
      ready=1; break
    fi
    kill -0 "$hpid" 2> /dev/null || break
    sleep 0.5
  done
  if [ $ready = 1 ]; then
    [ $mid = 0 ] || sleep 8
    kill_ms=$(date +%s%3N)
    "$PODMAN" kill -s KILL "$hname" > "$d/kill.log" 2>&1 || why+=("the host's container could not be killed ($d/kill.log)")
  else
    why+=("the moment to kill the host never came (handover ready / race running missing in the client logs)")
  fi
  wait "$hpid" 2> /dev/null
  local crcs=()
  for n in $clients; do wait "${cpids[$((n - 1))]}"; crcs+=($?); done
  stop_ctr "$hname"
  local c1=$d/client1/report.txt c2=$d/client2/report.txt
  for n in $clients; do
    [ -s "$d/client$n/report.txt" ] || why+=("no client $n report (rc ${crcs[$((n - 1))]}; $(grep -m1 -E 'online: (connection closed|no results)' "$d/client$n.log" | cut -c1-160))")
    [ "$(ck_bad "$d/client$n.log")" = 0 ] || why+=("client $n log has panic/validation lines")
    [ "$(kv "$d/client$n/report.txt" link_lost)" = 1 ] || why+=("client $n never lost its link: the host was not really gone")
  done
  local touched; touched=$(player_touched)
  [ -z "$touched" ] || why+=("the player's folders changed: $touched")
  local sum="kill at $kill_ms"
  if [ ${#why[@]} = 0 ] && [ "$nosucc" = 1 ]; then
    # No successor (#790): the room is gone, the client is back in career free roam, nothing was counted.
    [ "$(kv "$c1" room_gone)" = 1 ] || why+=("client 1 never saw the room end (room_gone=$(kv "$c1" room_gone))")
    [ "$(kv "$c1" in_free_roam)" = 1 ] || why+=("client 1 is not back in free roam")
    [ "$(kv "$c1" online_stage)" = None ] || why+=("client 1 still holds the race ($(kv "$c1" online_stage))")
    [ "$(kv "$c1" career_loaded)" = 1 ] || why+=("client 1 has no career loaded any more")
    [ "$(kv "$c1" career_line)" = "Counts for your career" ] || why+=("client 1's race did not count for its career to begin with ($(kv "$c1" career_line))")
    [ "$(kv "$c1" career_applied)" = 0 ] || why+=("client 1 applied a result: $(kv "$c1" career_note)")
    [ "$(kv "$c1" career_progress_same)" = 1 ] || why+=("client 1's career changed: $(kv "$c1" career_progress_diff)")
    grep -q '^result=' "$c1" && why+=("client 1 got results: $(grep '^result=' "$c1" | tr '\n' ' ')")
    sum="$sum; client1 room_gone $(kv "$c1" room_gone) free_roam $(kv "$c1" in_free_roam) applied $(kv "$c1" career_applied) progress_same $(kv "$c1" career_progress_same) cash $(kv "$c1" career_cash_before)->$(kv "$c1" career_cash_after)"
  elif [ ${#why[@]} = 0 ] && [ $mid = 0 ]; then
    local hosts=0 back
    for n in 1 2; do
      local f=$d/client$n/report.txt
      [ "$(kv "$f" roam_names)" = "Guest,Guest2" ] || why+=("client $n sees the names '$(kv "$f" roam_names)', not Guest,Guest2")
      [ "$(kv "$f" roam_players)" = 2 ] || why+=("client $n sees $(kv "$f" roam_players) players")
      [ "$(kv "$f" roam_poses)" -ge 20 ] || why+=("client $n took only $(kv "$f" roam_poses) poses from the new server in 6 s")
      back=$(( $(kv "$f" roam_back_unix_ms) - kill_ms ))
      [ "$back" -ge 0 ] && [ "$back" -le 10000 ] || why+=("client $n was back after $back ms (limit 10000)")
      sum="$sum; client$n back after $back ms, host=$(kv "$f" roam_is_host), room $(kv "$f" roam_room_code), poses $(kv "$f" roam_poses)"
      if [ "$(kv "$f" roam_is_host)" = 1 ]; then
        hosts=$((hosts + 1))
        [ "$(kv "$f" roam_room_code)" = "$room" ] || why+=("the new host's room code '$(kv "$f" roam_room_code)' is not the old one '$room'")
      fi
    done
    [ $hosts = 1 ] || why+=("$hosts of the two games host now, not 1")
  elif [ ${#why[@]} = 0 ]; then
    local lists=0 f
    diff <(grep '^result=' "$c1") <(grep '^result=' "$c2") > /dev/null || why+=("the results lists differ: $(grep '^result=' "$c1" | tr '\n' ' ') / $(grep '^result=' "$c2" | tr '\n' ' ')")
    [ "$(grep -c '^result=.*|Guest2\?|Finished|' "$c1")" = 2 ] || why+=("not both guests finished: $(grep '^result=' "$c1" | tr '\n' ' ')")
    [ "$(grep -c '^result=' "$c1")" = 3 ] || why+=("the list has not 3 lines: $(grep '^result=' "$c1" | tr '\n' ' ')")
    grep -q '^result=.*|Host|Finished|' "$c1" && why+=("the killed host is listed as finished")
    for f in "$c1" "$c2"; do
      awk -v a="$(kv "$f" finish_ms)" -v b="$(kv "$f" crossed_ms)" 'BEGIN { d = a - b; if (d < 0) d = -d; exit !(a == a + 0 && d <= 250) }' \
        || why+=("$(basename "$(dirname "$f")") reported $(kv "$f" finish_ms) ms for a crossing at $(kv "$f" crossed_ms) ms")
      # The crossing on the new server's clock (the go time was moved onto it) agrees with the race time within 250 ms.
      awk -v d="$(kv "$f" finish_drift_ms)" 'BEGIN { if (d < 0) d = -d; exit !(d == d + 0 && d <= 250) }' \
        || why+=("$(basename "$(dirname "$f")") crossed the line at $(kv "$f" crossed_ms) ms race time, $(kv "$f" crossed_server_ms) ms on the new server's clock")
    done
    if [ "$career" = 1 ]; then
      # Both results counted for the career (#790): the room's line said so, the note says what was counted, the save
      # changed, and the guest the results put first was paid.
      for f in "$c1" "$c2"; do
        local who; who=$(basename "$(dirname "$f")")
        [ "$(kv "$f" career_line)" = "Counts for your career" ] || why+=("$who: the race did not count for its career ($(kv "$f" career_line))")
        [ "$(kv "$f" career_applied)" = 1 ] || why+=("$who: nothing was counted ($(kv "$f" notice))")
        case "$(kv "$f" career_note)" in "Counted for your career"*) ;; *) why+=("$who: the note is '$(kv "$f" career_note)'") ;; esac
        [ "$(kv "$f" career_progress_same)" = 0 ] || why+=("$who: the career did not change")
        if [ "$(kv "$f" result_place)" = 1 ]; then
          [ "$(kv "$f" career_cash_after)" -gt "$(kv "$f" career_cash_before)" ] 2> /dev/null \
            || why+=("$who won but was not paid: cash $(kv "$f" career_cash_before) -> $(kv "$f" career_cash_after)")
        fi
        sum="$sum; $who place $(kv "$f" result_place): $(kv "$f" career_note), cash $(kv "$f" career_cash_before)->$(kv "$f" career_cash_after)"
      done
    fi
    sum="$sum; $(grep '^result=' "$c1" | tr '\n' ' '); client1 role $(kv "$c1" role) finish $(kv "$c1" finish_ms) crossed $(kv "$c1" crossed_ms) drift $(kv "$c1" finish_drift_ms); client2 role $(kv "$c2" role) finish $(kv "$c2" finish_ms) crossed $(kv "$c2" crossed_ms) drift $(kv "$c2" finish_drift_ms)"
  fi
  if [ ${#why[@]} = 0 ]; then say "$name: PASS ($sum)"; else fail "$name" "$(IFS=';'; echo "${why[*]}") ($sum)"; fi
}

for c in $CASES; do
  case $c in
    linux-60-144) run_case "$c" 60 public 0 race linux:144:cone ;;
    linux-30-200) run_case "$c" 30 public 0 race linux:200:symmetric ;;
    # The lapped modes, three games each (the host and two clients), each driving another car (see CAR_MIX). The name is the mode,
    # the host's frame rate and the first client's.
    circuit-30-200) RACE_MODE=circuit CAR_MIX=1; run_case "$c" 30 public 0 race linux:200:symmetric linux:60:cone; RACE_MODE=${OB_ONLINE_MODE:-sprint} CAR_MIX=0 ;;
    url-60-144) RACE_MODE=url CAR_MIX=1; run_case "$c" 60 public 0 race linux:144:cone linux:30:symmetric; RACE_MODE=${OB_ONLINE_MODE:-sprint} CAR_MIX=0 ;;
    drift-30-200) RACE_MODE=drift CAR_MIX=1; run_case "$c" 30 public 0 race linux:200:symmetric linux:60:cone; RACE_MODE=${OB_ONLINE_MODE:-sprint} CAR_MIX=0 ;;
    streetx-60-120) RACE_MODE=streetx CAR_MIX=1; run_case "$c" 60 public 0 race linux:120:cone linux:200:symmetric; RACE_MODE=${OB_ONLINE_MODE:-sprint} CAR_MIX=0 ;;
    drag-60-144) RACE_MODE=drag FALSE_START=1; run_case "$c" 60 public 0 race linux:144:cone; RACE_MODE=${OB_ONLINE_MODE:-sprint} FALSE_START="" ;;
    wine-60-144) run_case "$c" 60 public 0 race wine:144:cone ;;
    linux-netem) run_case "$c" 60 public 1 race linux:60:cone ;;
    three-games) run_case "$c" 60 public 0 race linux:144:cone linux:30:symmetric ;;
    nat-blocked) run_case "$c" 60 blocked 0 no-join linux:60:cone ;;
    nat-forwarded) run_case "$c" 60 forwarded 0 race linux:60:cone ;;
    nat-cone-punch) run_case "$c" 60 cone-rv 0 race-punched linux:144:cone ;;
    relay-cone-symmetric) run_case "$c" 60 cone-rv 0 race-relayed linux:60:symmetric ;;
    relay-symmetric) run_case "$c" 30 symmetric-rv 0 race-relayed linux:200:symmetric ;;
    punch-wine) run_case "$c" 60 cone-rv 0 race-punched wine:60:cone ;;
    lan-short-code) run_case "$c" 60 public 0 race-lan linux:120:direct ;;
    host-leaves) run_leave "$c" 0 60 60 ;;
    host-leaves-mid-race) run_leave "$c" 1 30 200 ;;
    career-host-leaves) run_leave "$c" 1 30 200 1 0 ;;
    career-no-successor) run_leave "$c" 1 60 60 1 1 ;;
    rendezvous) run_rendezvous ;;
    relay) run_relay ;;
    room-relay) run_room_relay ;;
    world-16) run_world ;;
    test-server) run_test_server ;;
    server-world) run_server_world ;;
    server-challenge) run_server_challenge ;;
    server-traffic) run_server_traffic shared ;;
    server-traffic-ghost) run_server_traffic ghost ;;
    traffic-measure) run_traffic_measure ;;
    nat-upnp)
      run_case "$c-upnp" 60 mapped:upnp 0 race linux:60:cone
      run_case "$c-natpmp" 60 mapped:natpmp 0 race linux:60:cone ;;
    nat-upnp-off) run_case "$c" 60 mapoff 0 race linux:60:cone ;;
    routers) run_routers ;;
    socket-trace) run_socket_trace ;;
    lan-lobby) run_lan_lobby ;;
    lan-lobby-three) run_lan_lobby_three ;;
    lan-discovery) run_lan_discovery ;;
    *) ck_die "unknown case $c" ;;
  esac
done
if [ ${#FAIL[@]} = 0 ]; then
  say "ONLINE_TWO_HOSTS: PASS ($(( $(date +%s) - T0 )) s)"; exit 0
fi
say "ONLINE_TWO_HOSTS: FAIL (${FAIL[*]}) ($(( $(date +%s) - T0 )) s)"; exit 1
