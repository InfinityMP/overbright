#!/bin/bash
# server_image.sh OUTDIR [repo]: the server's container image (issue #735, docs/developing/checks.md "The server image",
# docs/running-a-server.md "Set up in a container"). It
#   1. builds the image from deploy/server/Containerfile (the programs built inside the build from the source tree, or
#      from OB_IMAGE_PROGRAMS=DIR, a folder holding ob-server and ob-verify-worker built for glibc 2.36 or older),
#   2. checks it: not root, no game files in it (the folder /game is empty, no original game file anywhere), the two programs,
#   3. starts it the way the guide says (rootless, read-only root, no capabilities, no new privileges, the state folder
#      as a mount, the operator's game folder as a read-only mount) and reads the server's first-run text and its
#      certificate fingerprint from the log,
#   4. connects the test client (crates/ob-server/examples/test_client.rs) with that fingerprint: it signs in,
#      Then, inside the running container (so with exactly its flags: read-only root, no capabilities, no new
#      privileges, the runtime's seccomp profile), `ob-server sandbox-check`: the verify worker is started as the server starts
#      it for a run and must report both layers of its lockdown (Landlock and the system-call allowlist). A worker
#      that cannot lock itself down in the container FAILS the check. No game files are here, so no real run is verified: the
#      PASS line says "probe".
#   4b. the client's address: a client on the host's own address submits a run before signing in, the server refuses it and
#      logs the address it sees (the only place it logs one); that must be the client's address. With a network mode that
#      hides it (rootlessport, slirp4netns) every player would look like one address and the per-address limits would hit
#      everybody, so the check FAILS then (NETWORK=<mode> tries another; the default and the guide's is pasta).
#   5. stops the container with SIGTERM: exit code 0, the server's "stopping" line, within the time limit,
#   6. runs the operator's `players` command in the image on the stopped server's state: one player, and a second start
#      on the same state shows no first-run text.
# Last line: "SERVER_IMAGE: PASS (...)", "SERVER_IMAGE: FAIL (...)" or "SERVER_IMAGE: SKIP (...)" (exit 77: no podman, or the
# image's base cannot be fetched; recorded as skipped, never as a pass; inside a gate, OB_IN_GATE=1, a skip fails).
# Environment: CARGO_TARGET_DIR (required: the test client is built there, one cargo command line), PODMAN (default
# podman), CONTAINERFILE (another Containerfile; the proof of a failing image uses one that cannot start), OB_IMAGE_PROGRAMS,
# IMAGE (the tag, default localhost/ob-server-check:<hash of the Containerfile and the source tree>), JOBS (the build's CPUs),
# NETWORK (podman's rootless network mode, default pasta), PORT (the UDP port, default a free one), TEST_CLIENT (a built client instead of building one).
# Containers it starts are removed by it; the image stays (the next run reuses it); nothing else outside OUTDIR is written.
set -u -o pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
O=${1:-}; REPO=${2:-$(cd "$HERE/../.." && pwd)}
[ -n "$O" ] || { sed -n '2,22p' "$0"; exit 2; }
mkdir -p "$O"; O=$(cd "$O" && pwd); REPO=$(cd "$REPO" && pwd)
T0=$(date +%s)
PODMAN=${PODMAN:-podman}
CF=${CONTAINERFILE:-$REPO/deploy/server/Containerfile}
skip() {
  if [ "${OB_IN_GATE:-}" = 1 ]; then echo "SERVER_IMAGE: FAIL (in a gate a skip fails: $1)"; exit 1; fi
  echo "SERVER_IMAGE: SKIP ($1)" | tee "$O/skipped.txt"; exit 77
}
CIDS=()
cleanup() { local c; for c in "${CIDS[@]}"; do "$PODMAN" rm -f -t 1 "$c" > /dev/null 2>&1; done; }
trap cleanup EXIT
die() { echo "SERVER_IMAGE: FAIL ($1; $(( $(date +%s) - T0 )) s)"; exit 1; }
command -v "$PODMAN" > /dev/null || skip "podman is not installed"
"$PODMAN" info > "$O/podman-info.txt" 2>&1 || skip "podman does not work here ($(tail -1 "$O/podman-info.txt" | cut -c1-120))"
[ -f "$CF" ] || die "no Containerfile at $CF"

# ---- 1. the image ----------------------------------------------------------------------------------------------------
CTX=$O/context
if [ -n "${OB_IMAGE_PROGRAMS:-}" ]; then
  BUILD_ARGS=(--build-arg PROGRAMS=prebuilt); mkdir -p "$CTX"
  cp -p "$OB_IMAGE_PROGRAMS/ob-server" "$OB_IMAGE_PROGRAMS/ob-verify-worker" "$CTX/" || die "no programs in $OB_IMAGE_PROGRAMS"
  SRC_HASH=$(sha256sum "$CTX/ob-server" "$CTX/ob-verify-worker" | sha256sum | cut -c1-12)
else
  BUILD_ARGS=()
  if [ ! -d "$CTX/crates" ]; then
    mkdir -p "$CTX"
    (cd "$REPO" && git ls-files -co --exclude-standard -z | tar --null -T - -cf -) | tar -x -C "$CTX" || die "the source context"
  fi
  SRC_HASH=$(cd "$REPO" && git ls-files -co --exclude-standard -z | xargs -0 sha256sum 2> /dev/null | sha256sum | cut -c1-12)
fi
IMG=${IMAGE:-localhost/ob-server-check:$(cat "$CF" | sha256sum | cut -c1-6)-$SRC_HASH}
if "$PODMAN" image exists "$IMG"; then echo "image: $IMG (kept from an earlier run)"
else
  echo "building $IMG (log $O/build.log)"
  "$PODMAN" build -t "$IMG" -f "$CF" "${BUILD_ARGS[@]}" --jobs 1 "$CTX" > "$O/build.log" 2>&1 || {
    if grep -qiE 'resolve|no such host|connection refused|i/o timeout|network is unreachable|dial tcp|temporary failure' "$O/build.log"; then
      skip "the image's base or the crates cannot be fetched here (no network): $(grep -iE 'resolve|no such host|dial tcp|unreachable|timeout' "$O/build.log" | tail -1 | cut -c1-140)"
    fi
    tail -15 "$O/build.log"; die "the image did not build ($O/build.log)"
  }
fi

# ---- 2. what is in the image -----------------------------------------------------------------------------------------
UID_IN=$("$PODMAN" image inspect "$IMG" --format '{{.Config.User}}')
case $UID_IN in "" | 0 | 0:* | root | root:*) die "the image runs as root (User '$UID_IN')" ;; esac
"$PODMAN" run --rm --entrypoint sh "$IMG" -c '
  [ "$(id -u)" != 0 ] || { echo "runs as root"; exit 1; }
  [ -x /usr/local/bin/ob-server ] && [ -x /usr/local/bin/ob-verify-worker ] || { echo "the programs are missing"; exit 1; }
  [ -d /game ] && [ -z "$(ls -A /game)" ] || { echo "/game is not an empty folder"; exit 1; }
  bad=$(find / -xdev \( -iname "speed2.exe" -o -iname "*.lzc" -o -iname "globalb.bun" -o -iname "*.bun" -o -iname "*.viv" -o -iname "*.fng" \) 2> /dev/null | head -3)
  [ -z "$bad" ] || { echo "game files in the image: $bad"; exit 1; }
  echo "user $(id -u):$(id -g), programs there, /game empty, no game files"' > "$O/inspect.txt" 2>&1 \
  || { cat "$O/inspect.txt"; die "the image's contents"; }
echo "image: $(cat "$O/inspect.txt")"

# ---- 3. start it -----------------------------------------------------------------------------------------------------
DATA=$O/data; GAME=$O/game; KEYS=$O/keys
mkdir -p "$DATA" "$GAME" "$KEYS"; chmod 700 "$DATA" "$KEYS"
PORT=${PORT:-$(python3 -c 'import socket; s=socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')}
NAME=ob-server-check-$$
NETWORK=${NETWORK:-pasta}
RUN=("$PODMAN" run --name "$NAME" --network "$NETWORK" --read-only --tmpfs /tmp:rw,noexec,nosuid,size=64m --cap-drop=all --security-opt no-new-privileges
     --userns=keep-id:uid=10001,gid=10001 --user 10001:10001 -v "$DATA:/data" -v "$GAME:/game:ro")
CIDS+=("$NAME")
"${RUN[@]}" -d -p "$PORT:27040/udp" "$IMG" > "$O/start.txt" 2>&1 || { cat "$O/start.txt"; die "podman would not start the container"; }
FP=""
for _ in $(seq 60); do
  "$PODMAN" logs "$NAME" > "$O/server.log" 2>&1
  FP=$(sed -n 's/^certificate fingerprint: //p' "$O/server.log" | head -1)
  [ -n "$FP" ] && break
  [ "$("$PODMAN" inspect "$NAME" --format '{{.State.Running}}')" = true ] || break
  sleep 0.5
done
[ -n "$FP" ] || { tail -15 "$O/server.log"; die "the server did not start (log $O/server.log)"; }
grep -q '^== First start' "$O/server.log" && grep -q 'docs/server-privacy.md' "$O/server.log" && grep -qi 'responsible' "$O/server.log" \
  || die "no first-run text in the log"
[ "$("$PODMAN" inspect "$NAME" --format '{{.HostConfig.ReadonlyRootfs}}')" = true ] || die "the root is not read-only"
"$PODMAN" exec "$NAME" sh -c 'touch /usr/x 2> /dev/null' 2> /dev/null && die "the root file system is writable"
echo "server: started, fingerprint $FP, first-run text shown, root read-only"

# ---- 4. the test client ----------------------------------------------------------------------------------------------
CLIENT=${TEST_CLIENT:-}
if [ -z "$CLIENT" ]; then
  [ -n "${CARGO_TARGET_DIR:-}" ] || die "CARGO_TARGET_DIR is not set (the test client is built there)"
  CARGO_INCREMENTAL=0 cargo build --release --locked -p ob-server --example test_client > "$O/client-build.log" 2>&1 || { tail -10 "$O/client-build.log"; die "the test client did not build"; }
  CLIENT=$CARGO_TARGET_DIR/release/examples/test_client
fi
env -i PATH=/usr/bin:/bin "$CLIENT" "127.0.0.1:$PORT" "$FP" "$KEYS" "Check player" > "$O/client.txt" 2>&1 || { cat "$O/client.txt"; die "the test client could not connect and sign in"; }
grep -q '^signed in: new player' "$O/client.txt" || die "the client's answer: $(cat "$O/client.txt")"
echo "client: $(cat "$O/client.txt")"

# ---- 4b. the worker's lockdown inside the running container -----------------------------------------------------------
"$PODMAN" exec "$NAME" ob-server sandbox-check --game-dir /game > "$O/sandbox.txt" 2>&1 \
  || { cat "$O/sandbox.txt"; die "the verify worker's lockdown is not complete in the container (every run would be refused)"; }
grep -q '^sandbox: complete' "$O/sandbox.txt" || { cat "$O/sandbox.txt"; die "the sandbox probe did not say complete"; }
echo "worker: $(head -1 "$O/sandbox.txt" | sed 's/^verify worker [^:]*: //')"

# ---- 4c. the address the server sees ----------------------------------------------------------------------------------
LAN=$(ip -4 route get 1.1.1.1 2> /dev/null | awk '{for (i = 1; i < NF; i++) if ($i == "src") print $(i + 1)}' | head -1)
if [ -n "$LAN" ]; then SEEN_VIA=$LAN; else SEEN_VIA=127.0.0.1; fi
env -i PATH=/usr/bin:/bin "$CLIENT" "$SEEN_VIA:$PORT" "$FP" "$KEYS" --refused > "$O/client-refused.txt" 2>&1 || { cat "$O/client-refused.txt"; die "the refusal probe from $SEEN_VIA"; }
SEEN=""
for _ in $(seq 20); do
  "$PODMAN" logs "$NAME" 2>&1 | grep -q 'verified play: .* refused' && break; sleep 0.25
done
SEEN=$("$PODMAN" logs "$NAME" 2>&1 | sed -n 's/.*verified play: \(.*\) refused: .*/\1/p' | tail -1)
SEEN=${SEEN%:*}; SEEN=${SEEN#\[}; SEEN=${SEEN%\]}; SEEN=${SEEN#::ffff:}
[ -n "$SEEN" ] || die "the server logged no address for the refused probe"
# A client on this machine is not a remote player: pasta hands traffic that starts on the host to the container from its own
# link-local gateway (169.254.x.x, "spliced"), and keeps a remote client's address (its documentation). One machine cannot
# test the second half, so this says which case it saw; an address that is neither the client's nor pasta's gateway
# (slirp4netns and rootlessport show 10.0.2.x or the bridge's) is a failure: those modes hide the clients.
case $SEEN in
  "$SEEN_VIA") ADDR_NOTE="kept: $SEEN" ;;
  169.254.*) ADDR_NOTE="host-local client shown as pasta's gateway $SEEN (a remote client's address is kept by pasta per its documentation; not testable on one machine)" ;;
  *) die "the server sees the client at $SEEN, not $SEEN_VIA: network mode '$NETWORK' hides the clients' addresses, so the per-address limits would hit every player at once (use pasta)" ;;
esac
echo "address: network mode $NETWORK: $ADDR_NOTE"

# ---- 5. a clean stop -------------------------------------------------------------------------------------------------
# Timed until the server's process ended, not until podman has tidied up: that part took up to 24 s on a busy disk while the
# server itself was gone within a second.
T1=$(date +%s%3N)
"$PODMAN" stop -t 15 "$NAME" > /dev/null 2>&1
STOP_MS=$(( $("$PODMAN" inspect "$NAME" --format '{{.State.FinishedAt.UnixMilli}}') - T1 )) || die "podman does not say when the server ended"
CODE=$("$PODMAN" inspect "$NAME" --format '{{.State.ExitCode}}')
"$PODMAN" logs "$NAME" > "$O/server.log" 2>&1
[ "$CODE" = 0 ] || die "the server stopped with exit code $CODE after $STOP_MS ms (log $O/server.log)"
grep -q '^stopping' "$O/server.log" || die "no 'stopping' line in the log"
[ "$STOP_MS" -ge 0 ] && [ "$STOP_MS" -lt 5000 ] || die "the server ended $STOP_MS ms after the stop signal (limit 5000)"
"$PODMAN" rm "$NAME" > /dev/null 2>&1
echo "stop: exit code 0, 'stopping' in the log, $STOP_MS ms"

# ---- 6. the state is kept; the operator's command runs in the image ----------------------------------------------------
"$PODMAN" run --rm --read-only --cap-drop=all --security-opt no-new-privileges --userns=keep-id:uid=10001,gid=10001 --user 10001:10001 \
  -v "$DATA:/data" --entrypoint ob-server "$IMG" players --store /data/runs.sqlite > "$O/players.txt" 2>&1 || { cat "$O/players.txt"; die "ob-server players in the image"; }
grep -q 'Check player' "$O/players.txt" && grep -q '^1 players' "$O/players.txt" || { cat "$O/players.txt"; die "the player is not in the kept store"; }
NAME2=$NAME-again; CIDS+=("$NAME2")
"$PODMAN" run --name "$NAME2" --network "$NETWORK" -d --read-only --tmpfs /tmp --cap-drop=all --security-opt no-new-privileges --userns=keep-id:uid=10001,gid=10001 --user 10001:10001 \
  -v "$DATA:/data" -v "$GAME:/game:ro" "$IMG" > /dev/null 2>&1 || die "the second start"
for _ in $(seq 40); do "$PODMAN" logs "$NAME2" 2>&1 | grep -q '^certificate fingerprint' && break; sleep 0.5; done
"$PODMAN" stop -t 15 "$NAME2" > /dev/null 2>&1
"$PODMAN" logs "$NAME2" > "$O/server2.log" 2>&1
grep -q '^certificate fingerprint: '"$FP"'$' "$O/server2.log" || die "the second start has another certificate (the identity file is not kept)"
! grep -q '^== First start' "$O/server2.log" || die "the first-run text came again on a kept store"
"$PODMAN" rm "$NAME2" > /dev/null 2>&1
echo "state: the player and the identity survive a restart; no first-run text again"
echo "SERVER_IMAGE: PASS (image $IMG: non-root, no game files, rootless read-only start on $NETWORK, test client signed in, address: $ADDR_NOTE, worker lockdown probe complete in the container [a probe: no game files here, so no real run was verified], clean stop in $STOP_MS ms; $(( $(date +%s) - T0 )) s)"
