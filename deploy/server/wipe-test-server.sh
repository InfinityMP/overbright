#!/bin/bash
# Wipes a TEST server (docs/testing-an-online-test-server.md, #783): tells the players why, stops the server, removes
# what it keeps, starts it again, and says what changed. A test server may be reset at any time; this is how, in the
# same way every time.
#
#   wipe-test-server.sh --config FILE [--notice TEXT] [--stop-cmd CMD] [--start-cmd CMD]
#
#   --config FILE     the server's ob-server.conf. It must name `identity` (the files that hold the server's key, its
#                     codes) and `reset-notice-file` (where the notice is left for the server to read as it stops).
#   --notice TEXT     what the players' games show as the reason they were disconnected (one line, up to 120 characters
#                     the game's font draws; default: "Test server reset: your place there is gone. Join again with the
#                     new code.")
#   --stop-cmd CMD    how this machine stops the server (default: systemctl stop ob-server). The server must stop on
#                     SIGTERM, which every start the guide shows does; the players are shown the notice as it stops.
#   --start-cmd CMD   how it starts again (default: systemctl start ob-server)
#
# What it removes: the identity file and its .secret (so every join code, saved or typed, stops working and the server's
# key changes), and the notice file after it was read. What it never touches: the config, the ban list, the program, the
# logs. It lists every file it removed, and refuses to run when the config names no identity (a server that keeps
# nothing has nothing to wipe: restart it).
#
# Exit: 0 wiped and started, 1 a step failed (the message says which), 2 usage.
set -u -o pipefail
CONF="" NOTICE="Test server reset: your place there is gone. Join again with the new code." STOP="systemctl stop ob-server" START="systemctl start ob-server"
die() { echo "wipe-test-server: $*" >&2; exit "${2:-1}"; }
while [ $# -gt 0 ]; do
  case $1 in
    --config) CONF=${2:?--config needs a file}; shift 2 ;;
    --notice) NOTICE=${2:?--notice needs text}; shift 2 ;;
    --stop-cmd) STOP=${2:?--stop-cmd needs a command}; shift 2 ;;
    --start-cmd) START=${2:?--start-cmd needs a command}; shift 2 ;;
    -h | --help) sed -n '2,/^set -u/p' "$0" | sed '$d; s/^# \{0,1\}//'; exit 0 ;;
    *) die "unknown option $1 (see --help)" 2 ;;
  esac
done
[ -n "$CONF" ] || die "--config FILE is needed (see --help)" 2
[ -r "$CONF" ] || die "cannot read the config file $CONF" 2
# value of a `name = value` line of the config (the last one wins, as the server reads it)
setting() { sed -n "s/^[[:space:]]*$1[[:space:]]*=[[:space:]]*//p" "$CONF" | sed 's/[[:space:]]*$//; s/^"\(.*\)"$/\1/' | tail -1; }
ID=$(setting identity)
NOTE=$(setting reset-notice-file)
[ -n "$ID" ] || die "the config names no 'identity': the server keeps nothing to wipe (restart it instead)"
[ -n "$NOTE" ] || die "the config names no 'reset-notice-file': without it the players would see only \"the server stopped\". Add 'reset-notice-file = PATH' and restart once, then wipe."
case $NOTICE in *$'\n'*) die "the notice is one line" 2 ;; esac
[ ${#NOTICE} -le 120 ] || die "the notice is ${#NOTICE} characters; the game shows up to 120" 2
LC_ALL=C grep -q '[^ -~]' <<< "$NOTICE" && die "the notice holds characters outside plain ASCII; keep to letters, digits and punctuation" 2

echo "wipe: notice for the players: $NOTICE"
printf '%s\n' "$NOTICE" > "$NOTE" || die "cannot write the notice file $NOTE"
echo "wipe: stopping the server ($STOP)"
bash -c "$STOP" || die "the stop command failed: $STOP"
removed=0
for f in "$ID" "$ID.secret" "$NOTE"; do
  if [ -e "$f" ]; then rm -f -- "$f" && { echo "wipe: removed $f"; removed=$((removed + 1)); }; fi
done
echo "wipe: $removed file(s) removed; the config and the ban list are kept"
echo "wipe: starting the server ($START)"
bash -c "$START" || die "the start command failed: $START (the state is already wiped; start the server by hand)"
echo "wipe: done. Every old join code is dead; read the new ones from the server's log. Run the smoke case next."
