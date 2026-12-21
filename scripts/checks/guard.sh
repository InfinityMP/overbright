#!/bin/bash
# guard.sh LIMIT CMD…: runs CMD under a limit that a loaded machine cannot trip. Exit status: CMD's, or 124 when the limit hit.
#
#   guard.sh 900 CMD…       a plain number: `timeout 900 CMD…`, wall clock (the steps that do almost no compute: a hang is the only way to be slow)
#   guard.sh cpu:600 CMD…   a step that compiles. Its time is not the wall clock (at load 100+ a 45 CPU-second compile takes
#                           15 minutes, and a gate that fails for that fails from load, not from its code) but
#                             - CPU seconds the command's whole process tree used (cargo, rustc, linkers): more than the
#                               number means a runaway (an endless build script, a loop) and ends it;
#                             - progress: a tree that used no CPU and wrote no byte to its log for GUARD_STALL seconds
#                               (default 900) is hung (a deadlock, a lock nobody releases) and ends it.
#                           Compilers an sccache server (RUSTC_WRAPPER) runs in this repo's folder are not the tree's (they
#                           are the server's children, and another step of the same repo may own them): their CPU only
#                           counts as progress, never toward the limit, so a hang is caught and a runaway compiler in
#                           the server is not (the wasm32 build there is small; release_features is the one at risk).
#                           The tree is the command's session and every descendant of it, also those in sessions of their own
#                           (a step that runs another guard.sh: selfcheck.sh's nested checks.sh). A starved tree still gets CPU ticks and so counts as alive; a tree something stopped (SIGSTOP:
#                           the disk drain pauses compilers for up to 15 minutes) is paused, not hung. Its wall
#                           time is unlimited.
# The reason of a kill is printed to stderr (the step's log): "guard: …". Poll step GUARD_POLL seconds (default 5).
set -u
lim=${1:?usage: guard.sh LIMIT CMD…}; shift
case $lim in
  cpu:*) cpu=${lim#cpu:} ;;
  *) exec timeout "$lim" "$@" ;;
esac
stall=${GUARD_STALL:-900}; poll=${GUARD_POLL:-5}; tck=$(getconf CLK_TCK 2> /dev/null || echo 100)
setsid "$@" &
pid=$!                       # setsid() without a fork here: the session id is the pid
killall_() { kill -TERM -- "-$pid" 2> /dev/null; sleep 3; kill -KILL -- "-$pid" 2> /dev/null; }
trap 'killall_; exit 143' TERM INT HUP
# CPU ticks of the session: live processes' own time plus the time of the children they have waited for. Prints
# "TICKS PAUSED" and then one "PID TICKS STOPPED" line per compiler an sccache server runs (RUSTC_WRAPPER: the rustc of
# our build is the server's child, not ours): progress only when their working folder is under this repo (below).
ticks() {
  awk -v sid="$pid" '{ f = $0; i = index(f, "("); j = 0; for (k = length(f); k > 0; k--) if (substr(f, k, 1) == ")") { j = k; break }
    pid_ = substr(f, 1, i - 2) + 0; comm = substr(f, i + 1, j - i - 1); sub(/^.*\) /, "", f); split(f, a, " ")   # a[1]=state a[2]=ppid a[4]=session a[12]=utime
    c = a[12] + a[13] + a[14] + a[15]; z_ = (a[1] == "T" || a[1] == "t")
    cm[pid_] = comm; pp[pid_] = a[2]; tk[pid_] = c; zz[pid_] = z_; ss[pid_] = a[4] }
    END { # the tree: the command session, and every descendant of the command (a step that runs its own guard.sh or setsid has the
          # work in sessions of its own: selfcheck.sh runs checks.sh, whose cargo build is such a tree)
      for (q in pp) { m = (ss[q] == sid); x = q; for (n = 0; !m && x > 1 && n < 64; n++) { if (x == sid) m = 1; x = pp[x] }
        if (m) { t += tk[q]; if (zz[q]) z = 1 } }
      print t + 0, z + 0
      for (q in pp) if (cm[pp[q]] == "sccache" && cm[q] != "sccache") print q, tk[q], zz[q] }' < <(cat /proc/[0-9]*/stat 2> /dev/null)  # cat: a process that ends mid-scan is no error
}
declare -A prev; alive=0; mine=${GUARD_REPO:-$PWD}
best=0 last_prog=$SECONDS last_out=-1
while kill -0 "$pid" 2> /dev/null; do
  sleep "$poll"
  alive=0
  { read -r t paused; while read -r q qt qz; do
      case "$(readlink "/proc/$q/cwd" 2> /dev/null)" in "$mine"|"$mine"/*) ;; *) continue ;; esac
      d=$((qt - ${prev[$q]:-0})); [ "$d" -gt 0 ] && alive=1; prev[$q]=$qt
      [ "$qz" = 1 ] && paused=1
    done; } < <(ticks)
  [ "${t:-0}" -gt "$best" ] && { best=$t; last_prog=$SECONDS; }
  [ "$alive" = 1 ] && last_prog=$SECONDS
  [ "${paused:-0}" = 1 ] && last_prog=$SECONDS   # stopped from outside (SIGSTOP, e.g. the machine's disk drain): paused, not hung
  o=$(stat -L -c %s /proc/$$/fd/1 2> /dev/null || echo 0)
  [ "$o" != "$last_out" ] && { last_out=$o; last_prog=$SECONDS; }
  if [ $((best / tck)) -gt "$cpu" ]; then
    echo "guard: $((best / tck)) CPU seconds used, limit $cpu (wall $SECONDS s): runaway, ended" >&2; killall_; wait "$pid" 2> /dev/null; exit 124
  fi
  if [ $((SECONDS - last_prog)) -ge "$stall" ]; then
    echo "guard: no CPU and no output for $stall s (used $((best / tck)) CPU s in $SECONDS s wall): hung, ended" >&2; killall_; wait "$pid" 2> /dev/null; exit 124
  fi
done
wait "$pid"
