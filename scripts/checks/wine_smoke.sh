#!/bin/bash
# The Windows build under Wine, headless (docs/developing/checks.md "Wine smoke", docs/playing/platform-windows.md).
#
#   wine_smoke.sh OUTDIR [LINUX_BIN]            the smoke run (report-only in checks.sh full)
#   wine_smoke.sh --selfcheck OUTDIR [LINUX_BIN] every check against a broken input: each must FAIL
#   wine_smoke.sh --env-check OUTDIR            the runs' environment on a stand-in for wine (no Wine needed;
#                                               scripts/checks/selfcheck.sh runs it on broken copies too)
#
# The Windows game with the developer harness (`game.exe`, x86_64-pc-windows-gnu): $WINE_EXE, else built here
# with scripts/release/container/build.sh --windows --dev-harness --fast into $WINE_BUILD (default
# $CARGO_TARGET_DIR/wine-smoke-build; the crate cache and target dir are kept there between runs).
# LINUX_BIN (default $CARGO_TARGET_DIR/release/game, a dev-harness build): the reference shots, made here
# with the same settings unless $WINE_REF holds <target>.png already (checks.sh passes its own shots).
# Steps, each a line in OUTDIR/wine_smoke.txt:
#   harness     `game.exe --dev-harness` says "dev-harness: on"
#   version     `--version` exits 0 and names windows-x86_64
#   check_game  `--check-game <the game, as a Z:\ path>` exits 0 and finds every file
#   selftest    `--selftest` on Vulkan exits 0
#   vk_<t>      `--shot <t>` on Vulkan (winevulkan -> the host's driver) for each t in $WINE_SHOTS
#               (default "main explore race qrcars career"): exits 0, the log names a Vulkan adapter,
#               and the image matches the Linux one within the tolerance
#   vk_fallback `--shot explore` on Vulkan without the features DX12 lacks (NFSU2_GPU_DROP=multiview,
#               pipeline_cache): the fallbacks run, the log says so, the image matches Linux's with the same drop
#   dx12_main   `--shot main` on DX12 (Wine's vkd3d): PASS within the tolerance; XFAIL when Wine's own FXC
#               (d3dcompiler_47, vkd3d-shader) rejects wgpu's shader model 5.1 sampler heap and no DXC is
#               given ($WINE_DXC_DIR: a folder with dxcompiler.dll [dxil.dll], copied next to the exe); else FAIL
#   shops       `--bench shops 12` on Vulkan (the body shop's list, the list stepped through with each previewed car built
#               on a thread, the paint shop, the doors' decals): exits 0 with no screen's resident memory growing over
#               $WINE_SHOPS_MAX_MB (default 4) MB a second (issue #678: each ended thread's heap was kept in this build)
#   prepare     `--prepare` on Vulkan exits 0 with ok=1; `--probe` then says prepared=1 (docs/developing/prepare.md)
#   dx12_prepare the same on DX12 (no pipeline cache on disk there); XFAIL as dx12_main without a DXC
# The launcher (overbright.exe beside the build's game: $WINE_LAUNCHER, else dist/windows/overbright.exe; skipped
# when there is none; LINUX_LAUNCHER, default $CARGO_TARGET_DIR/release/overbright, draws the references):
#   l_render_<s>  `overbright.exe --render <s>` (the Mods page and its HUD states, the browser for the HUD mod,
#               the first-run screen) matches the Linux launcher's render within the tolerance
#   l_list      `--list-folder <a folder with accents, as a drive-letter path over 300 characters> hud` lists
#               the ZIP, the 7-Zip file and the extracted folder there with their notes
#   l_hud       `--add-hud-mod` with the HUD mod stand-in (scripts/checks/hud_mod_standin.py) in that folder:
#               "ok: HUD mod set up", the pack in the data folder (NFSU2_DATA_DIR, inside OUTDIR)
#   l_tpf       `--add-packages` with a package made for another game: its result line says so
#   l_start     tests/launcher_start.sh under Wine (the game.exe's --crash-test as the game; launcher.log; a test panic: exit 101): the failed start
#               opens the failure screen, a second launcher is refused, Play from the window fails again
#   l_mouse     tests/launcher_mouse.sh under Wine: the folder browser by the mouse alone (wheel, double clicks,
#               scroll bar, Open, the back button, places, path parts, This PC and the drives), the game folder
#               chosen and a package added by clicks
#   w_window    the game in its window (no flags, as a player starts it, without NFSU2_HEADLESS_ONLY; Vulkan through Mesa's software
#               present, MESA_VK_WSI_DEBUG=sw: Xvfb has no DRI3): reads the monitor and its modes (a display
#               mode without its fields must not stop it, docs/notes/graphics/resolutions.md), starts and reaches the title
#               screen ("boot: the title screen"; Enter skips the boot movies), no panic line
#   w_link      Studio's link: `game.exe --simulate-world --studio-link` on a map mod made here; the files are written as
#               Studio writes them: a probe and the opt-in "what did the game load" question are answered (game.txt,
#               loaded.txt) and a stop ends the run, no panic line
#   l_play      the launcher with "Start the game directly" set starts game.exe beside it: the game's own log
#               (in the launcher's data folder) reaches the title screen, no panic line in either log
# A program the checks' scoped build left out (WINE_UNBUILT from checks.sh: a crate outside the affected test set) is not
# built in this run: a step that needs it is SKIP ("not built in this scope"), never FAIL; a full run names none.
# Studio (overbright-studio.exe beside the build's game: $WINE_STUDIO, else dist/windows/overbright-studio.exe; when the
# build is made here it must be there, with WINE_EXE given and none found it is skipped; LINUX_STUDIO, default
# $CARGO_TARGET_DIR/<profile>/overbright-studio, draws the references with the same arguments). Its World and Races
# workspaces are the map editor:
#   s_start     `overbright-studio.exe --shot` (Home, no map mod open, 1280x720) on Vulkan: exits 0, a PNG of that size,
#               the image matches the Linux Studio's within the tolerance
#   s_props     the same with a map mod made here open on the city in World (the 3D view: the world loaded and drawn
#               by the game's renderer under Wine), 1280x720; the view is not the same run to run even on Linux, so
#               the comparison is reported and the view must not be one flat colour
#   s_races     the same mod in Races on the 2D road-network map at 1600x960 and display scale 1.5
# Every log is grepped for panic / validation-error lines (any one fails its step).
# rc 137 from Wine after the program's own exit (wine_exit_note.c, "Wine's end of a finished program" below) counts
# as the status the program exited with; the line "wine_exit_kills:" lists those runs.
# Tolerance (pixdiff): at most $WINE_TOL_PIXELS pixels differ (default 64) and no channel by more than
# $WINE_TOL_DIFF (default 4). Measured 2026-11-12: Wine+winevulkan on RADV gives byte-identical images
# (0 pixels) for every default target; the margin covers the Linux gate's known 1-4 px quirk (channel diff 1).
# The prefix (with the Windows asset cache) and tmp/ are removed at the end unless WINE_KEEP_PREFIX=1.
# Exit: 0 every step passed (XFAIL counts as passed), 1 a step failed, 3 skipped (no wine / Xvfb / podman
# without WINE_EXE; "WINE_SMOKE: SKIP (...)"). Last line: "WINE_SMOKE: PASS|FAIL (steps)|SKIP (why) (N s)".
# A private Xvfb (-displayfd: a free display) and a private WINEPREFIX under OUTDIR; every process is waited
# for by PID; at the end only this prefix's wineserver (wineserver -k with its WINEPREFIX) and our Xvfb (its
# PID) are stopped. Nothing is killed by name; no window can reach the player's desktop: every Wine process gets
# DISPLAY = our Xvfb, no WAYLAND_DISPLAY and XDG_RUNTIME_DIR = OUTDIR/xdg, the prefix is pinned to x11. The
# windowed runs (w_window, l_play) drop NFSU2_HEADLESS_ONLY (checks.sh exports it); every other run sets it.
# Not proved here: docs/developing/checks.md "Wine smoke" (real drivers, DX12 on real hardware, NTFS, audio, pads,
# pacing, fullscreen, DPI).
set -u -o pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/../lib/common.sh"
ck_local_env
REPO=$(cd "$HERE/../.." && pwd)
SELFCHECK=0 ENVCHECK=0
[ "${1:-}" = --selfcheck ] && { SELFCHECK=1; shift; }
[ "${1:-}" = --env-check ] && { ENVCHECK=1; shift; }
O=${1:?usage: wine_smoke.sh [--selfcheck|--env-check] OUTDIR [LINUX_BIN]}
mkdir -p "$O"; O=$(cd "$O" && pwd)
# The prefix (about 1 GB once the Windows asset cache is in) and the runs' scratch data folders are short-lived: with
# CK_FAST_TMP set (scripts/local.env, docs/developing/checks.md "RAM temp folders") they live in RAM and are removed
# at the end; WINE_KEEP_PREFIX=1 keeps them, so it keeps them on the disk. Logs, shots and results stay in OUTDIR.
PFX=$O/prefix TMPD=$O/tmp FASTWS=""
if [ "${WINE_KEEP_PREFIX:-0}" != 1 ] && ck_fast_open checks 4096; then
  FASTWS=$(ck_fast_sub "wine-smoke-$$") && PFX=$FASTWS/prefix TMPD=$FASTWS/tmp || FASTWS=""
  [ -z "$FASTWS" ] || { echo "wine_smoke: prefix and scratch folders in RAM ($FASTWS)"; trap 'rm -rf "$FASTWS"; ck_fast_close' EXIT; }
fi
# The game's asset cache: the caller's NFSU2_CACHE_DIR, else a folder of this run (never the player's cache).
export NFSU2_CACHE_DIR="${NFSU2_CACHE_DIR:-${FASTWS:-$O}/cache}"
TGT=${CARGO_TARGET_DIR:-$REPO/target}
LBIN=${2:-$TGT/$CK_PDIR/game}
PIXDIFF=${PIXDIFF:-$TGT/$CK_PDIR/examples/pixdiff}
SHOTS=${WINE_SHOTS:-main explore race qrcars career}
TOL_PX=${WINE_TOL_PIXELS:-64}
TOL_D=${WINE_TOL_DIFF:-4}
T0=$(date +%s)
REP="$O/wine_smoke.txt"; : > "$REP"
say() { echo "$*" | tee -a "$REP"; }
skip() { say "WINE_SMOKE: SKIP ($*) ($(( $(date +%s) - T0 )) s)"; exit 3; }

# ---- the steps (defined first: --env-check runs some of them on a stand-in for wine) ---------------------
DNUM="" XPID=""
cleanup() {
  WINEPREFIX="$PFX" W wineserver -k > /dev/null 2>&1
  [ -n "$XPID" ] && kill "$XPID" 2> /dev/null && wait "$XPID" 2> /dev/null
  # The prefix holds the Windows asset cache (~1 GB): removed unless WINE_KEEP_PREFIX=1.
  [ "${WINE_KEEP_PREFIX:-0}" = 1 ] || rm -rf "$PFX" "$TMPD"
  [ -z "$FASTWS" ] || rm -rf "$FASTWS"
  ck_fast_close
}
# Every Wine process of this run, the env-check's stand-in included: our prefix, and Wine's own sound drivers off
# (ALSA, PulseAudio, OSS, CoreAudio: Wine plays through none of them, whatever the program asks for; the prefix's
# Drivers\Audio is emptied too once it exists). The env-check reads this list from every run's environment.
wine_env() {
  export WINEPREFIX="$PFX" WINEDEBUG=${WINEDEBUG:--all} WINEDLLOVERRIDES="mscoree=;mshtml=;winealsa.drv=;winepulse.drv=;wineoss.drv=;winecoreaudio.drv="
}
# Every Wine process: our Xvfb only, with a runtime folder of our own (winex11 would take Wayland first if it
# were set, and without an X display Wine looks for the desktop's Wayland socket in XDG_RUNTIME_DIR).
W() { env -u WAYLAND_DISPLAY -u XDG_SESSION_TYPE XDG_RUNTIME_DIR="$O/xdg" DISPLAY=":$DNUM" "$@"; }
# The windowed runs (the game and the launcher as a player starts them): the same, and without the check set's
# NFSU2_HEADLESS_ONLY (checks.sh exports it for everything it starts; the game refuses to open a window with it,
# and Wine hands the Unix environment to the Windows program). Only ever on our own display, and never heard:
# NFSU2_AUDIO_HOST=none (the game opens no sound device) on top of the prefix without a sound driver.
# NFSU2_KEEP_RUNNING: the window nobody focuses keeps running (In the background is Pause by default).
WWIN() {
  [ -n "$DNUM" ] || ck_die "a windowed run without our own display"
  env -u WAYLAND_DISPLAY -u XDG_SESSION_TYPE -u NFSU2_HEADLESS_ONLY XDG_RUNTIME_DIR="$O/xdg" DISPLAY=":$DNUM" NFSU2_AUDIO_HOST=none NFSU2_KEEP_RUNNING=1 "$@"
}
# wp PATH: PATH as Wine's programs see it. winepath -w cuts its answer at MAX_PATH (Wine 11: a 282-character
# folder came back as its first 257 characters, a folder that does not exist); a path outside the prefix's
# drive_c is the Z: drive (the root) and the path with backslashes, so a cut answer is replaced by that. A cut
# answer is not always a clean prefix (with accents, Wine 11.22 ends it in a stray character), so an answer of
# 250 characters or more counts as cut whatever its tail.
wp() {
  local w z="Z:${1//\//\\}"
  w=$(WINEPREFIX="$PFX" W winepath -w "$1" 2> /dev/null)
  case $z in "$w"?*) w=$z ;; esac
  [ ${#w} -ge 250 ] && w=$z
  printf '%s\n' "$w"
}
FAIL=() XFAIL=() REAPED=() SKIPPED=()
# Wine's end of a finished program: once a Windows program has closed its wineserver connection on its way out,
# the server sends its Unix process SIGKILL if it is still there about 0.5 s later (server/process.c,
# process_sigkill); on a busy machine the C library's exit handlers (the Vulkan driver's) can take that long, so a
# program that did all its work and exited with 0 comes back as rc 137. NOTE_SO (wine_exit_note.c, built with cc
# below; empty without cc) is preloaded into every wrun: exit() writes the status it was given to the run's
# OUTDIR/tmp/NAME/exit-note/<pid> first. rc 137 with the program's own note counts as that status (listed at the
# end, "wine_exit_kills:"); rc 137 without one (killed before it exited) stays 137.
NOTE_SO=""
# exit_note DIR EXE: the status EXE's process wrote to DIR on its way out (empty: none, or more than one).
exit_note() {
  local s; s=$(cat "$1"/* 2> /dev/null | awk -v e="exe=$(basename "$2")" '$2 == e && $1 ~ /^status=[0-9]+$/ { print substr($1, 8) }')
  [ "$(printf '%s' "$s" | grep -c .)" = 1 ] && printf '%s\n' "$s"
}
# build_note: NOTE_SO from wine_exit_note.c (OUTDIR/wine_exit_note.so); stays empty without cc, or when OUTDIR has a
# space or a colon (LD_PRELOAD splits on them). Says which.
build_note() {
  local so="$O/wine_exit_note.so"
  case $O in *[\ :]*) say "exit notes: off (OUTDIR has a space or a colon): a Wine kill after exit stays rc 137"; return ;; esac
  if command -v cc > /dev/null && cc -O2 -shared -fPIC -o "$so" "$HERE/wine_exit_note.c" -ldl > "$O/wine_exit_note.log" 2>&1; then
    NOTE_SO=$so; say "exit notes: on ($so)"
  else
    say "exit notes: off (no cc, or it failed: $O/wine_exit_note.log): a Wine kill after exit stays rc 137"
  fi
}
# wrun NAME TIMEOUT EXE ARGS…: one Wine run (log OUTDIR/NAME.log) with the variables in WENV, waited for
# by PID; sets RC, BAD, SECS.
WENV=()
wrun() {
  local name=$1 to=$2 exe=$3; shift 3
  mkdir -p "$TMPD/$name"
  local tw; tw=$(wp "$TMPD/$name")
  local note="$TMPD/$name/exit-note"; rm -rf "$note"; mkdir -p "$note"
  local pre=(OB_WINE_EXIT_NOTE="$note"); [ -n "$NOTE_SO" ] && pre+=(LD_PRELOAD="$NOTE_SO${LD_PRELOAD:+ $LD_PRELOAD}")
  local t=$(date +%s)
  W "${WENV[@]}" "${pre[@]}" NFSU2_ROOT="$ROOT_W" OB_PRIVATE="$PRIV_W" XDG_DATA_HOME="$tw" TMP="$tw" TEMP="$tw" NFSU2_HEADLESS_ONLY=1 NFSU2_SHOT_CLOCK=${SHOT_CLOCK-0} \
    RUST_LOG="${RUST_LOG:-info},naga=warn,wgpu_hal=warn,wgpu_core=warn" timeout "$to" wine "$exe" "$@" > "$O/$name.log" 2>&1 &
  wait $!; RC=$?
  if [ $RC = 137 ]; then
    local st; st=$(exit_note "$note" "$exe")
    [ -n "$st" ] && { REAPED+=("$name($st)"); RC=$st; }
  fi
  SECS=$(( $(date +%s) - t ))
  BAD=$(ck_bad "$O/$name.log")
}
# result NAME OK DETAIL: a step's line; OK = ok | XFAIL | anything else (a failure).
# A step's duration is the time since the previous step's result (the steps run one after the other); every
# duration is printed at the end ("step_seconds:"), so a slow run shows where it was slow.
LAST_T=$(date +%s) DURS=() EVID=()
# evidence NAME SECS DETAIL: a failed step keeps its log, its work folders (screen.txt, PNGs) and its timing in
# $WINE_EVIDENCE_DIR (default `overbright-wine-evidence` in the system temp folder)/<date-time>-<rev>-NAME/, outside the gate folder that is
# deleted afterwards; the 20 newest folders stay. Not kept in --selfcheck / --env-check (broken inputs on purpose)
# unless WINE_EVIDENCE_DIR is set. Failing to keep evidence never changes the result.
evidence() {
  local n=$1 base=${WINE_EVIDENCE_DIR:-} d rev f
  if [ -z "$base" ]; then
    [ "$SELFCHECK" = 1 ] || [ "$ENVCHECK" = 1 ] && return 0
    base="${TMPDIR:-/tmp}/overbright-wine-evidence"
  fi
  rev=$(git -C "$REPO" rev-parse --short HEAD 2> /dev/null || echo norev)
  d="$base/$(date +%Y%m%d-%H%M%S)-$rev-$n"
  mkdir -p "$d" 2> /dev/null || return 0
  for f in "$O/$n.log" "$O/$n"*.png; do [ -f "$f" ] && cp -- "$f" "$d/"; done
  for f in "$O/$n" "$TMPD/$n"; do [ -d "$f" ] && { mkdir -p "$d/$(basename "$f")_dir"; cp -r -- "$f/." "$d/$(basename "$f")_dir/" 2> /dev/null; }; done
  printf 'step=%s\nseconds=%s\ndetail=%s\nrev=%s\ndate=%s\n' "$n" "$2" "$3" "$rev" "$(date -Is)" > "$d/timing.txt"
  EVID+=("$d")
  # Keep the 20 newest (the names start with the date-time); older ones go by literal path.
  local all=() old i
  while IFS= read -r f; do all+=("$f"); done < <(ls -1d "$base"/[0-9]*-*/ 2> /dev/null | sed 's:/$::' | sort)
  old=$(( ${#all[@]} - 20 ))
  for (( i = 0; i < old; i++ )); do rm -rf -- "${all[$i]}"; done
  return 0
}
# settle STEP: a step has ended, so nothing of it may be left. Stops this prefix's own Wine processes
# (wineserver -k with its WINEPREFIX, then -w for them to be gone: what the step started, a launcher or game
# its script could not end included; nothing is ever killed by name) and checks our display has no window
# left (up to 10 s for the X server to see the clients go). A window that stays is the STEP's failure, said
# so, so the next step does not fail with "another window on the display" for something it did not start.
# Skipped without our display (--env-check) or without xdotool.
settle() {
  [ -n "$DNUM" ] && command -v xdotool > /dev/null || return 0
  local i n
  WINEPREFIX="$PFX" timeout 20 wineserver -k > /dev/null 2>&1
  WINEPREFIX="$PFX" timeout 30 wineserver -w > /dev/null 2>&1
  for i in $(seq 50); do
    n=$(DISPLAY=":$DNUM" xdotool search --onlyvisible --name . 2> /dev/null | wc -l)
    [ "$n" = 0 ] && return 0
    sleep 0.2
  done
  return 1
}
result() {
  local now secs; now=$(date +%s); secs=$(( now - LAST_T )); LAST_T=$now; DURS+=("$1=${secs}s")
  case $2 in
    ok) say "$1: ok $3" ;;
    XFAIL) XFAIL+=("$1"); say "$1: XFAIL $3" ;;
    *) FAIL+=("$1"); say "$1: FAIL $3"; evidence "$1" "$secs" "$3" ;;
  esac
  if ! settle; then
    FAIL+=("$1_leftover"); say "$1_leftover: FAIL the step ended with a window still on :$DNUM (a launcher or game it started was not ended)"
  fi
}
# not_built PROG: the scoped build left PROG out (checks.sh WINE_UNBUILT: the programs of the crates outside the
# scope's test set). A step that needs it is SKIP. A full run (CHECKS_SCOPE=all, a nightly, the release) names none,
# so a program missing there is a FAIL as before.
not_built() { case " ${WINE_UNBUILT:-} " in *" $1 "*) return 0 ;; esac; return 1; }
# skip_step NAME PROG: a step that needs PROG, which this run's scope did not build: reported, not failed.
skip_step() { say "$1: SKIP (not built in this scope: $2)"; SKIPPED+=("$1"); }
# missing_step NAME PROG DETAIL: a step whose program is missing: SKIP when the scope left PROG out, else FAIL.
missing_step() { if not_built "$2"; then skip_step "$1" "$2"; else result "$1" no "$3"; fi; }

# l_update: the launcher's updater on Windows against a FAKE newer release served from 127.0.0.1 only (a local HTTP
# server of this run, scripts/checks/update_fake_release.py, stopped by its PID; never the internet, never GitHub).
# The launcher is the developer-harness one ($WINE_LAUNCHER_DEV, else overbright.exe beside the build's game.exe):
# `--update-test <step>` runs the updater's own code step by step, and only that build takes its release list from
# OVERBRIGHT_UPDATE_TEST_URL (a loopback address; the shipping launcher has no such hook).
# The install folder is named like the game's own and holds a game file (SPEED2.EXE) and a portable data folder.
#   find / apply     the check finds 99.0.0; the zip is downloaded, its checksum verified, unpacked into the install's own staging
#                    folder and swapped into the install IN PLACE while the old program runs (a running program is renamed, not
#                    deleted); no second folder appears; the game file and the data stay
#   housekeeping     before the new version has started once: the replaced files stay; after `started`: removed (Windows refuses
#                    while the old program runs: said in the line; the next start removes them)
#   rollback         a second install, then the way back: the old files are back, the new ones gone (also the running program's)
#   mismatch         a wrong checksum is refused: nothing is installed, the install folder is as it was
upd_exe() { # upd_exe NAME DIR ARGS...: the launcher in DIR, one step
  local n=$1 d=$2; shift 2
  WENV=(OVERBRIGHT_UPDATE_TEST_URL="http://127.0.0.1:$UPORT/${UREL:-good}/releases" NFSU2_NO_PADS=1)
  wrun "$n" 120 "$(wp "$d")\\overbright.exe" --update-test "$@"
}
upd_tree() { # upd_tree DIR EXE: an old portable install that shares its folder with a game file
  mkdir -p "$1/data"; cp -f "$2" "$1/overbright.exe"
  echo "marker" > "$1/portable.txt"; echo "player" > "$1/data/keep.txt"; echo "game" > "$1/SPEED2.EXE"
}
upd_ls() { LC_ALL=C ls -A "$1" | tr '\n' ' '; }
check_update() { # check_update EXE
  local exe=$1 U="$TMPD/upd" why="" SPID UPORT n
  rm -rf "$U"; mkdir -p "$U"
  python3 -I "$REPO/scripts/checks/update_fake_release.py" "$exe" "$U/port" > "$O/l_update_server.log" 2>&1 &
  SPID=$!
  for _ in $(seq 100); do [ -s "$U/port" ] && break; sleep 0.1; done
  UPORT=$(cat "$U/port" 2> /dev/null)
  [ -n "$UPORT" ] || { kill "$SPID" 2> /dev/null; result l_update no "the fake release server did not start"; return; }
  local own="Need For Speed Underground 2"
  # --- A: find, swap in place while the old program runs, the replaced files stay until the new has started once, then go
  local A="$U/a"; mkdir -p "$A"; upd_tree "$A/$own" "$exe"
  UREL=good upd_exe l_update_find "$A/$own" find
  grep -q '^found: 99.0.0' "$O/l_update_find.log" || why="$why find(rc=$RC);"
  WENV=(NFSU2_NO_PADS=1)
  W "${WENV[@]}" OB_PRIVATE="$PRIV_W" NFSU2_HEADLESS_ONLY=1 XDG_DATA_HOME="$(wp "$TMPD")" TMP="$(wp "$TMPD")" timeout 300 wine "$(wp "$A/$own")\\overbright.exe" --update-test hold "$(wp "$U")\\release-hold" > "$O/l_update_hold.log" 2>&1 &
  local HPID=$!
  for _ in $(seq 150); do grep -q '^holding' "$O/l_update_hold.log" 2> /dev/null && break; sleep 0.2; done
  grep -q '^holding' "$O/l_update_hold.log" || why="$why hold-not-running;"
  UREL=good upd_exe l_update_apply "$A/$own" apply
  grep -q '^applied: ' "$O/l_update_apply.log" || why="$why apply(rc=$RC: $(grep -m1 -i 'error' "$O/l_update_apply.log" | cut -c1-80));"
  { [ -f "$A/$own/overbright.exe" ] && [ -f "$A/$own/NEW-VERSION.txt" ] && grep -q fresh "$A/$own/update-swap.txt" \
    && [ "$(cat "$A/$own/data/keep.txt" 2> /dev/null)" = player ] && [ -f "$A/$own/portable.txt" ] && [ "$(cat "$A/$own/SPEED2.EXE")" = game ]; } \
    || why="$why swap-wrong;"
  # in place: no second folder, no staging folder, the game file untouched, the old program's file moved into the backup
  [ "$(upd_ls "$A")" = "$own " ] || why="$why parent-folder: $(upd_ls "$A");"
  [ "$(upd_ls "$A/$own")" = ".overbright-update-backup NEW-VERSION.txt SPEED2.EXE data overbright.exe portable.txt update-swap.txt " ] || why="$why install-folder: $(upd_ls "$A/$own");"
  [ -f "$A/$own/.overbright-update-backup/overbright.exe" ] || why="$why no-backup;"
  # the new version has not started once: the replaced files stay
  upd_exe l_update_hk1 "$A/$own" housekeeping
  grep -q '^plan: nothing' "$O/l_update_hk1.log" && [ -d "$A/$own/.overbright-update-backup" ] || why="$why backup-removed-too-early;"
  upd_exe l_update_started "$A/$own" started
  grep -q '^noted' "$O/l_update_started.log" && grep -q started "$A/$own/update-swap.txt" || why="$why not-noted;"
  # the old program still runs from the backup: the removal is tried (Windows refuses; Wine may allow it)
  upd_exe l_update_hk2 "$A/$own" housekeeping
  grep -q '^plan: remove-backup' "$O/l_update_hk2.log" || why="$why hk2-plan;"
  local while_running; while_running=$(grep -m1 '^result:' "$O/l_update_hk2.log" | cut -c1-60)
  kill -0 "$HPID" 2> /dev/null || why="$why old-program-died;"
  touch "$U/release-hold"; wait "$HPID" 2> /dev/null
  upd_exe l_update_hk3 "$A/$own" housekeeping
  case $while_running in 'result: removed'*) grep -q '^plan: nothing' "$O/l_update_hk3.log" || why="$why hk3-after-removal;" ;;
    *) grep -q '^result: removed' "$O/l_update_hk3.log" || why="$why hk3-not-removed;" ;; esac
  [ "$(upd_ls "$A/$own")" = "NEW-VERSION.txt SPEED2.EXE data overbright.exe portable.txt " ] || why="$why not-clean: $(upd_ls "$A/$own");"
  # --- B: the way back (the program that runs is the new one: its file is moved out of the way, not deleted)
  local Bd="$U/b"; mkdir -p "$Bd"; upd_tree "$Bd/$own" "$exe"
  UREL=good upd_exe l_update_apply2 "$Bd/$own" apply
  upd_exe l_update_back "$Bd/$own" rollback
  grep -q '^rollback: .*overbright.exe' "$O/l_update_back.log" || why="$why rollback(rc=$RC);"
  [ "$(upd_ls "$Bd/$own")" = ".overbright-update-trash SPEED2.EXE data overbright.exe portable.txt " ] \
    || [ "$(upd_ls "$Bd/$own")" = "SPEED2.EXE data overbright.exe portable.txt " ] || why="$why back-not-clean: $(upd_ls "$Bd/$own");"
  [ "$(cat "$Bd/$own/data/keep.txt")" = player ] && [ ! -e "$Bd/$own/NEW-VERSION.txt" ] || why="$why back-lost-data;"
  # --- C: a mismatching checksum is refused
  local C="$U/c"; mkdir -p "$C"; upd_tree "$C/$own" "$exe"
  local before; before=$(upd_ls "$C/$own")
  UREL=bad upd_exe l_update_bad "$C/$own" install
  { [ "$RC" != 0 ] && grep -q "does not match the release's checksum" "$O/l_update_bad.log"; } || why="$why mismatch-not-refused(rc=$RC);"
  [ "$(upd_ls "$C/$own")" = "$before" ] && [ "$(upd_ls "$C")" = "$own " ] || why="$why mismatch-left-files: $(upd_ls "$C/$own");"
  # the server is ours: stopped by its PID after the same-command check
  ps -o args= -p "$SPID" 2> /dev/null | grep -q update_fake_release && kill "$SPID" 2> /dev/null; wait "$SPID" 2> /dev/null
  local ok=ok; [ -z "$why" ] || ok=no
  result l_update $ok "find, swap in place beside a game file while the old runs, replaced files kept until started (while running: ${while_running:-?}), back, mismatch refused${why:+: $why}"
}

finish() {
  if command -v xdotool > /dev/null; then
    say "windows on :$DNUM at the end: $(DISPLAY=":$DNUM" xdotool search --onlyvisible --name . 2> /dev/null | wc -l) (the shots are headless)"
  fi
  SECS=$(( $(date +%s) - T0 ))
  say "step_seconds: ${DURS[*]}"
  [ ${#REAPED[@]} = 0 ] || say "wine_exit_kills: ${REAPED[*]} (rc 137 from Wine after the program's own exit: its status counted)"
  X=""; [ ${#XFAIL[@]} -gt 0 ] && X=" xfail: ${XFAIL[*]};"
  Y=""; [ ${#SKIPPED[@]} -gt 0 ] && Y=" skip (not built in this scope): ${SKIPPED[*]};"
  if [ ${#FAIL[@]} = 0 ]; then say "WINE_SMOKE: PASS (${X# }$Y $SECS s)"; exit 0; fi
  E=""; [ ${#EVID[@]} -gt 0 ] && E=" evidence: ${EVID[*]};"
  say "WINE_SMOKE: FAIL (${FAIL[*]};$X$E $SECS s)"
  exit 1
}

# ---- the checks (each takes its input, so --selfcheck can hand it a broken one) --------------------------------
check_harness() { # EXE
  WENV=(); wrun harness 120 "$1" --dev-harness
  local ok=ok; grep -q '^dev-harness: on' "$O/harness.log" && [ $RC = 0 ] || ok=no
  result harness $ok "rc=$RC $(grep -v MESA "$O/harness.log" | head -1 | cut -c1-80)"
}
check_version() { # EXE
  WENV=(); wrun version 120 "$1" --version
  local v; v=$(grep -m1 '^Overbright ' "$O/version.log")
  local ok=ok; [ $RC = 0 ] && echo "$v" | grep -q 'windows-x86_64' || ok=no
  result version $ok "rc=$RC ${v:-no version line}"
}
check_game() { # EXE ROOT(Windows path)
  WENV=(); wrun check_game 300 "$1" --check-game "$2"
  local ok=ok; [ $RC = 0 ] && grep -qE 'ok: All [0-9]+ files' "$O/check_game.log" && [ "$BAD" = 0 ] || ok=no
  result check_game $ok "rc=$RC $(grep -m1 -E 'edition:|ok: All|missing|not' "$O/check_game.log" | cut -c1-100)"
}
check_selftest() { # EXE
  WENV=(WGPU_BACKEND=vulkan); wrun selftest 1800 "$1" --selftest
  local ok=ok; [ $RC = 0 ] && [ "$BAD" = 0 ] || ok=no
  result selftest $ok "rc=$RC panic/validation=$BAD $SECS s: $(grep -v MESA "$O/selftest.log" | tail -1 | cut -c1-100)"
}
check_shops() { # EXE
  # The shops' memory (`--bench shops`, crates/ob-game-dev/src/dev/bench/soak.rs): the bench fails a screen whose resident
  # memory grows faster than NFSU2_SOAK_MAX_MB a second; the steps' previews are built on threads as in the window.
  WENV=(WGPU_BACKEND=vulkan NFSU2_SOAK_MAX_MB="${WINE_SHOPS_MAX_MB:-4}"); wrun shops 900 "$1" --bench shops 12
  local ok=ok; [ $RC = 0 ] && [ "$(grep -c '^SHOPS ' "$O/shops.log")" = 4 ] && [ "$BAD" = 0 ] || ok=no
  result shops $ok "rc=$RC panic/validation=$BAD $SECS s: $(grep '^SHOPS ' "$O/shops.log" | sed -E 's/^SHOPS ([a-z]+): resident ([-+0-9.]+) MB.s.*/\1 \2/' | tr '\n' ' ')MB/s resident"
}
check_prepare() { # EXE
  # `--prepare` on Vulkan: ends with ok=1 and its stamp, which `--probe` then reports (docs/developing/prepare.md).
  WENV=(WGPU_BACKEND=vulkan); wrun prepare 900 "$1" --prepare
  local ok=ok; [ $RC = 0 ] && grep -q '^ok=1' "$O/prepare.log" && [ "$BAD" = 0 ] || ok=no
  local what="rc=$RC panic/validation=$BAD $SECS s: $(grep -c '^step=' "$O/prepare.log") steps, $(grep -m1 -o '^pipeline_cache=[01]' "$O/prepare.log"), $(grep -m1 -o '^pipelines=[0-9]*' "$O/prepare.log")"
  WENV=(WGPU_BACKEND=vulkan); wrun prepare_probe 120 "$1" --probe
  grep -q '^prepared=1' "$O/prepare_probe.log" || { ok=no; what="$what; the probe does not say prepared=1"; }
  result prepare $ok "$what"
}
check_prepare_dx12() { # EXE
  # The same on DX12 (no pipeline cache there: pipeline_cache=0). XFAIL as dx12_main when Wine's own FXC cannot
  # compile wgpu's shaders and no DXC is given.
  WENV=(WGPU_BACKEND=dx12); wrun dx12_prepare 900 "$1" --prepare
  local comp; comp=$(grep -m1 -oE 'DX12 shader compiler: [A-Z]+' "$O/dx12_prepare.log" | cut -c23-)
  local what="rc=$RC panic/validation=$BAD $SECS s [${comp:-?}]: $(grep -c '^step=' "$O/dx12_prepare.log") steps, $(grep -m1 -o '^pipeline_cache=[01]' "$O/dx12_prepare.log"), $(grep -m1 -o '^pipelines=[0-9]*' "$O/dx12_prepare.log")"
  if [ $RC = 0 ] && grep -q '^ok=1' "$O/dx12_prepare.log" && [ "$BAD" = 0 ]; then
    result dx12_prepare ok "$what"
  elif grep -q 'E5017: Aborting due to not yet implemented feature: Shader model 5.1+ resource array' "$O/dx12_prepare.log"; then
    result dx12_prepare XFAIL "$what: Wine's d3dcompiler_47 (vkd3d-shader) has no SM 5.1 resource arrays; give WINE_DXC_DIR"
  else
    result dx12_prepare no "$what: $(grep -v MESA "$O/dx12_prepare.log" | tail -1 | cut -c1-120)"
  fi
}
# until_title PID LOGGLOB: waits (up to the process's own timeout) for "boot: the title screen" in the newest
# file matching LOGGLOB, sending Enter to the game's window meanwhile (it skips the boot movies); then stops
# this prefix's processes (wineserver -k) and waits for PID. Sets TITLE (1 reached, 0 not).
until_title() {
  local pid=$1 glob=$2 f
  TITLE=0
  while kill -0 "$pid" 2> /dev/null; do
    f=$(ls -t $glob 2> /dev/null | head -1)
    if [ -n "$f" ] && grep -q 'boot: the title screen' "$f"; then TITLE=1; break; fi
    DISPLAY=":$DNUM" xdotool search --onlyvisible --name 'Need for Speed' key Return > /dev/null 2>&1
    sleep 1
  done
  WINEPREFIX="$PFX" wineserver -k > /dev/null 2>&1
  wait "$pid" 2> /dev/null
  f=$(ls -t $glob 2> /dev/null | head -1)
  [ -n "$f" ] && grep -q 'boot: the title screen' "$f" && TITLE=1
}
# sound_lines LOG…: the lines that say a sound device was opened or written to (the game's own "audio: … output
# at", ALSA's messages). A check run must have none: nothing a check starts may be heard.
sound_lines() {
  local n=0 f c
  for f in "$@"; do [ -f "$f" ] || continue; c=$(grep -caE 'audio: [A-Za-z0-9 ]+ output at|ALSA lib' "$f"); n=$(( n + ${c:-0} )); done
  echo $n
}
check_window() { # EXE
  mkdir -p "$TMPD/w_window"
  local tw; tw=$(wp "$TMPD/w_window")
  local t=$(date +%s)
  WWIN NFSU2_ROOT="$ROOT_W" NFSU2_DATA_DIR="$tw" TMP="$tw" TEMP="$tw" NFSU2_NO_PADS=1 MESA_VK_WSI_DEBUG=sw WGPU_BACKEND=vulkan \
    RUST_LOG="${RUST_LOG:-info},naga=warn,wgpu_hal=warn,wgpu_core=warn" timeout 180 wine "$1" > "$O/w_window.log" 2>&1 &
  until_title $! "$O/w_window.log"
  BAD=$(ck_bad "$O/w_window.log")
  local snd; snd=$(sound_lines "$O/w_window.log" "$O"/tmp/w_window/logs/game-*.log)
  local ok=ok; [ "$TITLE" = 1 ] && [ "$BAD" = 0 ] && [ "$snd" = 0 ] || ok=no
  result w_window $ok "$(( $(date +%s) - t )) s: title screen $([ "$TITLE" = 1 ] && echo reached || echo NOT reached), panic=$BAD, sound device lines=$snd; $(grep -m1 -oE 'monitor Some.*Resolution list rebuilt' "$O/w_window.log" | cut -c1-90)"
}
# check_link EXE: Studio's link (docs/modding/map-editor.md, "The test window stays open") under Wine: a headless
# simulation of a map mod made here is started with `--studio-link`; the files in the link folder are written by this
# script as Studio writes them (`command.txt`) and read as Studio reads them (`game.txt`, `loaded.txt`): a probe is
# answered, the opt-in "what did the game load" question is answered with a `loaded.txt`, and a stop ends the run.
# The link is plain files, so there is no pipe to check; what Wine can break is the atomic rename and the file times.
link_send() { # DIR SEQ OP: one command, through a temporary file as Studio writes it
  printf 'seq=%s op=%s\n' "$2" "$3" > "$1/command.tmp" && mv -f "$1/command.tmp" "$1/command.txt"
}
link_wait() { # DIR SEQ SECS: until game.txt says it dealt with command SEQ
  local i
  for ((i = 0; i < $3 * 2; i++)); do
    grep -q " seq=$2 .* ok=yes" "$1/game.txt" 2> /dev/null && return 0
    sleep 0.5
  done
  return 1
}
check_link() { # EXE
  local d="$TMPD/w_link"; rm -rf "$d"; mkdir -p "$d/data/maps/smoke" "$d/link"
  printf 'overbright-map 1\nname = Wine link\n' > "$d/data/maps/smoke/map.obmap"
  local t=$(date +%s) ok=ok why=""
  W NFSU2_ROOT="$ROOT_W" NFSU2_DATA_DIR="$(wp "$d/data")" TMP="$(wp "$d")" TEMP="$(wp "$d")" NFSU2_NO_PADS=1 NFSU2_HEADLESS_ONLY=1 \
    RUST_LOG="${RUST_LOG:-info},naga=warn,wgpu_hal=warn,wgpu_core=warn" \
    timeout 240 wine "$1" --map-mod smoke --map-at -220.79,-1577.06,13.61,0 --simulate-world --sim-seconds 86400 --stream "$(wp "$d/out.run")" \
    --studio-link "$(wp "$d/link")" --map-mem-cap 8192 > "$O/w_link.log" 2>&1 &
  local pid=$!
  # The game is up when its state file says so (the world load comes first).
  local i
  for ((i = 0; i < 240; i++)); do [ -s "$d/link/game.txt" ] && break; kill -0 $pid 2> /dev/null || break; sleep 1; done
  if [ ! -s "$d/link/game.txt" ]; then ok=no; why="no game.txt: the game did not come up under Wine ($(grep -v MESA "$O/w_link.log" | tail -1 | cut -c1-100))"; fi
  if [ $ok = ok ]; then
    link_send "$d/link" 1 probe; link_wait "$d/link" 1 20 || { ok=no; why="the probe was not answered"; }
  fi
  if [ $ok = ok ]; then
    link_send "$d/link" 2 loaded; link_wait "$d/link" 2 20 && grep -q '^mod=smoke' "$d/link/loaded.txt" 2> /dev/null \
      || { ok=no; why="the loaded probe was not answered"; }
  fi
  if [ $ok = ok ]; then
    link_send "$d/link" 3 stop
    for ((i = 0; i < 60; i++)); do kill -0 $pid 2> /dev/null || break; sleep 1; done
    kill -0 $pid 2> /dev/null && { ok=no; why="the run did not end on stop"; }
  fi
  WINEPREFIX="$PFX" wineserver -k > /dev/null 2>&1
  wait $pid 2> /dev/null
  BAD=$(ck_bad "$O/w_link.log")
  [ "$BAD" = 0 ] || { ok=no; why="$why panic=$BAD"; }
  result w_link $ok "$(( $(date +%s) - t )) s: probe, loaded and stop over the link${why:+: $why}"
}
# check_play LAUNCHER_EXE: the launcher with "Start the game directly" set starts the game beside it, as a
# player's double-click does: the game's own log (in the launcher's data folder) reaches the title screen.
check_play() {
  local pdata="$TMPD/play-data"; rm -rf "$pdata"; mkdir -p "$pdata"
  printf 'launcher.skip 1\n' > "$pdata/options.txt"
  local t=$(date +%s)
  WWIN NFSU2_DATA_DIR="$(wp "$pdata")" NFSU2_ROOT="$ROOT_W" NFSU2_NO_PADS=1 MESA_VK_WSI_DEBUG=sw WGPU_BACKEND=vulkan \
    RUST_LOG="${RUST_LOG:-info},naga=warn,wgpu_hal=warn,wgpu_core=warn" timeout 180 wine "$1" > "$O/l_play.log" 2>&1 &
  until_title $! "$pdata/logs/game-*.log"
  local glog; glog=$(ls "$pdata"/logs/game-*.log 2> /dev/null | head -1)
  BAD=$(( $(ck_bad "${glog:-/nonexistent}") + $(ck_bad "$O/l_play.log") ))
  local snd; snd=$(sound_lines "$O/l_play.log" "$pdata"/logs/game-*.log)
  local ok=ok; [ "$TITLE" = 1 ] && [ "$BAD" = 0 ] && [ "$snd" = 0 ] || ok=no
  result l_play $ok "$(( $(date +%s) - t )) s: title screen $([ "$TITLE" = 1 ] && echo reached || echo NOT reached), panic=$BAD, sound device lines=$snd; $(grep -h -m1 -oE 'monitor Some.*Resolution list rebuilt' "${glog:-/dev/null}" | cut -c1-90)"
}
# compare NAME A B: pixdiff within the tolerance; sets CMP (the pixdiff summary) and returns its status.
compare() {
  [ -s "$2" ] && [ -s "$3" ] || { CMP="missing image ($( [ -s "$2" ] || echo "$2" ) $( [ -s "$3" ] || echo "$3" ))"; return 1; }
  "$PIXDIFF" "$2" "$3" --max-pixels "$TOL_PX" --max-diff "$TOL_D" > "$O/$1.pixdiff" 2>&1; local r=$?
  CMP=$(tail -1 "$O/$1.pixdiff" | sed 's/^pixdiff: 1 files, //')
  return $r
}
# reference TARGET NAME [ENV…]: the Linux shot (WINE_REF/<target>.png when given and no ENV), else made now.
reference() {
  local s=$1 name=$2; shift 2
  if [ $# = 0 ] && [ -n "${WINE_REF:-}" ] && [ -s "$WINE_REF/$s.png" ]; then echo "$WINE_REF/$s.png"; return; fi
  mkdir -p "$O/linux" "$TMPD/linux-$name"
  env "$@" XDG_DATA_HOME="$TMPD/linux-$name" NFSU2_HEADLESS_ONLY=1 NFSU2_SHOT_CLOCK=${SHOT_CLOCK-0} \
    RADV_DEBUG=${RADV_DEBUG-nodcc} timeout 900 "$LBIN" --shot "$s" "$O/linux/$name.png" > "$O/linux/$name.log" 2>&1 &
  wait $!
  echo "$O/linux/$name.png"
}
check_shot() { # NAME EXE TARGET REF [ENV…] (on Vulkan)
  local name=$1 exe=$2 s=$3 ref=$4; shift 4
  local pw; pw=$(wp "$O/$name.png")
  WENV=(WGPU_BACKEND=vulkan "$@"); wrun "$name" 1200 "$exe" --shot "$s" "$pw"
  local adapter; adapter=$(grep -m1 -oE 'GPU adapter: .*' "$O/$name.log" | cut -c14-)
  local ok=ok why=""
  [ $RC = 0 ] || { ok=no; why="rc=$RC "; }
  [ "$BAD" = 0 ] || { ok=no; why="${why}panic/validation=$BAD "; }
  echo "$adapter" | grep -q 'Vulkan)' || { ok=no; why="${why}no Vulkan adapter line "; }
  compare "$name" "$O/$name.png" "$ref" || { ok=no; why="${why}image over the tolerance "; }
  result "$name" $ok "${why}$SECS s ${adapter:+[$adapter] }vs Linux: $CMP"
}
check_dx12() { # EXE REF
  local pw; pw=$(wp "$O/dx12_main.png")
  WENV=(WGPU_BACKEND=dx12); wrun dx12_main 1200 "$1" --shot main "$pw"
  local adapter; adapter=$(grep -m1 -oE 'GPU adapter: .*' "$O/dx12_main.log" | cut -c14-)
  local comp; comp=$(grep -m1 -oE 'DX12 shader compiler: [A-Z]+' "$O/dx12_main.log" | cut -c23-)
  if [ $RC = 0 ] && [ "$BAD" = 0 ] && echo "$adapter" | grep -q 'Dx12)' && compare dx12_main "$O/dx12_main.png" "$2"; then
    result dx12_main ok "$SECS s [$adapter, ${comp:-?}] vs Linux: $CMP"
  elif [ "$comp" = FXC ] && grep -q 'E5017: Aborting due to not yet implemented feature: Shader model 5.1+ resource array' "$O/dx12_main.log"; then
    result dx12_main XFAIL "rc=$RC [$adapter, FXC]: Wine's d3dcompiler_47 (vkd3d-shader) has no SM 5.1 resource arrays (wgpu's sampler heap); give WINE_DXC_DIR"
  else
    compare dx12_main "$O/dx12_main.png" "$2"
    result dx12_main no "rc=$RC panic/validation=$BAD [${adapter:-no adapter}, ${comp:-?}] vs Linux: $CMP"
  fi
}

# Studio. Each side (Linux, Wine) runs in a folder of its own holding `maps/` with a map mod for the shots,
# and names it relatively (`--maps maps`): the opening screen prints the maps folder as given, so both draw the same
# text (Studio also keeps its recent list there).
editor_side() { # DIR: the side's folder, made once
  [ -d "$1/maps/smoke" ] && return 0
  mkdir -p "$1/maps/smoke"; printf 'overbright-map 1\nname = Wine smoke\n' > "$1/maps/smoke/map.obmap"
}
# editor_args NAME: the shot's arguments after --shot/--maps.
editor_args() {
  case $1 in
    s_start) echo "--size 1280x720" ;;
    s_props) echo "--size 1280x720 --mod smoke --workspace world" ;;
    s_races) echo "--size 1600x960 --scale 1.5 --mod smoke --workspace races" ;;
  esac
}
# editor_reference NAME: the Linux Studio's shot (headless: no display variable at all), its path on stdout.
editor_reference() {
  local name=$1; mkdir -p "$O/linux" "$TMPD/linux-$name/data" "$TMPD/linux-$name/cache"
  editor_side "$O/editor-linux"
  # shellcheck disable=SC2046
  ( cd "$O/editor-linux" && env -u DISPLAY -u WAYLAND_DISPLAY -u XDG_SESSION_TYPE XDG_DATA_HOME="$TMPD/linux-$name/data" \
    XDG_CACHE_HOME="$TMPD/linux-$name/cache" NFSU2_HEADLESS_ONLY=1 RADV_DEBUG=${RADV_DEBUG-nodcc} \
    timeout 900 "$LST" --shot "$O/linux/$name.png" --maps maps $(editor_args "$name") > "$O/linux/$name.log" 2>&1 )
  echo "$O/linux/$name.png"
}
# check_editor NAME EXE REF: the Windows Studio's shot on Vulkan. Exit 0, no panic / validation line, a PNG of the
# asked size; s_start and s_races must match the Linux shot within the tolerance. The 3D view (s_props) is not the
# same run to run even on Linux (the world's streaming; hundreds to a few thousand pixels): there the comparison is
# reported, and the view in the middle of the window must not be one flat colour (ImageMagick, when installed).
check_editor() {
  local name=$1 exe=$2 ref=$3
  editor_side "$O/editor-win"
  local want; want=$(editor_args "$name" | grep -oE '[0-9]+x[0-9]+')
  cd "$O/editor-win" || return
  # shellcheck disable=SC2046
  WENV=(WGPU_BACKEND=vulkan); wrun "$name" 1200 "$exe" --shot "$(wp "$O/$name.png")" --maps maps $(editor_args "$name")
  cd - > /dev/null || return
  local ok=ok why="" got cstd
  [ $RC = 0 ] || { ok=no; why="rc=$RC "; }
  [ "$BAD" = 0 ] || { ok=no; why="${why}panic/validation=$BAD "; }
  got=$(python3 -I -c 'import struct,sys; d=open(sys.argv[1],"rb").read(24); print("%dx%d" % struct.unpack(">II", d[16:24]) if d[:8] == b"\x89PNG\r\n\x1a\n" else "none")' "$O/$name.png" 2> /dev/null)
  [ "$got" = "$want" ] || { ok=no; why="${why}image ${got:-none}, not $want "; }
  # The status bar's right end shows the time the last frame's UI took (wall clock, differs run to run): it is
  # blanked in both images before the comparison (220x28 points; ImageMagick, when installed).
  local a="$O/$name.png" b=$ref
  if [ "$got" = "$want" ] && [ -s "$ref" ] && command -v magick > /dev/null; then
    local sc w h; sc=$(editor_args "$name" | grep -oE -- '--scale [0-9.]+' | cut -d' ' -f2); sc=${sc:-1}
    w=${want%x*} h=${want#*x}
    local box; box=$(awk -v w="$w" -v h="$h" -v s="$sc" 'BEGIN { printf "rectangle %d,%d %d,%d", w - 220 * s, h - 28 * s, w, h }')
    mkdir -p "$O/masked"
    magick "$O/$name.png" -fill black -draw "$box" "$O/masked/$name-wine.png" && magick "$ref" -fill black -draw "$box" "$O/masked/$name-linux.png" \
      && a="$O/masked/$name-wine.png" b="$O/masked/$name-linux.png"
  fi
  if [ "$name" = s_props ]; then
    compare "$name" "$a" "$b"; CMP="$CMP (reported only: the 3D view differs run to run)"
    if [ "$got" = "$want" ] && command -v magick > /dev/null; then
      cstd=$(magick "$O/$name.png" -alpha off -colorspace gray -gravity center -crop 30%x30%+0+0 +repage \
        -format '%[fx:standard_deviation]' info: 2> /dev/null)
      awk -v s="${cstd:-0}" 'BEGIN { exit !(s >= 0.02) }' || { ok=no; why="${why}nothing in the view (centre std ${cstd:-?}) "; }
    fi
  else
    compare "$name" "$a" "$b" || { ok=no; why="${why}image over the tolerance "; }
  fi
  result "$name" $ok "${why}$SECS s vs Linux: $CMP"
}

# ---- --env-check: the environment of the runs, on a stand-in for wine (no Wine, no Xvfb, no game) ------------
# As checks.sh and the desktop session leave it (the guard exported, the desktop's X and Wayland displays), the
# windowed steps (w_window, l_play) run through their own code here with a stand-in `wine` that writes the
# environment the Windows program would get and answers as the game does (no window under NFSU2_HEADLESS_ONLY),
# and one headless run (wrun) starts without the guard inherited. Each must hold: the windowed runs reach the
# stand-in's title screen (the guard not inherited), every run is on our display only (DISPLAY = ours, no
# WAYLAND_DISPLAY, our XDG_RUNTIME_DIR), the headless run carries NFSU2_HEADLESS_ONLY itself.
if [ "$ENVCHECK" = 1 ]; then
  export NFSU2_HEADLESS_ONLY=1 WAYLAND_DISPLAY=wayland-0 XDG_SESSION_TYPE=wayland DISPLAY=:0
  # No sound host inherited (checks.sh exports NFSU2_AUDIO_HOST=none, a run of its own or the desktop does not):
  # the windowed runs must name it themselves, else this check would pass on the caller's value.
  unset NFSU2_AUDIO_HOST WINEDLLOVERRIDES
  wine_env
  SB="$O/stand-in"; rm -rf "$SB" "$TMPD"; mkdir -p "$SB" "$O/exe" "$TMPD" "$O/xdg"
  cat > "$SB/wine" << 'EOF'
#!/bin/sh
# wine EXE [ARGS]: the environment the program gets; with no arguments the game's window start (refused under
# NFSU2_HEADLESS_ONLY, as the game does, else its title-screen line). The launcher (overbright.exe) starts the
# game beside it, whose log goes into the launcher's data folder (NFSU2_DATA_DIR, a Z: path).
exe=$1; shift
# Wine's SIGKILL after the program's exit (the note written, then killed), and a kill before it (no note).
case $exe in
  *reaped.exe) printf 'status=0 exe=reaped.exe\n' > "$OB_WINE_EXIT_NOTE/$$"; kill -9 $$ ;;
  *killed.exe) kill -9 $$ ;;
esac
out=/dev/stdout
case $exe in
  *overbright.exe) d=$(printf '%s' "${NFSU2_DATA_DIR#Z:}" | tr '\\' /); mkdir -p "$d/logs"; out="$d/logs/game-stand-in.log" ;;
esac
{
  echo "env: DISPLAY=${DISPLAY-<unset>}"
  echo "env: WAYLAND_DISPLAY=${WAYLAND_DISPLAY-<unset>}"
  echo "env: XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR-<unset>}"
  echo "env: NFSU2_HEADLESS_ONLY=${NFSU2_HEADLESS_ONLY-<unset>}"
  echo "env: NFSU2_AUDIO_HOST=${NFSU2_AUDIO_HOST-<unset>}"
  echo "env: WINEDLLOVERRIDES=${WINEDLLOVERRIDES-<unset>}"
  if [ $# = 0 ]; then
    if [ -n "${NFSU2_HEADLESS_ONLY+set}" ]; then echo "Error: NFSU2_HEADLESS_ONLY is set: not opening a window (args [])"; exit 1; fi
    # As the game does: a sound device is opened unless the run names no sound host.
    [ "${NFSU2_AUDIO_HOST-}" = none ] || echo "[INFO  nfsu2::audio::mixer::device::cpal] audio: WASAPI output at 48000 Hz"
    echo "boot: the title screen"
  fi
} >> "$out"
EOF
  printf '#!/bin/sh\nprintf "Z:%%s\\n" "$(printf %%s "$2" | tr / "\\\\\\\\")"\n' > "$SB/winepath"
  printf '#!/bin/sh\n' > "$SB/wineserver"
  chmod +x "$SB/wine" "$SB/winepath" "$SB/wineserver"
  PATH="$SB:$PATH"
  # A display name no X server has: nothing (xdotool's Enter included) can reach a real one.
  DNUM=none
  : > "$O/exe/game.exe"; : > "$O/exe/overbright.exe"; : > "$O/exe/reaped.exe"; : > "$O/exe/killed.exe"
  ROOT_W='Z:\game' PRIV_W='Z:\private'
  trap cleanup EXIT
  build_note
  check_window "$O/exe/game.exe"
  check_play "$O/exe/overbright.exe"
  ( unset NFSU2_HEADLESS_ONLY; WENV=(); wrun env_headless 60 "$O/exe/game.exe" --version )
  glog=$(ls "$TMPD"/play-data/logs/game-*.log 2> /dev/null | head -1)
  for f in "$O/w_window.log" "${glog:-$O/no-game-log}" "$O/env_headless.log"; do
    n=$(basename "$f" .log)
    ok=ok why=""
    grep -qx "env: DISPLAY=:$DNUM" "$f" 2> /dev/null || { ok=no; why="$why DISPLAY is not ours ($(grep -m1 -o 'DISPLAY=.*' "$f" 2> /dev/null));"; }
    grep -qx 'env: WAYLAND_DISPLAY=<unset>' "$f" 2> /dev/null || { ok=no; why="$why WAYLAND_DISPLAY set;"; }
    grep -qx "env: XDG_RUNTIME_DIR=$O/xdg" "$f" 2> /dev/null || { ok=no; why="$why XDG_RUNTIME_DIR not ours;"; }
    result "env_display_$n" $ok "${why:-our display only}"
  done
  # The windowed runs are never heard: no sound host named for the game.
  for f in "$O/w_window.log" "${glog:-$O/no-game-log}"; do
    ok=ok; grep -qx 'env: NFSU2_AUDIO_HOST=none' "$f" 2> /dev/null || ok=no
    result "env_sound_$(basename "$f" .log)" $ok "$(grep -m1 -o 'NFSU2_AUDIO_HOST=.*' "$f" 2> /dev/null)"
  done
  # Every run plays through none of Wine's sound drivers (each one disabled in WINEDLLOVERRIDES).
  for f in "$O/w_window.log" "${glog:-$O/no-game-log}" "$O/env_headless.log"; do
    ok=ok why=""; ov=$(grep -m1 '^env: WINEDLLOVERRIDES=' "$f" 2> /dev/null | cut -d= -f2-)
    for drv in winealsa winepulse wineoss winecoreaudio; do
      printf '%s\n' "$ov" | tr ';' '\n' | grep -qx "$drv.drv=" || { ok=no; why="$why $drv.drv not off;"; }
    done
    result "env_wine_sound_$(basename "$f" .log)" $ok "${why:-every Wine sound driver off}"
  done
  ok=ok; grep -qx 'env: NFSU2_HEADLESS_ONLY=1' "$O/env_headless.log" || ok=no
  result env_headless $ok "$(grep -m1 -o 'NFSU2_HEADLESS_ONLY=.*' "$O/env_headless.log")"
  # rc 137 after the program's own exit (its note) is its exit status; rc 137 before it (no note) stays a failure.
  WENV=(); wrun env_exit_reaped 60 "$O/exe/reaped.exe"; ok=ok; [ "$RC" = 0 ] || ok=no
  result env_exit_reaped $ok "rc=$RC (killed after it exited with 0: must count as 0)"
  WENV=(); wrun env_exit_killed 60 "$O/exe/killed.exe"; ok=ok; [ "$RC" = 137 ] || ok=no
  result env_exit_killed $ok "rc=$RC (killed before it exited: must stay 137)"
  # The note itself: exit() in a process with the preload writes the status it was given (when cc built it).
  if [ -n "$NOTE_SO" ]; then
    mkdir -p "$O/tmp/note-probe"; rm -f "$O/tmp/note-probe"/*
    LD_PRELOAD="$NOTE_SO" OB_WINE_EXIT_NOTE="$O/tmp/note-probe" bash -c 'exit 3'
    ok=ok; [ "$(exit_note "$O/tmp/note-probe" bash)" = 3 ] || ok=no
    result env_exit_note $ok "exit 3 under the preload: note $(cat "$O/tmp/note-probe"/* 2> /dev/null | head -1)"
  fi
  # Self-test of the missing-program rule (selfcheck.sh): a step that needs Studio, missing; SKIP when the scope left it out.
  if [ -n "${WINE_SKIP_FAKE:-}" ]; then missing_step fake_missing overbright-studio "faked missing Studio"; fi
  # Self-test of the evidence copy (selfcheck.sh): a faked failed step with a log and a work folder.
  if [ -n "${WINE_EVIDENCE_FAKE:-}" ]; then
    mkdir -p "$O/fake_step"; echo "fake log" > "$O/fake_step.log"; echo "fake screen" > "$O/fake_step/screen.txt"; : > "$O/fake_step/a.png"
    result fake_step no "faked failure"
    say "evidence: ${EVID[*]:-none}"
  fi
  if [ ${#FAIL[@]} = 0 ]; then say "WINE_SMOKE_ENVCHECK: PASS ($(( $(date +%s) - T0 )) s)"; exit 0; fi
  say "WINE_SMOKE_ENVCHECK: FAIL (${FAIL[*]}) ($(( $(date +%s) - T0 )) s)"; exit 1
fi

command -v wine > /dev/null || skip "no wine"
command -v Xvfb > /dev/null || skip "no Xvfb"
command -v winepath > /dev/null || skip "no winepath"
ck_need_root
[ "${WINE_ONLY:-}" = update ] || [ -x "$PIXDIFF" ] || ck_die "no pixdiff at $PIXDIFF (cargo build --profile $CK_PROFILE --examples)"
# The Linux game shoots the references (all of them for vk_fallback and without WINE_REF): it needs the harness.
[ "${WINE_ONLY:-}" = update ] || [ "$("$LBIN" --dev-harness 2>&1)" = "dev-harness: on" ] || ck_die "$LBIN is not a dev-harness build (the Linux references)"

# ---- the exe ------------------------------------------------------------------------------------------------
EXE=${WINE_EXE:-}
if [ -z "$EXE" ]; then
  command -v podman > /dev/null || skip "no podman to build game.exe (or set WINE_EXE)"
  B=${WINE_BUILD:-$TGT/wine-smoke-build}
  t=$(date +%s)
  # build.sh copies the tree with its mtimes: when WINE_BUILD last built a different tree with newer files,
  # cargo would call the game crate fresh and hand back that tree's exe. Its fingerprints go, so the game
  # crate (only) is always rebuilt (~1-2 min; the dependencies stay cached).
  rm -rf "$B"/target-windows/x86_64-pc-windows-gnu/release/.fingerprint/nfsu2-*
  # build.sh fetches the crates inside the container with no network (FETCH_NETWORK defaults to none), so a
  # gate whose cache is empty fails with "Could not resolve host". The host fetches them here, into the
  # cargo-home build.sh mounts (host networking works); skipped when the cache already has every crate of Cargo.lock.
  mkdir -p "$B/cargo-home"
  if ! CARGO_HOME="$B/cargo-home" cargo fetch --locked --offline --manifest-path "$REPO/Cargo.toml" > /dev/null 2>&1; then
    CARGO_HOME="$B/cargo-home" nice -n 10 cargo fetch --locked --manifest-path "$REPO/Cargo.toml" > "$O/crate_fetch.log" 2>&1 \
      || say "host cargo fetch failed ($O/crate_fetch.log); the build below shows why"
  fi
  JOBS=${JOBS:-4} "$REPO/scripts/release/container/build.sh" --windows --dev-harness --fast --no-check "$REPO" "$B" \
    > "$O/build.log" 2>&1 &
  wait $!; rc=$?
  say "build rc=$rc $(( $(date +%s) - t )) s ($B/build.log)"
  [ $rc = 0 ] || { say "WINE_SMOKE: FAIL (build) ($(( $(date +%s) - T0 )) s)"; exit 1; }
  EXE=$B/dist/windows-dev/game.exe
fi
[ -f "$EXE" ] || ck_die "no exe $EXE"
SEXE=${WINE_STUDIO:-$(dirname "$EXE")/../windows/overbright-studio.exe}
LST=${LINUX_STUDIO:-$TGT/$CK_PDIR/overbright-studio}
# The exe in a folder of its own (the DXC goes next to it); the asset cache, profiles and temp under OUTDIR.
mkdir -p "$O/exe" "$TMPD"
cp -f "$EXE" "$O/exe/game.exe"
if [ -n "${WINE_DXC_DIR:-}" ]; then
  for f in dxcompiler.dll dxil.dll; do [ -f "$WINE_DXC_DIR/$f" ] && cp -f "$WINE_DXC_DIR/$f" "$O/exe/"; done
fi
say "exe $EXE md5 $(md5sum < "$EXE" | cut -c1-12)${WINE_DXC_DIR:+ dxc from $WINE_DXC_DIR}"

# ---- Xvfb and the prefix -------------------------------------------------------------------------------------
wine_env
if [ -n "${WINE_DISPLAY:-}" ]; then   # a display of your own (else Xvfb picks a free one)
  echo "${WINE_DISPLAY#:}" > "$O/xvfb.display"
  Xvfb ":${WINE_DISPLAY#:}" -screen 0 1280x960x24 -nolisten tcp > "$O/xvfb.log" 2>&1 &
  XPID=$!; sleep 1
else
  exec 9> "$O/xvfb.display"
  Xvfb -displayfd 9 -screen 0 1280x960x24 -nolisten tcp > "$O/xvfb.log" 2>&1 &
  XPID=$!
  exec 9>&-
fi
for _ in $(seq 100); do [ -s "$O/xvfb.display" ] && break; kill -0 $XPID 2> /dev/null || break; sleep 0.1; done
DNUM=$(tr -dc '0-9' < "$O/xvfb.display")
{ [ -n "$DNUM" ] && kill -0 $XPID 2> /dev/null; } || { kill $XPID 2> /dev/null; skip "Xvfb did not start ($O/xvfb.log)"; }
trap cleanup EXIT
mkdir -p "$O/xdg"; chmod 700 "$O/xdg"
build_note
t=$(date +%s)
W wineboot -i > "$O/wineboot.log" 2>&1 &
wait $!; rc=$?
# Pinned to X11 right after the first boot (never Wine's Wayland driver).
W wine reg add 'HKCU\Software\Wine\Drivers' /v Graphics /d x11 /f >> "$O/wineboot.log" 2>&1 &
wait $!; rx=$?
# No sound driver in this prefix: a check must never be heard. Wine's ALSA driver opens the machine's sound cards
# directly, past the private runtime folder, so the windowed runs would play the title music on the speakers.
W wine reg add 'HKCU\Software\Wine\Drivers' /v Audio /d '' /f >> "$O/wineboot.log" 2>&1 &
wait $!; ra=$?
[ $ra = 0 ] || skip "the prefix's sound driver could not be switched off (rc=$ra, $O/wineboot.log): no Wine run without it"
say "prefix $WINEPREFIX on Xvfb :$DNUM: wineboot rc=$rc, pinned to x11 rc=$rx, sound driver off rc=$ra $(( $(date +%s) - t )) s"
ROOT_W=$(wp "$NFSU2_ROOT")
# The private set (docs/developing/testing.md "Private data") as Wine sees it: a harness built with it (in the container,
# from /src) looks for it there unless OB_PRIVATE names it; the repository holds it until it moves out.
PRIV=${OB_PRIVATE:-$REPO}
PRIV_W=$(wp "$PRIV")
say "private set $PRIV as $PRIV_W"

LDEV=${WINE_LAUNCHER_DEV:-$(dirname "$EXE")/overbright.exe}
# WINE_ONLY=update: only the updater's step (l_update), for working on it.
if [ "${WINE_ONLY:-}" = update ]; then
  [ -f "$LDEV" ] || ck_die "no developer-harness launcher $LDEV"
  check_update "$LDEV"
  finish
fi

if [ "$SELFCHECK" = 0 ]; then
  check_window "$O/exe/game.exe"
  check_link "$O/exe/game.exe"
  check_harness "$O/exe/game.exe"
  check_version "$O/exe/game.exe"
  check_game "$O/exe/game.exe" "$ROOT_W"
  check_selftest "$O/exe/game.exe"
  for s in $SHOTS; do check_shot "vk_$s" "$O/exe/game.exe" "$s" "$(reference "$s" "$s")"; done
  check_shot vk_fallback "$O/exe/game.exe" explore "$(reference explore explore-drop NFSU2_GPU_DROP=multiview,pipeline_cache)" \
    NFSU2_GPU_DROP=multiview,pipeline_cache
  grep -q 'runs without optional features, using fallbacks: multiview' "$O/vk_fallback.log" \
    || result vk_fallback_log no "(the log does not name the multiview fallback)"
  [ "${WINE_DX12:-1}" = 0 ] || check_dx12 "$O/exe/game.exe" "$(reference main main)"
  check_shops "$O/exe/game.exe"
  check_prepare "$O/exe/game.exe"
  [ "${WINE_DX12:-1}" = 0 ] || check_prepare_dx12 "$O/exe/game.exe"
else
  # Each check on a broken input: the exe cut to its first 64 KiB, a folder that is not the game, a shot
  # compared with another target's image, a log with a panic line. Every one must fail.
  head -c 65536 "$O/exe/game.exe" > "$O/exe/broken.exe"
  mkdir -p "$O/not-the-game"
  EMPTY_W=$(wp "$O/not-the-game")
  check_harness "$O/exe/broken.exe"
  check_version "$O/exe/broken.exe"
  check_game "$O/exe/game.exe" "$EMPTY_W"
  check_selftest "$O/exe/broken.exe"
  check_shops "$O/exe/broken.exe"
  check_prepare "$O/exe/broken.exe"
  check_shot vk_broken_exe "$O/exe/broken.exe" main "$(reference main main)"
  check_shot vk_wrong_ref "$O/exe/game.exe" main "$(reference race race)"
  # The panic grep: a good run's log with one panic line appended must count as bad.
  cp "$O/vk_wrong_ref.log" "$O/panic_probe.log"; echo "thread 'main' panicked at src/x.rs:1:1:" >> "$O/panic_probe.log"
  [ "$(ck_bad "$O/panic_probe.log")" != 0 ] && result panic_grep no "a planted panic line is found" || result panic_grep ok "planted panic line missed"
  check_dx12 "$O/exe/broken.exe" "$(reference main main)"
  # Studio: a cut exe, and a good one compared with another screen's Linux image.
  if [ -f "$SEXE" ] && [ -x "$LST" ]; then
    cp -f "$SEXE" "$O/exe/overbright-studio.exe"
    head -c 65536 "$SEXE" > "$O/exe/broken-studio.exe"
    check_editor s_start "$O/exe/broken-studio.exe" "$(editor_reference s_start)"
    check_editor s_start "$O/exe/overbright-studio.exe" "$(editor_reference s_races)"
  else
    result s_missing no "(no Studio exe $SEXE or no Linux Studio $LST: its checks cannot be tested)"
  fi
  # The updater step on a cut launcher: it cannot find, install or go back.
  if [ -f "${LDEV:-}" ]; then head -c 65536 "$LDEV" > "$O/exe/broken-updater.exe"; check_update "$O/exe/broken-updater.exe"; fi
  # Expected: every step failed.
  N=$(grep -cE '^[a-z_0-9]+: ' "$REP"); NF=${#FAIL[@]}
  say "selfcheck: $NF of $(( NF + $(grep -cE '^[a-z_0-9]+: (ok|XFAIL) ' "$REP") )) checks failed on broken input (all must)"
  if [ "$(grep -cE '^[a-z_0-9]+: (ok|XFAIL) ' "$REP")" = 0 ]; then
    say "WINE_SMOKE_SELFCHECK: PASS ($(( $(date +%s) - T0 )) s)"; exit 0
  fi
  say "WINE_SMOKE_SELFCHECK: FAIL (a check passed on broken input: $(grep -E '^[a-z_0-9]+: (ok|XFAIL) ' "$REP" | cut -d: -f1 | tr '\n' ' ')) ($(( $(date +%s) - T0 )) s)"
  exit 1
fi

# ---- Studio (its World and Races workspaces are the map editor) ----------------------------------------------------
if [ "$SELFCHECK" = 0 ]; then
  if not_built overbright-studio; then skip_step studio overbright-studio
  elif [ -f "$SEXE" ] && [ -x "$LST" ]; then
    cp -f "$SEXE" "$O/exe/overbright-studio.exe"
    say "studio $SEXE md5 $(md5sum < "$SEXE" | cut -c1-12)"
    for e in s_start s_props s_races; do check_editor "$e" "$O/exe/overbright-studio.exe" "$(editor_reference "$e")"; done
  elif [ -z "${WINE_EXE:-}" ]; then
    result studio no "(the build made here has no $SEXE, or no Linux Studio $LST)"
  else
    say "studio: SKIP (no $SEXE or no Linux Studio $LST)"
  fi
fi

# ---- the launcher ---------------------------------------------------------------------------------------------
LEXE=${WINE_LAUNCHER:-$(dirname "$EXE")/../windows/overbright.exe}
LOB=${LINUX_LAUNCHER:-$TGT/$CK_PDIR/overbright}
if [ "$SELFCHECK" = 0 ] && ! not_built overbright && [ -f "$LEXE" ] && [ -x "$LOB" ]; then
  cp -f "$LEXE" "$O/exe/overbright.exe"
  say "launcher $LEXE md5 $(md5sum < "$LEXE" | cut -c1-12)"
  LDATA="$TMPD/launcher-data"; mkdir -p "$LDATA"
  LENV=(NFSU2_DATA_DIR="$(wp "$LDATA")" NFSU2_NO_PADS=1)
  for st in mods state:mods-hud-set-up state:mods-hud-waiting state:browse-hud first-run; do
    s=${st#state:}
    WENV=("${LENV[@]}"); wrun "l_render_$s" 300 "$O/exe/overbright.exe" --render "$s" --size 1280x720 "$(wp "$O/l_render_$s.png")"
    mkdir -p "$O/linux"
    env -u DISPLAY -u WAYLAND_DISPLAY "$LOB" --render "$s" --size 1280x720 "$O/linux/l_render_$s.png" > /dev/null 2>&1
    ok=ok; [ $RC = 0 ] && [ "$BAD" = 0 ] || ok=no
    compare "l_render_$s" "$O/l_render_$s.png" "$O/linux/l_render_$s.png" || ok=no
    result "l_render_$s" $ok "rc=$RC vs Linux: $CMP"
  done
  # A long folder with accents as a drive-letter path, past MAX_PATH (260) whatever the length of OUTDIR: Rust's
  # std hands such paths to Windows in the \\?\ form, which has no MAX_PATH limit (the manifest's longPathAware
  # covers the rest). Folders are added until the Windows path is over 300 characters.
  LONG="$TMPD/Données été" i=0
  while [ $(( ${#LONG} + 7 )) -le 300 ]; do i=$((i + 1)); LONG="$LONG/a-rather-long-folder-name-for-the-path-test-$i"; done
  LONG="$LONG/mods"
  mkdir -p "$LONG"
  python3 -I "$REPO/scripts/checks/hud_mod_standin.py" "$LONG" > /dev/null
  printf '7z\xbc\xaf\x27\x1c' > "$LONG/hud-part-example.7z"
  LONG_W=$(wp "$LONG")
  WENV=("${LENV[@]}"); wrun l_list 120 "$O/exe/overbright.exe" --list-folder "$LONG_W" hud
  ok=ok; [ $RC = 0 ] && grep -q $'^map-part-example.zip\tZIP archive' "$O/l_list.log" \
    && grep -q $'^hud-part-example.7z\t7-Zip archive' "$O/l_list.log" && grep -q $'^hud-part-example\t' "$O/l_list.log" || ok=no
  result l_list $ok "rc=$RC ${#LONG_W}-character path: $(grep -c . "$O/l_list.log") rows"
  WENV=("${LENV[@]}"); wrun l_hud 600 "$O/exe/overbright.exe" --add-hud-mod "$LONG_W\\hud-part-example.7z" "$LONG_W\\map-part-example.zip"
  ok=ok; [ $RC = 0 ] && [ "$BAD" = 0 ] && grep -q '^ok: HUD mod set up: 595 HUD images and 115 maps' "$O/l_hud.log" \
    && [ "$(find "$LDATA" -path '*hud-mod/*.png' | wc -l)" = 710 ] || ok=no
  result l_hud $ok "rc=$RC $SECS s: $(grep -m1 -E '^(ok|error|warning):' "$O/l_hud.log" | cut -c1-90)"
  python3 -I - "$LONG/other-game.tpf" << 'PY'
import sys, zipfile
with zipfile.ZipFile(sys.argv[1], 'w') as z:
    z.writestr('GTA-SA.EXE_0x12345678.dds', b'DDS ' + bytes(124) + bytes(8))
PY
  WENV=("${LENV[@]}"); wrun l_tpf 600 "$O/exe/overbright.exe" --add-packages "$LONG_W\\other-game.tpf"
  ok=ok; [ "$BAD" = 0 ] && grep -q 'made for another game (GTA-SA.EXE)' "$O/l_tpf.log" || ok=no
  result l_tpf $ok "rc=$RC $(grep -m1 -E '^(ok|error):' "$O/l_tpf.log" | cut -c1-100)"
  mkdir -p "$O/l_start"
  timeout 900 env -u WAYLAND_DISPLAY -u XDG_SESSION_TYPE XDG_RUNTIME_DIR="$O/xdg" DISPLAY=":$DNUM" WINEPREFIX="$WINEPREFIX" OB_WINE=1 NFSU2_ROOT="$NFSU2_ROOT" sh "$REPO/tests/launcher_start.sh" "$O/exe/overbright.exe" ":$DNUM" \
    "$O/l_start" "$O/exe/game.exe" > "$O/l_start.log" 2>&1 &
  wait $!; RC=$?
  ok=ok; [ $RC = 0 ] && tail -1 "$O/l_start.log" | grep -q '^PASS' || ok=no
  result l_start $ok "rc=$RC $(grep -E '^(FAIL|PASS)' "$O/l_start.log" | tail -1 | cut -c1-100)"
  # The launcher by the mouse alone (tests/launcher_mouse.sh under Wine): the browser, the drives, the game folder
  # chosen, a package added; the home folder is this prefix's profile folder.
  mkdir -p "$O/l_mouse"
  timeout 900 env -u WAYLAND_DISPLAY -u XDG_SESSION_TYPE XDG_RUNTIME_DIR="$O/xdg" DISPLAY=":$DNUM" WINEPREFIX="$WINEPREFIX" OB_WINE=1 NFSU2_ROOT="$NFSU2_ROOT" bash "$REPO/tests/launcher_mouse.sh" "$O/exe/overbright.exe" ":$DNUM" \
    "$O/l_mouse" > "$O/l_mouse.log" 2>&1 &
  wait $!; RC=$?
  ok=ok; [ $RC = 0 ] && tail -1 "$O/l_mouse.log" | grep -q '^MOUSE: PASS' || ok=no
  result l_mouse $ok "rc=$RC $(grep -E '^(FAIL|MOUSE)' "$O/l_mouse.log" | head -2 | tr '\n' ' ' | cut -c1-140)"
  check_play "$O/exe/overbright.exe"
else
  if [ "$SELFCHECK" = 0 ] && not_built overbright; then skip_step launcher overbright
  else [ "$SELFCHECK" = 0 ] && say "launcher: SKIP (no $LEXE or no Linux launcher $LOB)"; fi
fi
if [ "$SELFCHECK" = 0 ]; then
  if [ -f "$LDEV" ]; then check_update "$LDEV"; else say "l_update: SKIP (no developer-harness launcher $LDEV)"; fi
fi

finish
